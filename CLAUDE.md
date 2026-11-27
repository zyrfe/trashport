# Trashport

A silly, chaotic spaceport management game. Design scope: `docs/SCOPE.md`. Concept art: `docs/concepts/`.

## Stack

- Rust, Bevy 0.20.1. macOS first, then Windows.
- Bevy 0.20 is recent. Do not write Bevy code from memory. Read the source and examples in `~/.cargo/registry/src/*/bevy*-0.20.1/` or docs.rs first.
- Networking: server-authoritative with `bevy_replicon` 0.45 and `bevy_replicon_renet` 0.21. Singleplayer runs an in-process server, so there is one code path.
- Blender 5.2 at `/Applications/Blender.app/Contents/MacOS/Blender` for assets.

## Layout

One crate per major functional area. Each area crate exposes a Bevy plugin and owns its own types, systems and tests. `sim` and `client` are thin crates that assemble area plugins; they hold no logic of their own.

| Path | Holds |
|---|---|
| `crates/protocol` | Shared vocabulary only: coordinates, ids, commands, replicated components, data definitions |
| `crates/grid` | Chunked tile grid, edge walls, levels, grid replication |
| `crates/net` | Replicon and transport wiring, hosting, joining, players |
| `crates/build` | Construction: floor, wall and object commands and their validation |
| `crates/content` | Finds `assets/`, loads RON data files and model sidecars. Usable headless |
| `crates/clock` | Fixed tick, game speed, the `SimSet` phases |
| `crates/rooms` | Rooms and bays: designated floor with a type, requirements, and whether it works |
| `crates/nav` | Pathfinding: walkability, routes, flow fields |
| `crates/fields` | Per-tile byte fields (grime, litter, later wear and contamination), low-rate replication |
| `crates/jobs` | The job board: work posted by world state, claimed by staff |
| `crates/peons` | Everything that walks: staff and patrons, needs, behaviour |
| `crates/grime` | Cleanliness: grime, litter, bins, cleaning jobs |
| `crates/wear` | Object wear, breakdowns, repair jobs |
| `crates/pests` | Nests, vermin, what they damage, how they are cleared |
| `crates/profile` | Port reputation, appeal, class (gas station up to full-service spaceport) and its objectives |
| `crates/research` | Research points, projects, unlocks, and the modifiers other systems apply |
| `crates/ships` | Ship traffic: schedules, landing, docking, fuelling, departure |
| `crates/economy` | Goods, stock, prices, wallets, ledger |
| `crates/camera` | Orbit camera and level view |
| `crates/view` | Model loading and drawing of replicated entities |
| `crates/buildtools` | Build-mode tool state, mouse gestures, placement ghost |
| `crates/ui` | HUD, build toolbar, panels |
| `crates/devtools` | Dev flags (`--demo`, `--screenshot`, `--exit-after`) and the demo script |
| `crates/sim` | Plugin group of the headless area crates. Runs with no window, tested with `cargo test` |
| `crates/client` | Plugin group of the rendering and input crates |
| `crates/server` | Headless dedicated server binary |
| `crates/game` | The shipped binary: client plus in-process server |
| `tools/assetpipe` | Blender integration: the export pipeline, run from the game's build |

Headless area crates (`content`, `net`, `clock`, `grid`, `build`, `nav`, `fields`, `jobs`, `peons`, `ships`, `economy`, `grime`, `wear`, `pests`, `profile`, `research`, `rooms`) must not depend on rendering or windowing. Area crates talk to each other through types and messages in `protocol`, so `grime`, `wear` and `pests` do not depend on `peons`, `ships` or `economy`. Replicated types and commands are registered in their own headless area crate, never in a client crate. A new functional area gets a new crate, not a new module in an existing one.
| `assets/data/` | RON data files: objects, goods, ships, species |
| `assets/blend/<category>/<id>.blend` | Asset sources. The source of truth, edited in Blender |
| `assets/models/<category>/<id>.glb` | Generated exports. Never edit by hand |

## Rules

- Simulation logic lives in the headless area crates and must not depend on rendering or windowing.
- Clients change the world only by sending commands. The server validates and applies them.
- Tiles are not entities. The grid is chunked arrays. Every coordinate carries a `level`.
- Walls sit on tile edges, centred on the grid line. Each edge is stored once.
- Fixed simulation tick of 10 per second. Game speed runs more ticks.
- Content is data. Adding a cabinet, good, ship or species should mean editing a RON file and adding a model, not writing code.
- The window starts maximized, never fullscreen.
- No OS dialogs or blocking prompts. Confirmations are drawn in the game's own UI.

## Asset contract

- 1 Blender unit = 1 metre = 1 tile. Blender Z is up.
- The model's front faces Blender −Y.
- Origin at floor level, at the centre of the footprint.
- Only the collection named `Export` is exported. Reference images, lights and cameras stay outside it.
- Interaction points are empties named `socket.<name>` inside `Export`, for example `socket.use`, `socket.ramp`, `socket.fuel`.
- A socket's front is its own −Y axis, the same as a model's. A character standing on a socket faces the socket's front, so a `socket.use` in front of a cabinet is rotated to point its −Y at the cabinet. In the sidecar this is `yaw`, where 0 faces +Z in Bevy space.
- Characters carry actions named `Idle` and `Walk`.
- Materials use Principled BSDF with plain base colour, roughness and metallic, or image textures packed in the file. No procedural node textures; they do not export.
- Categories: `props`, `structures`, `ships`, `characters`.
- A model that is missing at runtime is replaced by a placeholder box, so missing art never blocks gameplay work.

## Commands

- `cargo run --release` runs the main game from the workspace root, hosting in-process.
- `cargo test --workspace` runs the tests.
- `cargo run -p assetpipe` exports changed `.blend` files.
- `TRASHPORT_SKIP_ASSETS=1` skips the Blender export step in a build.
- Dev flags on the game: `--demo`, `--speed <0-3>`, `--screenshot <png>`, `--screenshot-at t1,t2`, `--exit-after <s>`, `--select <what>`, `--focus x,z`, `--zoom <m>`, `--ledger`.

## Working in parallel

When several agents work at once, each owns named crates and edits nothing else. Each uses its own build folder (`CARGO_TARGET_DIR=target/agents/<name>`) so builds do not queue behind each other. Run builds, tests and the game in the foreground with a timeout; do not start background work and wait on it.
