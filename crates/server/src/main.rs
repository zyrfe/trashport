//! Dedicated headless server: `cargo run -p server -- --port 7777`. It logs
//! a join code for players; `--portmap` asks the router to open the port,
//! `--public-address <ip>` names the address players reach it at.
//!
//! Games in save slots:
//!
//! ```text
//! cargo run -p server -- --slot "My port" --new [--scenario inherited_station] [--seed 3]
//! cargo run -p server -- --slot "My port" --load [--save auto-1]
//! ```

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use bevy::app::AppExit;
use clap::Parser;
use server::{
    GameOptions, GameStart, LoadGame, NewGame, ServerOptions, prepare_game, run, server_app,
};
use sim::save::SaveKind;

/// Trashport dedicated server.
#[derive(Parser, Debug)]
struct Args {
    /// UDP port to listen on.
    #[arg(long, default_value_t = sim::net::DEFAULT_PORT)]
    port: u16,
    /// Map id from assets/data/maps.ron.
    #[arg(long)]
    map: Option<String>,
    /// Quit after this many seconds.
    #[arg(long, value_name = "SECONDS")]
    exit_after: Option<f32>,
    /// Start a new game from this scenario in assets/data/scenarios.ron,
    /// with the guide, such as `inherited_station`. An empty lot without.
    #[arg(long)]
    scenario: Option<String>,
    /// The save slot to play in, by name or id. With `--new` it is made;
    /// with `--load` (the default) its latest save is loaded.
    #[arg(long)]
    slot: Option<String>,
    /// Start a new game in a new slot named by `--slot`.
    #[arg(long, requires = "slot", conflicts_with = "load")]
    new: bool,
    /// Load the game in `--slot` and carry on.
    #[arg(long, requires = "slot")]
    load: bool,
    /// With `--load`: which save of the slot, `current`, `auto-1` to
    /// `auto-3` or `manual`.
    #[arg(long, default_value = "current", value_parser = parse_kind)]
    save: SaveKind,
    /// With `--new`: mix this into every random source; 0 is the usual game.
    #[arg(long, default_value_t = 0)]
    seed: u64,
    /// With `--new`: no guide.
    #[arg(long)]
    no_guide: bool,
    /// The saves folder, instead of TRASHPORT_SAVES or the platform's.
    #[arg(long, value_name = "DIR")]
    saves: Option<PathBuf>,
    /// Real seconds between autosaves; 0 for none.
    #[arg(long, default_value_t = sim::save::DEFAULT_AUTOSAVE_SECS)]
    autosave: u32,
    /// Ask the router to open the port (UPnP, NAT-PMP or PCP). Off by
    /// default: a rented server has its own public address.
    #[arg(long)]
    portmap: bool,
    /// The address players reach this server at, `IP` or `IP:PORT`, for
    /// the join code, when the machine's own address is not it (a cloud
    /// server behind its provider's NAT, or a port forwarded by hand).
    #[arg(long, value_name = "IP[:PORT]", value_parser = sim::net::parse_public_address)]
    public_address: Option<std::net::SocketAddr>,
}

fn parse_kind(text: &str) -> Result<SaveKind, String> {
    SaveKind::parse(text)
        .ok_or_else(|| format!("`{text}`: use current, auto-1, auto-2, auto-3 or manual"))
}

fn main() -> AppExit {
    let args = Args::parse();
    let mut options = ServerOptions {
        port: args.port,
        map: args.map.clone(),
        log: true,
        exit_after: args.exit_after.map(Duration::from_secs_f32),
        // A dedicated server is for other players: always open, and it
        // logs the join code.
        hosting: sim::net::HostOptions {
            open: true,
            portmap: args.portmap,
            public_address: args.public_address,
            ..Default::default()
        },
    };
    let start = match &args.slot {
        None => GameStart::Unsaved,
        Some(slot) if args.new => GameStart::New(NewGame {
            name: slot.clone(),
            scenario: args.scenario.clone(),
            guide: !args.no_guide,
            map: args.map.clone(),
            seed: args.seed,
        }),
        Some(slot) => GameStart::Load(LoadGame {
            slot: slot.clone(),
            save: args.save,
        }),
    };
    let unsaved = start == GameStart::Unsaved;
    let game = GameOptions {
        start,
        saves: args.saves.clone(),
        autosave_secs: args.autosave,
    };
    let prepared = match prepare_game(&mut options, &game) {
        Ok(prepared) => prepared,
        Err(err) => {
            eprintln!("{err}");
            return AppExit::error();
        }
    };
    let mut app = server_app(&options);
    if unsaved && let Some(id) = args.scenario {
        app.insert_resource(sim::scenario::StartingScenario::new_game(id));
    }
    prepared.apply(&mut app);
    run(app, &AtomicBool::new(false), options.exit_after, |result| {
        if let Err(err) = result {
            eprintln!("{err}");
        }
    })
}
