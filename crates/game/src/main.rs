//! The shipped game: the client plus an in-process server.
//!
//! - `game` hosts on `--port` (default 7777) and connects to itself over UDP,
//!   the same way a remote player connects.
//! - `game --join <addr:port>` joins a running host.
//!
//! Dev flags: `--demo`, `--screenshot <path.png>`, `--exit-after <seconds>`,
//! `--level <n>`. See the `devtools` crate.

use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::path::PathBuf;

use bevy::asset::AssetMetaCheck;
use bevy::prelude::*;
use bevy::window::{PrimaryWindow, WindowResolution};
use clap::Parser;
use client::ClientPlugins;
use devtools::DevToolsPlugin;
use server::{ServerHandle, ServerOptions};
use sim::SimPlugins;
use sim::content::{ContentPlugin, find_assets_root};
use sim::net::{DEFAULT_PORT, NetMode, NetPlugin};

/// Trashport.
#[derive(Parser, Debug)]
struct Args {
    /// Join a running game at this address instead of hosting.
    #[arg(long, value_name = "ADDR:PORT")]
    join: Option<String>,
    /// UDP port to host on.
    #[arg(long, default_value_t = DEFAULT_PORT)]
    port: u16,
    /// Map id from assets/data/maps.ron, when hosting.
    #[arg(long)]
    map: Option<String>,
    /// Build a small demo port after connecting.
    #[arg(long)]
    demo: bool,
    /// Save a screenshot once the scene has settled.
    #[arg(long, value_name = "PATH")]
    screenshot: Option<PathBuf>,
    /// Quit after this many seconds.
    #[arg(long, value_name = "SECONDS")]
    exit_after: Option<f32>,
    /// Level to show first.
    #[arg(long)]
    level: Option<u8>,
}

fn main() -> AppExit {
    let args = Args::parse();
    let Some(assets) = find_assets_root() else {
        eprintln!("cannot find the assets folder; set TRASHPORT_ASSETS");
        return AppExit::error();
    };

    // The client app goes first so its logger is the process logger.
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "Trashport".into(),
                    resolution: WindowResolution::new(1600, 900),
                    ..default()
                }),
                ..default()
            })
            .set(AssetPlugin {
                file_path: assets.to_string_lossy().into_owned(),
                meta_check: AssetMetaCheck::Never,
                ..default()
            }),
    );

    let (mode, server) = match &args.join {
        Some(target) => match resolve(target) {
            Ok(addr) => (NetMode::Join { addr }, None),
            Err(err) => {
                error!("{err}");
                return AppExit::error();
            }
        },
        None => {
            let options = ServerOptions {
                port: args.port,
                map: args.map.clone(),
                log: false,
                exit_after: None,
            };
            match ServerHandle::spawn(options) {
                Ok(server) => {
                    let addr = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), server.addr.port());
                    (NetMode::Join { addr }, Some(server))
                }
                Err(err) => {
                    error!("{err}");
                    return AppExit::error();
                }
            }
        }
    };

    app.add_plugins((
        SimPlugins
            .set(ContentPlugin { root: Some(assets) })
            .set(NetPlugin { mode }),
        ClientPlugins,
        DevToolsPlugin {
            screenshot: args.screenshot,
            exit_after: args.exit_after,
            demo: args.demo && server.is_some(),
            level: args.level,
        },
    ))
    .add_systems(Startup, maximize);

    let exit = app.run();
    if let Some(server) = server {
        server.shutdown();
    }
    exit
}

/// Starts maximized, never fullscreen.
fn maximize(mut window: Single<&mut Window, With<PrimaryWindow>>) {
    window.set_maximized(true);
}

fn resolve(target: &str) -> Result<SocketAddr, String> {
    let with_port = if target.contains(':') {
        target.to_owned()
    } else {
        format!("{target}:{DEFAULT_PORT}")
    };
    with_port
        .to_socket_addrs()
        .map_err(|err| format!("cannot resolve `{target}`: {err}"))?
        .find(|addr| addr.is_ipv4())
        .ok_or_else(|| format!("no IPv4 address for `{target}`"))
}
