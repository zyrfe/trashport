# Bootstrap generator for assets/blend/structures/door_frame.blend.
# WARNING: re-running this script OVERWRITES door_frame.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/structures_door_frame.py
#
# A 1 m wall segment with a doorway (0.86 m clear, 2.2 m high), sized and
# trimmed like wall_panel (x = -0.5..0.5, y = -0.1..0.1, 3 m tall) so it drops
# into a run of panels. No door leaf; the header's corrugation lines up with the
# panels' ribs, and the rust stripe carries across the jambs.

import os
import sys

import bpy

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "door_frame"
L.new_scene()

LEN, H = 1.0, 3.0
TH = 0.17          # sheet thickness over the ribs (as wall_panel)
DEPTH = 0.035
RIBS = 8
CAP = 0.1
OPEN_W, OPEN_H = 0.86, 2.2
LINTEL_H = 0.1
STRIPE = (1.0, 1.35)

parts = []
P = parts.append

# ---------------------------------------------------------------- corrugated header above the door
period = LEN / RIBS
xs, fs = [], []
for r in range(RIBS):
    x0 = -LEN / 2 + r * period
    for f, yy in ((0.0, 0.0), (0.2, 0.0), (0.38, 1.0), (0.62, 1.0), (0.8, 0.0)):
        xs.append(x0 + f * period)
        fs.append(yy)
xs.append(LEN / 2)
fs.append(0.0)
z0, z1 = OPEN_H + LINTEL_H, H - CAP


def sheet(side):
    import bmesh
    bm = bmesh.new()
    y_val = side * (TH / 2 - DEPTH)
    y_crest = side * TH / 2
    rows = []
    for z in (z0, z1):
        rows.append([bm.verts.new((x, y_val + (y_crest - y_val) * f, z)) for x, f in zip(xs, fs)])
    for i in range(len(xs) - 1):
        v = (rows[0][i], rows[0][i + 1], rows[1][i + 1], rows[1][i])
        bm.faces.new(v if side < 0 else v[::-1])
    me = bpy.data.meshes.new("sheet")
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new("sheet", me)
    me.materials.append(L.M("sand_panel"))
    L.export_col().objects.link(ob)
    return L.finish(ob, sharp_angle=30)


P(sheet(-1))
P(sheet(1))
P(L.box((LEN, TH - 2 * DEPTH - 0.004, z1 - z0), (0, 0, (z0 + z1) / 2), "dark_metal", bevel=0.0))
# top rail (as wall_panel) and lintel over the opening
P(L.box((LEN, 0.2, CAP), (0, 0, H - CAP / 2), "dark_metal", bevel=0.025, bevel_axes="X"))
P(L.box((LEN, 0.2, LINTEL_H), (0, 0, OPEN_H + LINTEL_H / 2), "dark_metal", bevel=0.02, bevel_axes="X"))

# ---------------------------------------------------------------- jambs
jw = (LEN - OPEN_W) / 2
for sx in (-1, 1):
    xc = sx * (LEN / 2 - jw / 2)
    P(L.box((jw, 0.2, OPEN_H), (xc, 0, OPEN_H / 2), "dark_metal", bevel=0.015, bevel_axes="Z"))
    # rust stripe band continuing the wall stripe
    P(L.box((jw, 0.2 - 0.004, STRIPE[1] - STRIPE[0]), (xc, 0, sum(STRIPE) / 2), "rust", bevel=0.0))
    # hazard wrap on the inside face of each jamb at knee height
    fr = L.frame_from((sx * OPEN_W / 2 - sx * 0.001, 0, 0.55), (0, 1, 0), (0, 0, 1))
    if sx > 0:
        fr = L.frame_from((OPEN_W / 2 - 0.001, 0, 0.55), (0, -1, 0), (0, 0, 1))
    else:
        fr = L.frame_from((-OPEN_W / 2 + 0.001, 0, 0.55), (0, 1, 0), (0, 0, 1))
    parts += L.hazard_band(fr, 0.19, 0.6, stripe=0.06, depth=0.004, name="jamb_hz")
    # dust at the foot of the jamb faces
    for side in (-1, 1):
        P(L.box((jw - 0.01, 0.006, 0.22), (xc, side * 0.1 - side * 0.003, 0.11), L.M("dust", "#BFA27C", 0.95, 0.0),
                bevel=0.0))
# threshold plate
P(L.box((OPEN_W, 0.2, 0.015), (0, 0, 0.0075), "steel", bevel=0.004, seg=1))
for k in range(5):
    P(L.box((OPEN_W - 0.08, 0.012, 0.006), (0, -0.07 + k * 0.035, 0.016), "dark_metal", bevel=0.0))

# ---------------------------------------------------------------- status lights and a sign plate above the door
for side in (-1, 1):
    # everything stays inside the 0.2 m wall thickness (|y| <= 0.1)
    P(L.box((0.34, 0.012, 0.14), (0, side * 0.09, 2.53), "cream", bevel=0.004, seg=1))
    P(L.box((0.06, 0.012, 0.06), (0.11, side * 0.093, 2.53), "teal_glow", bevel=0.004, seg=1))
    P(L.box((0.06, 0.012, 0.06), (-0.11, side * 0.093, 2.53), "dark_metal", bevel=0.004, seg=1))
    fr = L.frame_from((0.0, side * 0.0962, 2.53), (-side, 0, 0), (0, 0, 1))
    parts += L.planet_logo(fr, 0.022, "rust", "rust", depth=0.001, gap_mat="cream", name="door_logo")

body = L.join(parts, ID)
print("TRIS", L.tri_count())

# preview: the door frame in a run of wall panels appended from wall_panel.blend
panel_path = os.path.join(L.BLEND_ROOT, "structures", "wall_panel.blend")
extra = []
if os.path.exists(panel_path):
    with bpy.data.libraries.load(panel_path, link=False) as (src, dst):
        dst.meshes = ["wall_panel"]
    me = dst.meshes[0]
    for i, x in enumerate((-1.0, 1.0)):
        o = bpy.data.objects.new("wall_pv%d" % i, me)
        o.location = (x, 0, 0)
        L.preview_col().objects.link(o)
        extra.append(o)
L.setup_preview(objs=[body] + extra, figure=(0.0, 0.9, 0), az=28, el=30)
L.render_preview(ID)
for o in extra:
    bpy.data.objects.remove(o)
L.save("structures", ID)
