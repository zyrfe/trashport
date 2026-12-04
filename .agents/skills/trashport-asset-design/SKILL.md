---
name: trashport-asset-design
description: Design, revise and show Trashport Blender props, characters and staged scenes. Use when a Trashport chat message starts with /asset, or when asked to model an asset or capture its actual game geometry for review.
---

Work from the Trashport workspace root. Consult the asset contract in CLAUDE.md and the closest existing model in assets/blend. The sketches in docs/concepts are art direction. Use the .blend as the editable source, with geometry, materials, rigs and interaction sockets in its Export collection. Keep presentation cameras and lights outside Export. For a new model, nearby scripts in assets/blend/_bootstrap illustrate the project's scale, palette and construction methods. Several regenerate and overwrite their named source file, so inspect the destination before using one.

Use the standalone Bevy showcase to check the art. Build the viewer once with `cargo build -p showcase`. Rebuild it after changes to its code. Each invocation of the resulting executable checks the referenced Blender sources, exports changes through assetpipe, reads the current scene data and frames the models. Blender is needed for a changed source. Assets can be reviewed before they have a catalogue entry.

From the project root, capture a single asset or a staged shot:

```sh
target/debug/showcase props/rock_oven -o target/showcase/rock-oven.png
target/debug/showcase characters/octopod -o target/showcase/octopod.png
target/debug/showcase tools/showcase/scenes/noodle-stop.ron -o target/showcase/noodle-stop.png
```

For a composition, use the RON example in tools/showcase/scenes. Each instance selects a category/id, a translation in metres (Y up, +Z forward) and a yaw in degrees. Camera azimuth and elevation are in degrees. Use the same recipe to compare revisions. Use the game's existing offscreen demo for reviews that depend on simulation, animation timing or gameplay interactions.

After a successful capture, open the newly written PNG with view_image. Check the silhouette, framing, material colours and, in a scene, character scale and reach. Show the actual PNG inline in the response and link the editable source or shot recipe when useful. Keep exploratory PNGs in target/showcase and give comparisons distinct filenames.
