//! Dedicated headless server: `cargo run -p server -- --port 7777`.

use std::sync::atomic::AtomicBool;
use std::time::Duration;

use bevy::app::AppExit;
use clap::Parser;
use server::{ServerOptions, run, server_app};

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
}

fn main() -> AppExit {
    let args = Args::parse();
    let options = ServerOptions {
        port: args.port,
        map: args.map,
        log: true,
        exit_after: args.exit_after.map(Duration::from_secs_f32),
    };
    let mut app = server_app(&options);
    if let Some(id) = args.scenario {
        app.insert_resource(sim::scenario::StartingScenario::new_game(id));
    }
    run(app, &AtomicBool::new(false), options.exit_after, |result| {
        if let Err(err) = result {
            eprintln!("{err}");
        }
    })
}
