# Bootstrap generator for assets/blend/props/mop_bucket.blend.
# WARNING: re-running this script OVERWRITES mop_bucket.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/mess_mop_bucket.py
#
# A janitor's wheeled mop bucket, small within its 1 x 1 tile, about 1 m tall
# with the mop: a yellow tub of murky water on a caster frame, a grey wringer
# press with its lever on one end, and a mop standing in the water.

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "mop_bucket"
L.new_scene()

L.M("murk", "#6F7A4E", 0.1, 0.0)
L.M("suds", "#E9EEDC", 0.6, 0.0)

parts = []
P = parts.append

BW, BD = 0.5, 0.36
Z0, Z1 = 0.1, 0.44

# ---------------------------------------------------------------- caster frame
P(L.box((BW + 0.06, BD + 0.02, 0.03), (0, 0, Z0 - 0.005), "dark_metal", bevel=0.01, seg=1))
for sx in (-1, 1):
    for sy in (-1, 1):
        x, y = sx * (BW / 2 - 0.02), sy * (BD / 2 - 0.04)
        P(L.box((0.04, 0.012, 0.05), (x, y + 0.02, 0.06), "dark_metal", bevel=0.0))
        P(L.box((0.04, 0.012, 0.05), (x, y - 0.02, 0.06), "dark_metal", bevel=0.0))
        P(L.cyl(0.035, 0.026, (x, y, 0.035), "rubber", verts=10, rot=(90, 0, 0), bevel=0.005))

# ---------------------------------------------------------------- tub
WL = Z1 - 0.04                       # water level
TW, TD = BW * 1.08 / 2, BD * 1.1 / 2  # half size at the top
P(L.box((BW, BD, WL - Z0), (0, 0, (Z0 + WL) / 2), "hazard_yellow", bevel=0.06, seg=3,
        taper=(1 + 0.08 * (WL - Z0) / (Z1 - Z0), 1 + 0.1 * (WL - Z0) / (Z1 - Z0))))
# walls above the water line and a rolled rim
for s_ in (-1, 1):
    P(L.box((0.02, 2 * TD, Z1 - WL + 0.02), (s_ * (TW - 0.01), 0, (WL + Z1) / 2 - 0.01), "hazard_yellow", bevel=0.0))
    P(L.box((2 * TW, 0.02, Z1 - WL + 0.02), (0, s_ * (TD - 0.01), (WL + Z1) / 2 - 0.01), "hazard_yellow", bevel=0.0))
rim = []
for (cx, cy, a0) in ((TW - 0.04, TD - 0.04, 0), (-(TW - 0.04), TD - 0.04, 90), (-(TW - 0.04), -(TD - 0.04), 180),
                     (TW - 0.04, -(TD - 0.04), 270)):
    for k in range(4):
        a = math.radians(a0 + 30 * k)
        rim.append((cx + 0.04 * math.cos(a), cy + 0.04 * math.sin(a), Z1))
P(L.tube(rim, 0.02, "hazard_yellow", sides=6, closed=True))
# murky water and suds
P(L.box((2 * TW - 0.03, 2 * TD - 0.03, 0.01), (0, 0, WL), "murk", bevel=0.0))
for (x, y, r) in ((-0.17, 0.08, 0.03), (-0.2, -0.07, 0.024), (0.02, -0.1, 0.02), (0.05, 0.11, 0.018)):
    P(L.sphere(r, (x, y, WL + 0.006), "suds", seg=8, rings=4, scale=(1, 1, 0.5)))
# moulded ribs and a cream label with a slipping-figure icon
for zz in (Z0 + 0.08, Z0 + 0.2):
    s = 1.0 + 0.08 * (zz - Z0) / (Z1 - Z0)
    P(L.box((BW * s + 0.012, BD * s + 0.012, 0.02), (0, 0, zz), "hazard_yellow_worn", bevel=0.008, seg=1))
yf = -(BD / 2) * (1 + 0.1 * 0.6) - 0.004
fr = L.frame_from((0.0, yf, Z0 + 0.14), (1, 0, 0), (0, -0.05, 1))
P(L.prism([[(-0.07, -0.045), (0.07, -0.045), (0.07, 0.045), (-0.07, 0.045)]], fr, 0.004, "cream"))
fr2 = L.frame_from((0.0, yf - 0.004, Z0 + 0.14), (1, 0, 0), (0, -0.05, 1))
P(L.prism([L.circle2d(0.012, 0.022, 0.011, 6),
           [(-0.004, 0.008), (0.012, 0.008), (0.03, -0.02), (0.02, -0.024), (0.006, -0.004), (-0.008, -0.02),
            (-0.02, -0.014)],
           [(-0.05, -0.034), (0.05, -0.034), (0.05, -0.028), (-0.05, -0.028)]], fr2, 0.002, "dark_metal"))
# grime and a drip
fr_s = L.frame_from((BW / 2 * 1.04 + 0.003, 0, 0), (0, 1, 0), (0, 0, 1))
P(L.prism([[(-0.12, Z0 + 0.02), (0.1, Z0 + 0.02), (0.08, Z0 + 0.06), (-0.05, Z0 + 0.045)]], fr_s, 0.002, "grime"))

# ---------------------------------------------------------------- wringer press on the +X end
WX = TW - 0.09
P(L.box((0.15, 2 * TD + 0.04, 0.03), (WX, 0, Z1 + 0.015), "dark_metal", bevel=0.008, seg=1))
for s_ in (-1, 1):
    P(L.box((0.13, 0.025, 0.16), (WX, s_ * 0.11, Z1 + 0.1), "concrete_light", bevel=0.012, seg=1))
P(L.box((0.13, 0.245, 0.04), (WX, 0, Z1 + 0.16), "concrete_light", bevel=0.012, seg=1))
# the two press plates with a dark slot between
P(L.box((0.022, 0.2, 0.11), (WX - 0.035, 0, Z1 + 0.085), "dark_metal", bevel=0.006, seg=1))
P(L.box((0.022, 0.2, 0.11), (WX + 0.035, 0, Z1 + 0.085), "dark_metal", bevel=0.006, seg=1))
# lever: pivots at the top of the press, rises up and back over the +X end
piv = (WX + 0.05, 0.0, Z1 + 0.18)
P(L.cyl(0.018, 0.27, piv, "steel", verts=8, rot=(90, 0, 0), bevel=0.0))
lever = [(WX + 0.05, 0.13, Z1 + 0.18), (WX + 0.09, 0.13, Z1 + 0.34), (WX + 0.1, 0.11, Z1 + 0.5)]
P(L.tube(lever, 0.012, "steel", sides=6))
P(L.tube([lever[-1], (WX + 0.1, 0.07, Z1 + 0.54), (WX + 0.1, -0.03, Z1 + 0.54)], 0.014, "steel", sides=6))
P(L.tube([(WX + 0.1, 0.05, Z1 + 0.54), (WX + 0.1, -0.03, Z1 + 0.54)], 0.02, "rubber", sides=6))

# ---------------------------------------------------------------- mop standing in the water
parts += ML.mop((-0.09, 0.0, WL + 0.05), (-0.14, 0.07, 1.06), flop=True, n=12, spread=0.13, r=0.022,
                grip="neon_red", floor_z=WL, bounds=(-TW + 0.03, TW - 0.03, -TD + 0.03, TD - 0.03))

body = L.join(parts, ID)
print("TRIS", L.tri_count())
L.setup_preview(figure=(-0.9, 0.8, 0), az=35, el=32)
L.render_preview(ID)
ML.tile_grid()
ML.aim_camera((0, 0, 0.4), 40, 40, 14, res=(720, 480))
ML.render_to(os.path.join(ML.TMP, "mop_bucket_game.png"))
ML.remove_refs()
L.save("props", ID)
