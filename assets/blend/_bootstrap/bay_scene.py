# Renders the "bay" batch together as a small diner in a 4 x 5 m bay, seen
# from the game camera, into assets/blend/_previews/bay_scene.png. Appends
# copies of the props, the floor tile, the wall panel and post and a few
# characters into a scratch scene; never saves any .blend.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_scene.py

import math
import os
import sys

import bpy
from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

FZ = 0.03     # top of the floor tiles; props stand on them

L.new_scene()
pc = L.preview_col()


def place(category, asset_id, loc, rot_z=0.0):
    """Linked copy of an asset's Export mesh in Preview (appending it once)."""
    src = bpy.data.objects.get("ref_" + asset_id)
    if src is None:
        src = ML.append_object(category, asset_id)
        src.location = (0, 0, -50)           # park the original out of sight
    c = ML.ref_copy(src, (loc[0], loc[1], loc[2] if len(loc) > 2 else FZ), rot_z)
    return c


def character(cid, loc, rot_z, frame=1):
    path = os.path.join(L.BLEND_ROOT, "characters", cid + ".blend")
    with bpy.data.libraries.load(path, link=False) as (src, dst):
        dst.collections = ["Export"]
    coll = dst.collections[0]
    coll.name = "Export_" + cid
    pc.children.link(coll)
    rig = next(o for o in coll.all_objects if o.type == "ARMATURE")
    rig.location = (loc[0], loc[1], FZ)
    rig.rotation_euler = (0, 0, math.radians(rot_z))
    ad = rig.animation_data
    if ad is not None:
        idle = next((t.strips[0].action for t in ad.nla_tracks if t.name == "Idle"), None)
        if idle is not None:
            ad.action = idle
            ad.action_slot = idle.slots[0]
    return rig


# ---------------------------------------------------------------- floor, walls
for ix in range(4):
    for iy in range(6):
        place("structures", "floor_tile", (-1.5 + ix, -3.0 + iy, 0.0), 90 * ((ix * 3 + iy) % 4))
for x in (-1.5, -0.5, 0.5, 1.5):
    place("structures", "wall_panel", (x, 2.5, FZ))
for y in (-2.0, -1.0, 0.0, 1.0, 2.0):
    place("structures", "wall_panel", (-2.0, y, FZ), 90)
    place("structures", "wall_panel", (2.0, y, FZ), 90)
for (x, y) in ((-2.0, 2.5), (2.0, 2.5), (-2.0, -2.5), (2.0, -2.5)):
    place("structures", "wall_post", (x, y, FZ))

# ---------------------------------------------------------------- furniture: a small diner
place("props", "grill_unit", (-1.0, 2.0))
place("props", "service_counter", (-1.0, 0.0))
place("props", "table_set", (1.0, 1.5))
place("props", "table_set", (1.0, -0.5), 45)
place("props", "planter", (-1.5, -2.0))
place("props", "sign_food", (-0.4, -3.1), 25)

# ---------------------------------------------------------------- a few people for life and scale
character("axolotl", (-1.0, 2.0 - 0.8), 180)       # cook at the grill's staff socket, facing it
character("toad", (-0.75, 0.8), 0)                  # behind the counter at its staff socket
character("lizard", (-1.0, -0.8), 180)              # customer at the counter's use socket
character("octopod", (0.15, -1.6), 150)             # wandering in, eyeing the counter

bpy.context.view_layer.update()
objs = [o for o in pc.all_objects if o.type == "MESH" and o.location.z > -10]
L.setup_preview(objs=objs, az=22, el=40, res=(1280, 800))
sc = bpy.context.scene
sc.frame_set(1)
ML.aim_camera((0.0, 0.0, 0.6), 22, 40, 17.5, lens=50, res=(1280, 800))
sc.eevee.taa_render_samples = 64
ML.render_to(os.path.join(B.PREVIEW_DIR, "bay_scene.png"))
# a closer look and the opposite angle, scratch only
ML.aim_camera((0.0, 0.3, 0.8), 22, 34, 10.5, lens=50, res=(1280, 800))
ML.render_to(os.path.join(B.TMP, "bay_scene_close.png"))
ML.aim_camera((0.0, 0.0, 0.6), -35, 40, 17.5, lens=50, res=(1280, 800))
ML.render_to(os.path.join(B.TMP, "bay_scene_left.png"))
