# Bootstrap generator for assets/blend/structures/wall_post.blend.
# WARNING: re-running this script OVERWRITES wall_post.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/structures_wall_post.py
#
# 0.25 x 0.25 m, 3 m tall, centred on the grid point where wall panels meet.
# Its plinth, stripe band and cap line up with wall_panel's kick plate, rust
# stripe and top rail. The preview appends wall_panel.blend to show a junction
# (the appended panels are removed again before saving).

import math
import os
import sys

import bpy

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "wall_post"
L.new_scene()

H = 3.0
parts = []
P = parts.append

# plinth with a hazard wrap (matches the wall's 0.2 m kick plate)
P(L.box((0.236, 0.236, 0.2), (0, 0, 0.1), "dark_metal", bevel=0.02))
for k in range(4):
    a = math.radians(k * 90)
    nx, ny = math.sin(a), -math.cos(a)
    fr = L.frame_from((nx * 0.1185, ny * 0.1185, 0.1), (math.cos(a), math.sin(a), 0), (0, 0, 1))
    parts += L.hazard_band(fr, 0.2, 0.12, stripe=0.05, depth=0.003, name="post_hz")
# shaft
P(L.box((0.21, 0.21, H - 0.3), (0, 0, 0.2 + (H - 0.3) / 2), "dark_metal", bevel=0.025))
# rust-orange band at the wall stripe height
P(L.box((0.226, 0.226, 0.35), (0, 0, 1.175), "rust", bevel=0.012))
# dust band low on the shaft
P(L.box((0.214, 0.214, 0.2), (0, 0, 0.31), L.M("dust", "#BFA27C", 0.95, 0.0), bevel=0.012))
# cap (matches the 0.1 m top rail)
P(L.box((0.25, 0.25, 0.1), (0, 0, H - 0.05), "dark_metal", bevel=0.025))
P(L.box((0.17, 0.17, 0.04), (0, 0, H - 0.1 - 0.02), "dark_metal", bevel=0.01))
# bolts on the plinth top and the cap face
for sx in (-1, 1):
    for sy in (-1, 1):
        P(L.cyl(0.014, 0.014, (sx * 0.095, sy * 0.095, 0.205), "steel", verts=6, bevel=0.0))
for sx in (-1, 1):
    for sy in (-1, 1):
        P(L.cyl(0.013, 0.012, (sx * 0.085, sy * 0.085, H - 0.004), "steel", verts=6, bevel=0.0))

body = L.join(parts, ID)
print("TRIS", L.tri_count())

# preview: a T junction of wall panels appended from wall_panel.blend
panel_path = os.path.join(L.BLEND_ROOT, "structures", "wall_panel.blend")
extra = []
if os.path.exists(panel_path):
    with bpy.data.libraries.load(panel_path, link=False) as (src, dst):
        dst.meshes = ["wall_panel"]
    me = dst.meshes[0]
    for i, (loc, rz) in enumerate((((0.5, 0, 0), 0), ((-0.5, 0, 0), 0), ((0, 0.5, 0), 90))):
        o = bpy.data.objects.new("wall_pv%d" % i, me)
        o.location = loc
        o.rotation_euler = (0, 0, math.radians(rz))
        L.preview_col().objects.link(o)
        extra.append(o)
L.setup_preview(objs=[body] + extra, figure=(1.2, -0.7, 0), az=32, el=32)
L.render_preview(ID)
for o in extra:
    bpy.data.objects.remove(o)
L.remove_preview_copies()
L.save("structures", ID)
