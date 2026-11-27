# Renders every character side by side (close and from the game camera) into
# assets/blend/_previews/characters_lineup*.png. Appends copies into a scratch
# scene; never saves any .blend.
#
#   Blender -b --python characters_lineup.py -- axolotl toad bruiser octopod

import math
import os
import sys

import bpy

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import characters_lib as L  # noqa: E402
import characters_preview as P  # noqa: E402


def main(ids):
    bpy.ops.wm.read_factory_settings(use_empty=True)
    prev = bpy.data.collections.new("Preview")
    bpy.context.scene.collection.children.link(prev)
    L.setup_preview(prev)
    for o in prev.objects:
        if o.name.startswith("PreviewTile"):
            bpy.data.objects.remove(o)
    sc = bpy.context.scene
    spacing = 1.25
    x0 = -spacing * (len(ids) - 1) / 2
    for i, cid in enumerate(ids):
        path = os.path.join(L.CHAR_DIR, cid + ".blend")
        with bpy.data.libraries.load(path, link=False) as (src, dst):
            dst.collections = ["Export"]
        coll = dst.collections[0]
        coll.name = "Export_" + cid
        sc.collection.children.link(coll)
        rig = next(o for o in coll.all_objects if o.type == "ARMATURE")
        rig.location.x = x0 + i * spacing
        ad = rig.animation_data
        walk = next(t.strips[0].action for t in ad.nla_tracks if t.name == "Walk")
        ad.action = walk
        ad.action_slot = walk.slots[0]
    sc.frame_set(5)
    cam = sc.camera
    P.place_camera(cam, (0, 0, 0.9), 0, 6, 11.5, lens=50)
    P.render(os.path.join(L.PREVIEW_DIR, "characters_lineup.png"), 1200, 560)
    P.place_camera(cam, (0, 0, 0.5), 40, 40, 17.5, lens=50)
    P.render(os.path.join(L.PREVIEW_DIR, "characters_lineup_game.png"), 900, 560)


if __name__ == "__main__":
    main(sys.argv[sys.argv.index("--") + 1:])
