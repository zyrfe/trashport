# Bootstrap generator for assets/blend/structures/wall_panel.blend.
# WARNING: re-running this script OVERWRITES wall_panel.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/structures_wall_panel.py
#
# 1 m along X (x = -0.5..0.5), 0.2 m thick (y = -0.1..0.1), 3 m tall, centred on
# the origin so it straddles the grid line. Corrugated sheet on both faces with
# 8 ribs per metre; both ends sit in the middle of a valley, and the kick plate,
# stripe and top rail run straight through the ends, so panels tile end to end.

import math
import os
import sys

import bmesh
import bpy

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "wall_panel"
L.new_scene()

LEN, TH, H = 1.0, 0.17, 3.0   # TH is the sheet thickness over the ribs; trims are 0.2
KICK = 0.2            # kick plate height
CAP = 0.1             # top rail height
STRIPE = (1.0, 1.35)  # rust-orange stripe band
RIBS = 8
DEPTH = 0.035         # rib depth

parts = []
P = parts.append

# ---------------------------------------------------------------- corrugated sheets
# x profile for one rib (fractions of the period): valley, rise, crest, fall.
period = LEN / RIBS
xs, ys = [], []
for r in range(RIBS):
    x0 = -LEN / 2 + r * period
    for f, yy in ((0.0, 0.0), (0.2, 0.0), (0.38, 1.0), (0.62, 1.0), (0.8, 0.0)):
        xs.append(x0 + f * period)
        ys.append(yy)
xs.append(LEN / 2)
ys.append(0.0)

zrows = [KICK, 0.42, STRIPE[0], STRIPE[1], 2.25, H - CAP]


def sheet(side):
    """side = -1 for the front (-Y) face, +1 for the back."""
    bm = bmesh.new()
    y_val = side * (TH / 2 - DEPTH)
    y_crest = side * TH / 2
    grid = []
    for z in zrows:
        row = []
        for x, f in zip(xs, ys):
            row.append(bm.verts.new((x, y_val + (y_crest - y_val) * f, z)))
        grid.append(row)
    mats = ["sand_panel", "rust", "rust_stain", L.M("dust", "#BFA27C", 0.95, 0.0)]
    faces = []
    for j in range(len(zrows) - 1):
        for i in range(len(xs) - 1):
            v = (grid[j][i], grid[j][i + 1], grid[j + 1][i + 1], grid[j + 1][i])
            if side > 0:
                v = v[::-1]
            fc = bm.faces.new(v)
            zc = (zrows[j] + zrows[j + 1]) / 2
            xc = (xs[i] + xs[i + 1]) / 2
            mi = 0
            if STRIPE[0] <= zc <= STRIPE[1]:
                mi = 1
            # a short rust streak in one valley, bleeding down from the top rail
            col = int((xc + LEN / 2) / period)
            if zc > 2.25 and col == (2 if side < 0 else 5) and ys[i] == 0.0 and ys[i + 1] == 0.0:
                mi = 2
            # desert dust kicked up along the bottom of the sheet
            if zc < 0.42:
                mi = 3
            fc.material_index = mi
            faces.append(fc)
    me = bpy.data.meshes.new("sheet")
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new("sheet", me)
    for m in mats:
        me.materials.append(L.M(m))
    L.export_col().objects.link(ob)
    return L.finish(ob, sharp_angle=30)


P(sheet(-1))
P(sheet(+1))
# core between the sheets (also closes the ends)
P(L.box((LEN, TH - 2 * DEPTH - 0.004, H - KICK - CAP), (0, 0, (H + KICK - CAP) / 2), "dark_metal", bevel=0.0))

# ---------------------------------------------------------------- kick plate and top rail
P(L.box((LEN, 0.188, KICK), (0, 0, KICK / 2), "dark_metal", bevel=0.02, bevel_axes="X"))
P(L.box((LEN, 0.2, CAP), (0, 0, H - CAP / 2), "dark_metal", bevel=0.025, bevel_axes="X"))
# small rail at the top of the stripe
for side in (-1, 1):
    P(L.box((LEN, 0.014, 0.035), (0, side * (TH / 2 + 0.006), STRIPE[1] + 0.017), "dark_metal", bevel=0.006,
            bevel_axes="X"))
# rivets along the kick plate and top rail (kept away from the ends)
for side in (-1, 1):
    for x in (-0.3125, 0.0625, 0.3125):
        P(L.cyl(0.014, 0.008, (x, side * 0.096, KICK - 0.05), "steel", verts=6, rot=(90, 0, 0), bevel=0.0))

body = L.join(parts, ID)
print("TRIS", L.tri_count())

# preview: a run of three panels to show the seamless tiling
copies = L.preview_copies(body, [(-1, 0, 0), (1, 0, 0)])
L.setup_preview(objs=[body] + copies, figure=(2.0, -0.6, 0), az=28, el=30)
L.render_preview(ID)
L.remove_preview_copies()
L.save("structures", ID)
