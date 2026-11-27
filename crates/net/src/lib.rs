//! Networking: replicon over renet, hosting, joining and players.
//!
//! Every app (dedicated server, in-process host, joining client, tests) adds
//! the same plugins in the same order, so replicon's registrations match. The
//! [`Role`] decides which systems run: authoritative systems are gated with
//! [`is_server`], presentation systems with [`is_client`].
//!
//! Singleplayer is a host with one client. `cargo run -p game` starts the
//! server app on a thread and connects its own client over UDP, on the same
//! path a remote player uses.

use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::SystemTime;

use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy_replicon::prelude::*;
use bevy_replicon::shared::backend::connected_client::NetworkId;
use bevy_replicon_renet::{
    RenetChannelsExt, RepliconRenetPlugins,
    netcode::{ClientAuthentication, NetcodeServerTransport, ServerAuthentication, ServerConfig},
    renet::ConnectionConfig,
};
use protocol::feedback::CommandRejected;
use protocol::players::{MAX_PLAYERS, Player, PlayerId};

pub use bevy_replicon_renet::netcode::NetcodeClientTransport;
pub use bevy_replicon_renet::{RenetClient, RenetServer};

/// Default UDP port for hosting.
pub const DEFAULT_PORT: u16 = 7777;

/// Netcode protocol id. Change it when the wire format changes incompatibly,
/// so old clients are refused at the transport instead of failing later.
pub const PROTOCOL_ID: u64 = 0x5452_4153_4850_0000;

/// How this app takes part in the game.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetMode {
    /// Authoritative server listening on a UDP port. Port 0 picks a free one;
    /// see [`ListenAddr`].
    Host { port: u16 },
    /// Client connecting to a server.
    Join { addr: SocketAddr },
    /// Authoritative with no transport. For headless tests and tools.
    Offline,
    /// Client with no transport. Tests connect it by hand with
    /// `bevy_replicon::test_app::ServerTestAppExt`.
    TestClient,
}

impl NetMode {
    pub fn role(&self) -> Role {
        match self {
            NetMode::Host { .. } | NetMode::Offline => Role::Server,
            NetMode::Join { .. } | NetMode::TestClient => Role::Client,
        }
    }
}

/// Whether this app owns the simulation.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// Runs the simulation and validates commands.
    Server,
    /// Sends commands and shows replicated state.
    Client,
}

/// Run condition: this app is authoritative.
pub fn is_server(role: Option<Res<Role>>) -> bool {
    role.is_some_and(|role| *role == Role::Server)
}

/// Run condition: this app is a client.
pub fn is_client(role: Option<Res<Role>>) -> bool {
    role.is_some_and(|role| *role == Role::Client)
}

/// The mode the app was started with.
#[derive(Resource, Clone, Debug)]
pub struct NetSettings {
    pub mode: NetMode,
}

/// The address the server is listening on, once it is up.
#[derive(Resource, Clone, Copy, Debug)]
pub struct ListenAddr(pub SocketAddr);

/// The transport id of this client. Matches [`Player::net_id`].
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct LocalNetId(pub u64);

/// This client's own player entity, once the server has replicated it.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct LocalPlayer {
    pub entity: Option<Entity>,
    pub id: Option<PlayerId>,
}

/// Adds replicon, the renet transport, and players. Must come before any
/// plugin that registers replicated components or messages.
pub struct NetPlugin {
    pub mode: NetMode,
}

impl Default for NetPlugin {
    fn default() -> Self {
        Self {
            mode: NetMode::Offline,
        }
    }
}

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<StatesPlugin>() {
            app.add_plugins(StatesPlugin);
        }
        app.add_plugins((
            // Replicate every frame rather than on `FixedUpdate`, so building
            // still replicates while the simulation is paused.
            RepliconPlugins.set(ServerPlugin::new(PostUpdate)),
            RepliconRenetPlugins,
        ))
        .insert_resource(self.mode.role())
        .insert_resource(NetSettings {
            mode: self.mode.clone(),
        })
        .init_resource::<LocalNetId>()
        .init_resource::<LocalPlayer>()
        .replicate::<Player>()
        .add_server_message::<CommandRejected>(Channel::Unordered)
        .add_observer(assign_player)
        .add_systems(Startup, start_transport)
        .add_systems(
            PreUpdate,
            find_local_player
                .after(ClientSystems::Receive)
                .run_if(is_client),
        );
    }
}

fn start_transport(
    mut commands: Commands,
    settings: Res<NetSettings>,
    channels: Res<RepliconChannels>,
    mut exit: MessageWriter<AppExit>,
) {
    let connection = || ConnectionConfig {
        server_channels_config: channels.server_configs(),
        client_channels_config: channels.client_configs(),
        ..Default::default()
    };
    match settings.mode {
        NetMode::Host { port } => match host_transport(port) {
            Ok(transport) => {
                let addr = transport.addresses()[0];
                info!("hosting on UDP port {}", addr.port());
                commands.insert_resource(ListenAddr(addr));
                commands.insert_resource(RenetServer::new(connection()));
                commands.insert_resource(transport);
            }
            Err(err) => {
                error!("cannot host on UDP port {port}: {err}");
                exit.write(AppExit::error());
            }
        },
        NetMode::Join { addr } => {
            let client_id = new_client_id();
            match join_transport(addr, client_id) {
                Ok(transport) => {
                    info!("connecting to {addr} as client {client_id}");
                    commands.insert_resource(LocalNetId(client_id));
                    commands.insert_resource(RenetClient::new(connection()));
                    commands.insert_resource(transport);
                }
                Err(err) => {
                    error!("cannot connect to {addr}: {err}");
                    exit.write(AppExit::error());
                }
            }
        }
        NetMode::Offline | NetMode::TestClient => {}
    }
}

fn host_transport(port: u16) -> Result<NetcodeServerTransport, Box<dyn std::error::Error>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
    let mut public = socket.local_addr()?;
    // Unsecure netcode does not check this list, but keep it meaningful.
    public.set_ip(Ipv4Addr::LOCALHOST.into());
    let config = ServerConfig {
        current_time: SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?,
        max_clients: MAX_PLAYERS,
        protocol_id: PROTOCOL_ID,
        public_addresses: vec![public],
        authentication: ServerAuthentication::Unsecure,
    };
    Ok(NetcodeServerTransport::new(config, socket)?)
}

fn join_transport(
    addr: SocketAddr,
    client_id: u64,
) -> Result<NetcodeClientTransport, Box<dyn std::error::Error>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    let authentication = ClientAuthentication::Unsecure {
        client_id,
        protocol_id: PROTOCOL_ID,
        server_addr: addr,
        user_data: None,
    };
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?;
    Ok(NetcodeClientTransport::new(now, authentication, socket)?)
}

/// A client id that will not collide with another instance on this machine.
fn new_client_id() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or_default();
    nanos ^ ((std::process::id() as u64) << 40)
}

/// Gives each authorized client a player number and colour, and replicates
/// it to everyone. Runs on the server.
fn assign_player(
    add: On<Add<AuthorizedClient>>,
    mut commands: Commands,
    players: Query<&Player>,
    network_ids: Query<&NetworkId>,
) {
    let used: Vec<PlayerId> = players.iter().map(|player| player.id).collect();
    let Some(id) = (1..=MAX_PLAYERS as u8)
        .map(PlayerId)
        .find(|id| !used.contains(id))
    else {
        warn!("refusing client `{}`: the game is full", add.entity);
        commands.write_message(DisconnectRequest { client: add.entity });
        return;
    };
    let net_id = network_ids
        .get(add.entity)
        .map(|id| id.get())
        .unwrap_or_default();
    info!("player {} joined (client {net_id})", id.0);
    commands.entity(add.entity).insert((
        Player {
            id,
            color: id.color(),
            net_id,
        },
        Replicated,
    ));
}

fn find_local_player(
    net_id: Res<LocalNetId>,
    players: Query<(Entity, &Player)>,
    mut local: ResMut<LocalPlayer>,
) {
    let found = players
        .iter()
        .find(|(_, player)| player.net_id == net_id.0)
        .map(|(entity, player)| LocalPlayer {
            entity: Some(entity),
            id: Some(player.id),
        })
        .unwrap_or_default();
    if local.entity != found.entity {
        *local = found;
    }
}

/// Sends a rejection to the client that issued a command.
pub fn reject(
    writer: &mut MessageWriter<ToClients<CommandRejected>>,
    client: ClientId,
    reason: impl Into<String>,
) {
    writer.write(ToClients {
        targets: SendTargets::Single(client),
        message: CommandRejected {
            reason: reason.into(),
        },
    });
}
