//! Save slots from the command line: list them, look inside, check a save
//! loads, and make ready-made bases from the scripted ports.
//!
//! ```text
//! cargo run -p server --bin slots -- list
//! cargo run -p server --bin slots -- show "Promenade day 5" [--sections peons,ships] [--save auto-1]
//! cargo run -p server --bin slots -- verify "Promenade day 5" [--ticks 600]
//! cargo run -p server --bin slots -- make promenade --days 5 [--name "Promenade day 5"] [--seed 3]
//! cargo run -p server --bin slots -- rename <slot> <new name>
//! cargo run -p server --bin slots -- duplicate <slot> <new name>
//! cargo run -p server --bin slots -- delete <slot> --yes
//! ```
//!
//! The saves folder is `TRASHPORT_SAVES`, or the platform's data folder;
//! `--saves <dir>` overrides both.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use bevy::prelude::*;
use clap::{Parser, Subcommand};
use server::ports::{self, Port};
use sim::protocol::clock::GameClock;
use sim::protocol::economy::Money;
use sim::protocol::save::SaveReason;
use sim::save::{PendingLoad, SaveKind, SavesRoot, SlotState, format, slots};

#[derive(Parser)]
#[command(about = "Trashport save slots")]
struct Args {
    /// The saves folder, instead of TRASHPORT_SAVES or the platform's.
    #[arg(long, global = true, value_name = "DIR")]
    saves: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Every slot, the most recently played first.
    List,
    /// A slot's metadata, its saves, and a dump of chosen sections.
    Show {
        slot: String,
        /// Which save: current, auto-1..auto-3, manual.
        #[arg(long, default_value = "current")]
        save: String,
        /// Sections to dump as text, comma-separated, or `all`.
        #[arg(long, value_delimiter = ',')]
        sections: Vec<String>,
    },
    /// Loads a save into a headless server and runs it a little.
    Verify {
        slot: String,
        #[arg(long, default_value = "current")]
        save: String,
        /// Ticks to run after loading.
        #[arg(long, default_value_t = 100)]
        ticks: u64,
    },
    /// Makes a slot from a scripted port played for some game days.
    Make {
        /// gas-station, truck-stop, promenade, grand-promenade, back-kitchen or
        /// inherited-station.
        port: String,
        #[arg(long, default_value_t = 1)]
        days: u64,
        /// The slot's name; "<port> day <n>" by default.
        #[arg(long)]
        name: Option<String>,
        #[arg(long, default_value_t = 0)]
        seed: u64,
    },
    /// Renames a slot.
    Rename { slot: String, name: String },
    /// Copies a slot under a new name, to experiment on.
    Duplicate { slot: String, name: String },
    /// Deletes a slot and every save in it.
    Delete {
        slot: String,
        /// Really delete it.
        #[arg(long)]
        yes: bool,
    },
}

fn main() -> ExitCode {
    let args = Args::parse();
    let root = SavesRoot::or_default(args.saves);
    match run(&root, args.command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("{err}");
            ExitCode::FAILURE
        }
    }
}

fn kind(text: &str) -> Result<SaveKind, String> {
    SaveKind::parse(text)
        .ok_or_else(|| format!("`{text}`: use current, auto-1, auto-2, auto-3 or manual"))
}

fn run(root: &SavesRoot, command: Command) -> Result<(), String> {
    match command {
        Command::List => {
            println!("saves in {root}");
            for slot in slots::list_slots(root) {
                let state = match &slot.state {
                    SlotState::Ready => String::new(),
                    SlotState::Empty => "  (not saved yet)".into(),
                    SlotState::Unusable(why) => format!("  UNUSABLE: {why}"),
                };
                println!(
                    "  {:<28} {:<24} {} {}{state}",
                    slot.id.0,
                    slot.meta.name,
                    slot.meta.summary,
                    Money(slot.meta.wallet).whole()
                );
            }
            Ok(())
        }
        Command::Show {
            slot,
            save,
            sections,
        } => {
            let entry = slots::find_slot_named(root, &slot).map_err(|e| e.to_string())?;
            println!("{}", entry.dir.display());
            println!(
                "{}",
                ron::ser::to_string_pretty(&entry.meta, Default::default()).unwrap_or_default()
            );
            for save in slots::saves_in(&entry.dir) {
                match save.info {
                    Ok(info) => println!(
                        "  {:<8} {} ({})",
                        save.kind.to_string(),
                        info.summary,
                        info.reason
                    ),
                    Err(why) => println!("  {:<8} cannot be read: {why}", save.kind.to_string()),
                }
            }
            let path = entry.dir.join(kind(&save)?.file_name());
            let file = slots::read_save(&path).map_err(|e| e.to_string())?;
            println!(
                "{save}: game {} , {} entities",
                file.header.game_version, file.header.entities
            );
            for section in &file.sections {
                println!(
                    "  {:<10} v{} {:>9} bytes",
                    section.name,
                    section.version,
                    section.data.len()
                );
            }
            for section in &file.sections {
                if sections.iter().any(|s| s == "all" || *s == section.name) {
                    println!("--- {} ---", section.name);
                    println!("{}", format::dump(&section.data)?);
                }
            }
            Ok(())
        }
        Command::Verify { slot, save, ticks } => {
            let entry = slots::find_slot_named(root, &slot).map_err(|e| e.to_string())?;
            let path = entry.dir.join(kind(&save)?.file_name());
            let started = Instant::now();
            let pending = PendingLoad::read(&path).map_err(|e| e.to_string())?;
            let summary = pending.file.header.info.summary.clone();
            let mut app = ports::server_with(|app| {
                app.insert_resource(pending);
            });
            if let Some(failed) = app.world().get_resource::<sim::save::LoadFailed>() {
                return Err(failed.0.clone());
            }
            let loaded = app
                .world()
                .get_resource::<sim::save::Loaded>()
                .cloned()
                .ok_or("the save was not loaded")?;
            println!(
                "loaded {summary} in {:.0} ms; skipped {:?}, new {:?}, migrated {:?}",
                started.elapsed().as_secs_f64() * 1000.0,
                loaded.report.skipped,
                loaded.report.missing,
                loaded.report.migrated
            );
            for line in &loaded.report.data_changed {
                println!("the game data has changed since this was saved: {line}");
            }
            for line in &loaded.report.dropped {
                println!("dropped on load: {line}");
            }
            for _ in 0..ticks {
                ports::step(&mut app);
            }
            let world = app.world_mut();
            let tick = world.resource::<GameClock>().tick;
            let info = sim::save::save_info(world, None);
            println!("ran {ticks} ticks to tick {tick}: {}", info.summary);
            Ok(())
        }
        Command::Make {
            port,
            days,
            name,
            seed,
        } => {
            let chosen = Port::named(&port).ok_or_else(|| {
                let names: Vec<&str> = ports::STANDARD.iter().map(|(id, _)| *id).collect();
                format!("no port `{port}`; choose from {}", names.join(", "))
            })?;
            let name = name.unwrap_or_else(|| format!("{} day {}", chosen.label, days));
            let started = Instant::now();
            let mut app = chosen.build_new(seed);
            ports::play(&mut app, chosen, days, |_, _| {});
            let entry = slots::create_slot(
                root,
                &slots::NewSlot {
                    name: name.clone(),
                    scenario: app
                        .world()
                        .get_resource::<sim::protocol::scenario::ScenarioInfo>()
                        .map(|info| info.id.clone()),
                    map: app
                        .world()
                        .get_resource::<sim::protocol::site::Site>()
                        .map(|site| site.map.clone()),
                    seed,
                },
            )
            .map_err(|e| e.to_string())?;
            let world = app.world_mut();
            world.insert_resource(sim::save::ActiveSlot {
                root: root.clone(),
                id: entry.id.clone(),
                name: entry.meta.name.clone(),
                autosave_secs: 0,
                save_at_start: false,
            });
            let bytes = sim::save::save_blocking(world, SaveReason::Manual)
                .ok_or("no slot")?
                .map_err(|e| e.to_string())?;
            let info = sim::save::save_info(world, None);
            println!(
                "made slot “{name}” ({}) in {:.1} s: {}, {} KB, in {}",
                entry.id,
                started.elapsed().as_secs_f64(),
                info.summary,
                bytes / 1024,
                entry.dir.display()
            );
            Ok(())
        }
        Command::Rename { slot, name } => {
            let entry = slots::find_slot_named(root, &slot).map_err(|e| e.to_string())?;
            let renamed = slots::rename_slot(root, &entry.id, &name).map_err(|e| e.to_string())?;
            println!("renamed to “{}” ({})", renamed.meta.name, renamed.id);
            Ok(())
        }
        Command::Duplicate { slot, name } => {
            let entry = slots::find_slot_named(root, &slot).map_err(|e| e.to_string())?;
            let copy = slots::duplicate_slot(root, &entry.id, &name).map_err(|e| e.to_string())?;
            println!("copied to “{}” ({})", copy.meta.name, copy.id);
            Ok(())
        }
        Command::Delete { slot, yes } => {
            let entry = slots::find_slot_named(root, &slot).map_err(|e| e.to_string())?;
            if !yes {
                return Err(format!(
                    "this deletes “{}” and every save in it; run again with --yes",
                    entry.meta.name
                ));
            }
            slots::delete_slot(root, &entry.id).map_err(|e| e.to_string())?;
            println!("deleted “{}”", entry.meta.name);
            Ok(())
        }
    }
}
