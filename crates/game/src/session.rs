//! The game this window is in: the in-process server, if this client hosts
//! one, and what the menus ask for ([`MenuRequest`]).
//!
//! - A new or loaded game starts a server thread with
//!   [`ServerHandle::spawn_game`] and connects this client to it over UDP,
//!   as every other player connects ([`ClientConnection`]). A refusal (a
//!   slot name taken, a save that will not load) goes back to the menu.
//! - Leaving a game stops the server, which saves into its slot as it
//!   stops. Going back to the main menu then starts this program afresh
//!   with the menu ([`relaunch`]): the client's world holds the game in
//!   many places (the grid and field mirrors, the room map, the walkability
//!   map, drawing caches, replicon's entity map, the replicated resources),
//!   and a fresh process is the one way to be sure none of it leaks into
//!   the next game. The window closes and opens again.
//! - `--menu-script` plays menu actions at set times, for checking the
//!   save and load loop without clicking.

use std::net::{Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use bevy::prelude::*;
use devtools::DevServer;
use server::{GameOptions, GameStart, LoadGame, NewGame, ServerHandle, ServerOptions};
use sim::net::{ClientConnection, HostLink, HostOptions, JoinCode, NetMode};
use sim::protocol::save::SaveCommand;
use sim::save::slots;
use client::ui::menu::{MenuContext, MenuFeedback, MenuRequest, MenuState, Screen};

/// The server this client hosts.
pub enum Hosted {
    Plain(ServerHandle),
    Dev(DevServer),
}

impl Hosted {
    pub fn port(&self) -> u16 {
        match self {
            Hosted::Plain(server) => server.addr.port(),
            Hosted::Dev(server) => server.addr.port(),
        }
    }

    /// Stops the server; a game in a slot saves as it stops.
    pub fn shutdown(self) {
        match self {
            Hosted::Plain(server) => server.shutdown(),
            Hosted::Dev(server) => server.shutdown(),
        }
    }
}

/// This client's game, and how to start another.
#[derive(Resource)]
pub struct Session {
    pub server: Option<Hosted>,
    /// UDP port to host on.
    pub port: u16,
    /// Saves root given with `--saves`.
    pub saves: Option<PathBuf>,
    /// How to ask the router when hosting for friends.
    pub portmap: bool,
    pub public_address: Option<SocketAddr>,
    /// The arguments a relaunch keeps: window, offscreen, saves, port.
    pub relaunch_args: Vec<std::ffi::OsString>,
}

/// Scripted menu actions: `(seconds, action)`.
#[derive(Resource, Clone, Debug, Default)]
pub struct MenuScript(pub Vec<(f32, String)>);

/// Parses `--menu-script "20:save,30:tomenu"`.
pub fn parse_script(value: &str) -> Result<MenuScript, String> {
    let steps: Result<Vec<(f32, String)>, String> = value
        .split(',')
        .filter(|p| !p.trim().is_empty())
        .map(|part| {
            let (t, action) = part
                .split_once(':')
                .ok_or_else(|| format!("script steps are `seconds:action`, not `{part}`"))?;
            let t = t
                .trim()
                .parse::<f32>()
                .map_err(|_| format!("`{t}` is not a number of seconds"))?;
            Ok((t, action.trim().to_owned()))
        })
        .collect();
    steps.map(MenuScript)
}

/// Parses `--menu main|new|load|join|pause`.
pub fn parse_screen(value: &str) -> Result<Screen, String> {
    match value.trim() {
        "main" => Ok(Screen::Main),
        "new" => Ok(Screen::New),
        "load" => Ok(Screen::Load),
        "join" => Ok(Screen::Join),
        "pause" => Ok(Screen::Pause),
        other => Err(format!("menu must be main, new, load, join or pause, not `{other}`")),
    }
}

/// The options of a server this client hosts.
fn server_options(session: &Session, host: bool) -> ServerOptions {
    ServerOptions {
        port: session.port,
        map: None,
        log: false,
        exit_after: None,
        hosting: HostOptions {
            open: host,
            portmap: session.portmap,
            public_address: session.public_address,
            ..Default::default()
        },
    }
}

/// What a menu request starts.
fn game_for(request: &MenuRequest, saves: Option<PathBuf>) -> Option<(GameOptions, bool)> {
    let (start, host) = match request {
        MenuRequest::New {
            name,
            scenario,
            map,
            guide,
            host,
        } => (
            GameStart::New(NewGame {
                name: name.clone(),
                scenario: scenario.clone(),
                guide: *guide,
                map: map.clone(),
                seed: 0,
            }),
            *host,
        ),
        MenuRequest::Load { slot, save, host } => (
            GameStart::Load(LoadGame {
                slot: slot.clone(),
                save: *save,
            }),
            *host,
        ),
        MenuRequest::ToMenu | MenuRequest::Quit => return None,
    };
    Some((
        GameOptions {
            start,
            saves,
            ..Default::default()
        },
        host,
    ))
}

/// Starts games, leaves them, and quits, as the menus ask. A start waits a
/// frame, so the "one moment" screen is drawn before the server blocks.
pub fn handle_requests(
    mut requests: MessageReader<MenuRequest>,
    mut session: ResMut<Session>,
    mut feedback: MessageWriter<MenuFeedback>,
    mut connection: MessageWriter<ClientConnection>,
    mut exit: MessageWriter<AppExit>,
    mut waiting: Local<Option<MenuRequest>>,
) {
    if let Some(request) = waiting.take() {
        start(&request, &mut session, &mut feedback, &mut connection);
    }
    for request in requests.read() {
        match request {
            MenuRequest::New { .. } | MenuRequest::Load { .. } => {
                *waiting = Some(request.clone());
            }
            MenuRequest::ToMenu => {
                leave(&mut session);
                match relaunch(&session.relaunch_args) {
                    Ok(()) => {
                        exit.write(AppExit::Success);
                    }
                    Err(err) => {
                        error!("cannot start the menu again: {err}");
                        exit.write(AppExit::Success);
                    }
                }
            }
            MenuRequest::Quit => {
                leave(&mut session);
                exit.write(AppExit::Success);
            }
        }
    }
}

fn start(
    request: &MenuRequest,
    session: &mut Session,
    feedback: &mut MessageWriter<MenuFeedback>,
    connection: &mut MessageWriter<ClientConnection>,
) {
    let Some((game, host)) = game_for(request, session.saves.clone()) else {
        return;
    };
    if session.server.is_some() {
        warn!("a game is already running here");
        return;
    }
    info!("starting {:?}", game.start);
    match ServerHandle::spawn_game(server_options(session, host), game, |_| {}) {
        Ok(server) => {
            let addr = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), server.addr.port());
            session.server = Some(Hosted::Plain(server));
            connection.write(ClientConnection::Start(NetMode::Join { addr }));
        }
        Err(reason) => {
            warn!("could not start: {reason}");
            feedback.write(MenuFeedback::StartFailed {
                request: request.clone(),
                reason,
            });
        }
    }
}

/// Stops this client's server, saving the game into its slot.
fn leave(session: &mut Session) {
    if let Some(server) = session.server.take() {
        info!("stopping the game (it saves into its slot as it stops)");
        server.shutdown();
    }
}

/// Starts this program again on the main menu, keeping how it was run
/// (window, offscreen, saves folder, port). `TRASHPORT_RELAUNCH_ARGS` adds
/// more, space separated, for scripted checks.
pub fn relaunch(args: &[std::ffi::OsString]) -> std::io::Result<()> {
    let exe = std::env::current_exe()?;
    let mut command = std::process::Command::new(exe);
    command.args(args);
    if let Ok(extra) = std::env::var("TRASHPORT_RELAUNCH_ARGS") {
        command.args(extra.split_whitespace());
        // Once only.
        command.env_remove("TRASHPORT_RELAUNCH_ARGS");
    }
    info!("returning to the menu: starting afresh");
    command.spawn().map(|_| ())
}

/// The arguments a relaunch keeps from this run's.
pub fn relaunch_args(all: &[std::ffi::OsString]) -> Vec<std::ffi::OsString> {
    const KEEP_WITH_VALUE: [&str; 4] = ["--window", "--saves", "--port", "-NSAppSleepDisabled"];
    const KEEP: [&str; 2] = ["--offscreen", "--no-pipelined"];
    let mut out = Vec::new();
    let mut iter = all.iter().skip(1);
    while let Some(arg) = iter.next() {
        let text = arg.to_string_lossy();
        let (name, inline) = match text.split_once('=') {
            Some((name, _)) => (name.to_owned(), true),
            None => (text.to_string(), false),
        };
        if KEEP.contains(&name.as_str()) {
            out.push(arg.clone());
        } else if KEEP_WITH_VALUE.contains(&name.as_str()) {
            out.push(arg.clone());
            if !inline && let Some(value) = iter.next() {
                out.push(value.clone());
            }
        }
    }
    out
}

/// `--menu-script`: menu actions at set times. `save` saves now, `pause`
/// opens the in-game menu, `tomenu` saves and returns to the menu, `quit`,
/// `continue` loads the most recent slot, `new:<name>` starts a new game,
/// `load:<slot>`, `join:<code>`, `open` opens the game to friends; and to
/// fill the screens for captures, `name:<text>` and `code:<text>` type
/// into the name and code boxes, `code-other-build` types a code from
/// another build, `join-nowhere` joins a code nobody answers,
/// `delete:<slot id>` and `rename:<slot id>` open those in the load list.
pub fn run_script(
    time: Res<Time<Real>>,
    script: Res<MenuScript>,
    ctx: Res<MenuContext>,
    link: Option<Res<HostLink>>,
    mut menu: ResMut<MenuState>,
    mut done: Local<usize>,
    mut requests: MessageWriter<MenuRequest>,
    mut save: MessageWriter<SaveCommand>,
    mut connection: MessageWriter<ClientConnection>,
    mut boxes: Query<(&client::ui::menu::MenuText, &mut bevy::text::EditableText)>,
) {
    let t = time.elapsed_secs();
    let mut fill = |kind: client::ui::menu::MenuText, text: &str| {
        for (k, mut editable) in &mut boxes {
            if *k == kind {
                editable.clear();
                editable.queue_edit(bevy::text::TextEdit::Insert(text.into()));
            }
        }
    };
    while let Some((at, action)) = script.0.get(*done) {
        if t < *at {
            return;
        }
        *done += 1;
        info!("menu-script: {action}");
        let (verb, arg) = action.split_once(':').unwrap_or((action.as_str(), ""));
        let host = false;
        match verb {
            "save" => {
                save.write(SaveCommand::SaveNow);
            }
            "pause" => menu.screen = Screen::Pause,
            "tomenu" => {
                requests.write(MenuRequest::ToMenu);
            }
            "quit" => {
                requests.write(MenuRequest::Quit);
            }
            "continue" => {
                let list = slots::list_slots(&ctx.saves);
                if let Some(slot) = client::ui::menu::continue_slot(&list) {
                    menu.screen = Screen::Starting;
                    menu.starting = format!("Opening “{}”", slot.meta.name);
                    requests.write(MenuRequest::Load {
                        slot: slot.id.0.clone(),
                        save: sim::save::SaveKind::Current,
                        host,
                    });
                }
            }
            "new" => {
                menu.screen = Screen::Starting;
                menu.starting = format!("Starting “{arg}”");
                requests.write(MenuRequest::New {
                    name: arg.to_owned(),
                    scenario: None,
                    map: None,
                    guide: true,
                    host,
                });
            }
            "load" => {
                menu.screen = Screen::Starting;
                requests.write(MenuRequest::Load {
                    slot: arg.to_owned(),
                    save: sim::save::SaveKind::Current,
                    host,
                });
            }
            "join" => match JoinCode::parse(arg) {
                Ok(code) => {
                    menu.screen = Screen::Join;
                    connection.write(ClientConnection::Start(NetMode::Connect(code)));
                }
                Err(err) => warn!("menu-script: {}", err.message()),
            },
            "open" => {
                if let Some(link) = &link {
                    link.open();
                }
                menu.screen = Screen::Pause;
                menu.hosting = true;
            }
            "code" => {
                menu.code = arg.to_owned();
                fill(client::ui::menu::MenuText::Code, arg);
            }
            "code-other-build" => {
                let code = JoinCode::udp(
                    SocketAddr::new(Ipv4Addr::new(203, 0, 113, 7).into(), 7777),
                    sim::net::SessionSecret::random(),
                )
                .encode_tagged(sim::net::joincode::build_tag().wrapping_add(1));
                menu.code = code.clone();
                fill(client::ui::menu::MenuText::Code, &code);
            }
            "join-nowhere" => {
                // A code for a port on this computer nobody listens on.
                let code = JoinCode::udp(
                    SocketAddr::new(Ipv4Addr::LOCALHOST.into(), 9),
                    sim::net::SessionSecret::random(),
                );
                menu.code = code.encode();
                fill(client::ui::menu::MenuText::Code, &code.encode());
                connection.write(ClientConnection::Start(NetMode::Connect(code)));
            }
            "name" => {
                menu.name = arg.to_owned();
                fill(client::ui::menu::MenuText::Name, arg);
            }
            "delete" => {
                menu.confirm_delete = Some(sim::save::SlotId(arg.to_owned()));
            }
            "rename" => {
                let id = sim::save::SlotId(arg.to_owned());
                menu.edit_text = menu
                    .slots
                    .iter()
                    .find(|s| s.id == id)
                    .map_or(String::new(), |s| s.meta.name.clone());
                menu.editing = Some((id, client::ui::menu::EditKind::Rename));
            }
            other => warn!("menu-script: no action `{other}`"),
        }
    }
}

/// `--menu pause`: opens the in-game menu once the game is up.
pub fn open_pause_when_connected(
    status: Res<sim::net::ConnectionStatus>,
    wanted: Option<Res<PauseAtStart>>,
    mut menu: ResMut<MenuState>,
    mut done: Local<bool>,
    time: Res<Time<Real>>,
    mut since: Local<Option<f32>>,
) {
    if *done || wanted.is_none() || *status != sim::net::ConnectionStatus::Connected {
        return;
    }
    let t = time.elapsed_secs();
    let since = *since.get_or_insert(t);
    if t - since < 2.0 {
        return;
    }
    *done = true;
    menu.screen = Screen::Pause;
}

/// Opens the in-game menu once connected (`--menu pause`).
#[derive(Resource)]
pub struct PauseAtStart;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_and_relaunch_args_parse() {
        assert_eq!(
            parse_script("20:save, 31.5:tomenu").unwrap().0,
            vec![(20.0, "save".to_owned()), (31.5, "tomenu".to_owned())]
        );
        assert!(parse_script("soon:save").is_err());
        let args: Vec<std::ffi::OsString> = [
            "game",
            "--window",
            "2000x1100",
            "--slot",
            "x",
            "--offscreen",
            "-NSAppSleepDisabled",
            "YES",
            "--saves=/tmp/s",
            "--screenshot",
            "a.png",
        ]
        .iter()
        .map(Into::into)
        .collect();
        let kept: Vec<String> = relaunch_args(&args)
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            kept,
            ["--window", "2000x1100", "--offscreen", "-NSAppSleepDisabled", "YES", "--saves=/tmp/s"]
        );
        assert_eq!(parse_screen("load"), Ok(Screen::Load));
    }
}
