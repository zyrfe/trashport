# Bootstrap generator for assets/blend/props/pest_trap.blend.
# WARNING: re-running this script OVERWRITES pest_trap.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/mess_pest_trap.py
#
# A comic contraption trap, small within its 1 x 1 tile and about 0.4 m tall:
# a squat box with a hazard-striped lid and a "no scuttlers" sticker, a ramp
# up to a one-way flap, a glowing bait light on a stalk, a donut dangling from
# a little crane arm over the door, and a big wind-up key on the side.

import math
import os
import sys

from mathutils import Matrix, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "pest_trap"
L.new_scene()

L.M("bait_glow", "#C8FF4A", 0.3, 0.0, 4.0)
L.M("donut", "#D9A05B", 0.7, 0.0)
L.M("icing", "#F28DB2", 0.5, 0.0)

parts = []
P = parts.append

BX, BY0, BY1 = 0.2, -0.13, 0.19      # box half width, front and back
Z0, Z1 = 0.03, 0.22                  # body bottom and lid underside
LID = 0.035

# ---------------------------------------------------------------- base, body, lid
P(L.box((0.5, 0.58, Z0), (0, -0.02, Z0 / 2), "dark_metal", bevel=0.01, seg=1))
P(L.box((2 * BX, BY1 - BY0, Z1 - Z0), (0, (BY0 + BY1) / 2, (Z0 + Z1) / 2), "teal", bevel=0.025, seg=1))
P(L.box((2 * BX + 0.04, BY1 - BY0 + 0.04, LID), (0, (BY0 + BY1) / 2, Z1 + LID / 2), "hazard_yellow", bevel=0.014,
        seg=1))
# hazard stripes around the lid border, a cream sticker in the middle
fr_lid = L.frame_from((0, (BY0 + BY1) / 2, Z1 + LID + 0.0005), (1, 0, 0), (0, 1, 0))
LW, LD = 2 * BX + 0.04, BY1 - BY0 + 0.04
stripes = []
k = -12
while k < 12:
    xs = k * 0.07
    par = [(xs, -LD / 2), (xs + 0.035, -LD / 2), (xs + 0.035 + LD, LD / 2), (xs + LD, LD / 2)]
    c = L.clip_rect(par, -LW / 2 + 0.015, -LD / 2 + 0.015, LW / 2 - 0.015, LD / 2 - 0.015)
    if len(c) >= 3:
        stripes.append(c)
    k += 1
P(ML.flat(stripes, fr_lid, "rubber"))
fr_st = L.frame_from((0, (BY0 + BY1) / 2, Z1 + LID + 0.001), (1, 0, 0), (0, 1, 0))
P(L.prism([[(-0.13, -0.11), (0.13, -0.11), (0.13, 0.11), (-0.13, 0.11)]], fr_st, 0.002, "cream"))
# a crab silhouette with a red no-entry ring over it
fr_ic = L.frame_from((0, (BY0 + BY1) / 2, Z1 + LID + 0.0035), (1, 0, 0), (0, 1, 0))
crab = [L.circle2d(0, -0.005, 0.045, 12, ry=0.035)]
for s in (-1, 1):
    for i, a in enumerate((-30, 0, 30)):
        r = math.radians(a)
        x0, y0 = s * 0.035, -0.005 + 0.025 * math.sin(r)
        x1, y1 = s * 0.075, -0.005 + 0.045 * math.sin(r) - 0.012
        crab.append([(x0, y0 - 0.006), (x1, y1 - 0.006), (x1, y1 + 0.004), (x0, y0 + 0.006)])
    crab.append([(s * 0.03, 0.02), (s * 0.06, 0.06), (s * 0.045, 0.068), (s * 0.02, 0.03)])
    crab.append(L.circle2d(s * 0.055, 0.07, 0.012, 6))
    crab.append([(s * 0.012, 0.025), (s * 0.018, 0.025), (s * 0.018, 0.055), (s * 0.012, 0.055)])
    crab.append(L.circle2d(s * 0.015, 0.058, 0.008, 6))
P(ML.flat(crab, fr_ic, "dark_metal"))
fr_no = L.frame_from((0, (BY0 + BY1) / 2, Z1 + LID + 0.005), (1, 0, 0), (0, 1, 0))
ring = L.arc_quads(0, 0, 0.098, 0.098, 0.083, 0.083, 0, 360, 20)
ring.append([(-0.065, 0.055), (-0.055, 0.065), (0.065, -0.055), (0.055, -0.065)])
P(ML.flat(ring, fr_no, "neon_red"))
# lid bolts
for sx in (-1, 1):
    for sy in (BY0 - 0.005, BY1 + 0.005):
        P(L.cyl(0.012, 0.01, (sx * (BX + 0.005), sy, Z1 + LID + 0.004), "steel", verts=6, bevel=0.0))

# ---------------------------------------------------------------- the door: dark opening, one-way flap, ramp
DW, DH = 0.18, 0.13
fr_door = L.frame_from((0, BY0 - 0.001, Z0 + 0.012 + DH / 2), (1, 0, 0), (0, 0, 1))
P(L.prism([[(-DW / 2, -DH / 2), (DW / 2, -DH / 2), (DW / 2, DH / 2), (-DW / 2, DH / 2)]], fr_door, 0.004, "rubber"))
# frame around the door
for (sx, sz, w, h) in ((0, DH / 2 + 0.012, DW + 0.05, 0.024), (-(DW / 2 + 0.012), 0, 0.024, DH + 0.02),
                       (DW / 2 + 0.012, 0, 0.024, DH + 0.02)):
    P(L.box((w, 0.02, h), (sx, BY0 - 0.008, Z0 + 0.012 + DH / 2 + sz), "dark_metal", bevel=0.006, seg=1))
# flap hinged at the top of the door, swung in
hinge = Vector((0, BY0 - 0.006, Z0 + 0.012 + DH))
flap = L.box((DW - 0.01, 0.012, DH - 0.01), (0, 0, -(DH - 0.01) / 2), "cream", bevel=0.004, seg=1)
flap.data.transform(Matrix.Translation(hinge) @ Matrix.Rotation(math.radians(-28), 4, "X"))
P(flap)
P(L.cyl(0.01, DW, tuple(hinge), "steel", verts=6, rot=(0, 90, 0), bevel=0.0))
# arrow on the flap pointing in (one way)
fr_fl = L.frame_from(tuple(hinge + Vector((0, -0.007, -0.06))), (1, 0, 0),
                     (0, math.sin(math.radians(28)), math.cos(math.radians(28))))
P(L.prism([[(-0.025, 0.02), (0.025, 0.02), (0.0, -0.025)]], fr_fl, 0.002, "neon_red"))
# ramp up to the door
ramp = [(BY0 - 0.15, Z0), (BY0 - 0.005, Z0 + 0.012), (BY0 - 0.005, Z0)]
fr_r = L.frame_from((-DW / 2, 0, 0), (0, 1, 0), (0, 0, 1))
P(L.prism([ramp], fr_r, DW, "dark_metal"))
for i in range(3):
    y = BY0 - 0.13 + i * 0.045
    z = Z0 + 0.012 * (y - (BY0 - 0.15)) / 0.145
    P(L.box((DW - 0.02, 0.012, 0.008), (0, y, z + 0.004), "hazard_yellow", bevel=0.0))

# ---------------------------------------------------------------- bait light on a stalk
LX, LY = -0.12, 0.1
LZ = Z1 + LID
P(L.cyl(0.03, 0.02, (LX, LY, LZ + 0.01), "dark_metal", verts=10, bevel=0.0))
P(L.cyl(0.008, 0.07, (LX, LY, LZ + 0.055), "steel", verts=6, bevel=0.0))
P(L.cyl(0.032, 0.015, (LX, LY, LZ + 0.095), "dark_metal", verts=10, bevel=0.0))
P(L.sphere(0.032, (LX, LY, LZ + 0.105), "bait_glow", seg=10, rings=6, scale=(1, 1, 1.15)))
P(L.torus(0.034, 0.005, (LX, LY, LZ + 0.11), (90, 0, 0), "dark_metal", seg=10, sides=4, arc=180))
P(L.torus(0.034, 0.005, (LX, LY, LZ + 0.11), (90, 0, 90), "dark_metal", seg=10, sides=4, arc=180))

# ---------------------------------------------------------------- crane arm with a dangling donut
AX = 0.11
base = Vector((AX, 0.12, LZ))
elbow = Vector((AX, 0.0, LZ + 0.14))
tip = Vector((AX - 0.08, BY0 - 0.08, LZ + 0.12))
P(L.box((0.06, 0.06, 0.025), tuple(base + Vector((0, 0, 0.0125))), "dark_metal", bevel=0.008, seg=1))
P(L.tube([base + Vector((0, 0, 0.02)), elbow, tip], 0.011, "dark_metal", sides=6))
P(L.sphere(0.018, tuple(elbow), "neon_red", seg=8, rings=5))
# spring coil at the base of the arm
coil = [(AX + 0.02 * math.cos(t * 0.9), 0.1 + 0.02 * math.sin(t * 0.9), LZ + 0.03 + t * 0.005) for t in range(18)]
P(L.tube(coil, 0.004, "steel", sides=4))
# string and donut
dn = Vector((tip.x, tip.y, Z0 + 0.1))
P(L.tube([tip, dn + Vector((0, 0, 0.035))], 0.002, "cream", sides=3))
P(L.torus(0.03, 0.016, tuple(dn), (90, 0, 15), "donut", seg=12, sides=6))
P(L.torus(0.03, 0.017, tuple(dn + Vector((0.0, -0.003, 0.0))), (90, 0, 15), "icing", seg=12, sides=6, arc=200))

# ---------------------------------------------------------------- wind-up key on the right side
KX = BX + 0.002
P(L.cyl(0.02, 0.05, (KX + 0.025, 0.03, 0.13), "steel", verts=8, rot=(0, 90, 0), bevel=0.0))
for s in (-1, 1):
    P(L.torus(0.035, 0.009, (KX + 0.055, 0.03 + s * 0.04, 0.13), (90, 0, 90), "hazard_yellow", seg=12, sides=5))
P(L.box((0.012, 0.03, 0.03), (KX + 0.055, 0.03, 0.13), "hazard_yellow", bevel=0.0))

# ---------------------------------------------------------------- wear
fr_side = L.frame_from((-BX - 0.0005, 0, 0), (0, -1, 0), (0, 0, 1))
P(L.prism([[(-0.1, 0.05), (0.02, 0.05), (-0.02, 0.12), (-0.08, 0.1)]], fr_side, 0.002, "rust_stain"))
fr_fr = L.frame_from((0, BY0 - 0.0005, 0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(0.13, 0.04), (0.19, 0.04), (0.19, 0.12), (0.16, 0.08)]], fr_fr, 0.002, "rust_stain"))
P(L.prism([[(-0.19, 0.16), (-0.13, 0.16), (-0.16, 0.2)]], fr_fr, 0.002, "hazard_yellow"))

body = L.join(parts, ID)
print("TRIS", L.tri_count())
L.setup_preview(figure=(-0.9, 1.3, 0), az=35, el=34)
L.render_preview(ID)
ML.tile_grid()
ML.game_view(ID, target=(0, 0, 0.2))
ML.aim_camera((0, -0.05, 0.15), 0, 12, 2.6)
ML.render_to(os.path.join(ML.TMP, "pest_trap_front.png"))
ML.aim_camera((0, 0, 0.1), 0, 89, 2.6)
ML.render_to(os.path.join(ML.TMP, "pest_trap_top.png"))
ML.remove_refs()
L.save("props", ID)
