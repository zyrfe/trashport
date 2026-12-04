# Bootstrap generator for assets/blend/props/dishwasher.blend.
# WARNING: re-running this script OVERWRITES dishwasher.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_dishwasher.py
#
# 1 x 1 tile (x, y = -0.5..0.5), about 1.85 m tall. A commercial hood-type
# dishwasher: a steel base tank, the hood lifted part way on its handle so a
# rack of plates shows underneath and steam billows out of the gap, a control
# box with a green light on top, a dented wash-arm chamber, a pink detergent
# jug plumbed in at the side, a pile of dirty plates waiting on the hood and a
# soapy puddle at the foot.

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "dishwasher"
parts = B.start()
B.materials()
P = parts.append
L.M("suds", "#F7F4FF", 0.6, 0.0)
L.M("steel_dent", "#8E949C", 0.4, 0.8)

X0, X1 = -0.36, 0.36
YF, YB = -0.36, 0.38
YC = (YF + YB) / 2
BZ = 0.82                  # top of the base tank (rack level)
HZ0 = 1.16                 # hood bottom edge, lifted
HZ1 = 1.62                 # hood top

# ---------------------------------------------------------------- base tank
for x in (X0 + 0.05, X1 - 0.05):
    for y in (YF + 0.05, YB - 0.05):
        P(L.cyl(0.025, 0.1, (x, y, 0.05), "steel", verts=8, bevel=0.0))
        P(L.cyl(0.035, 0.015, (x, y, 0.0075), "rubber", verts=8, bevel=0.0))
P(L.box((X1 - X0, YB - YF, BZ - 0.1), (0, YC, 0.1 + (BZ - 0.1) / 2), "steel", bevel=0.02, seg=2))
# front panel, louvres, a kick dent, the brand plate
P(L.box((X1 - X0 - 0.06, 0.02, 0.5), (0, YF - 0.005, 0.42), "steel", bevel=0.01, seg=1))
lf = L.frame_from((0, YF - 0.016, 0), (1, 0, 0), (0, 0, 1))
P(ML.flat([[(-0.22, 0.2 + i * 0.04), (0.22, 0.2 + i * 0.04), (0.22, 0.215 + i * 0.04), (-0.22, 0.215 + i * 0.04)]
           for i in range(4)], lf, "dark_metal", name="louvres"))
P(ML.flat([B.blob(0.15, 0.55, 0.07, seed=3, wob=0.3)], L.frame_from((0, YF - 0.0165, 0), (1, 0, 0), (0, 0, 1)), "steel_dent",
          name="dent"))
P(L.box((0.26, 0.012, 0.06), (0, YF - 0.02, 0.7), "sign_blue", bevel=0.004, seg=1))
P(B.text("SCALDO 3000", 0.03, L.frame_from((0, YF - 0.027, 0.7), (1, 0, 0), (0, 0, 1)), 0.002, "cream", name="brand"))
P(L.box((X1 - X0 - 0.06, 0.012, 0.035), (0, YF + 0.0, 0.14), "hazard_yellow", bevel=0.0))
# tank rim round the rack
P(L.box((X1 - X0 + 0.02, YB - YF + 0.02, 0.04), (0, YC, BZ - 0.02), "steel", bevel=0.01, seg=1))
P(L.box((X1 - X0 - 0.06, YB - YF - 0.06, 0.01), (0, YC, BZ + 0.003), "water", bevel=0.0))

# ---------------------------------------------------------------- the rack of plates
RZ = BZ + 0.03
P(L.box((0.6, 0.6, 0.02), (0, YC, RZ), "rubber", bevel=0.004, seg=1))
for i in range(5):
    P(L.box((0.6, 0.012, 0.06), (0, YC - 0.26 + i * 0.13, RZ + 0.03), "rubber", bevel=0.0))
for i in range(8):
    y = YC - 0.24 + i * 0.065
    m = "porcelain" if i not in (2, 6) else "teal"
    P(L.cyl(0.115, 0.014, (-0.08 + (0.01 if i % 2 else 0), y, RZ + 0.125), m, verts=14, rot=(90, 0, 0), bevel=0.0))
for i in range(4):
    P(L.lathe([(0.0, 0.0), (0.035, 0.0), (0.045, 0.08), (0.04, 0.08), (0.0, 0.01)], (0.21, YC - 0.18 + i * 0.12, RZ + 0.01),
              "glass", verts=8, rot=(180, 0, 0)))
P(L.cyl(0.01, 0.12, (0.21, YC + 0.27, RZ + 0.07), "steel", verts=6, bevel=0.0))

# ---------------------------------------------------------------- hood, lifted, on two guide columns
for x in (X0 + 0.015, X1 - 0.015):
    P(L.box((0.03, 0.04, HZ1 - BZ), (x, YB - 0.04, (BZ + HZ1) / 2), "dark_metal", bevel=0.006, seg=1))
P(L.box((X1 - X0 + 0.02, YB - YF + 0.02, HZ1 - HZ0), (0, YC, (HZ0 + HZ1) / 2), "steel", bevel=0.025, seg=2))
P(L.box((X1 - X0 + 0.03, YB - YF + 0.03, 0.03), (0, YC, HZ0 + 0.015), "dark_metal", bevel=0.008, seg=1))
# the lifting handle: a big loop across the front
P(L.tube([(X0 + 0.02, YF - 0.01, HZ0 + 0.12), (X0 + 0.02, YF - 0.1, HZ0 + 0.1), (X1 - 0.02, YF - 0.1, HZ0 + 0.1),
          (X1 - 0.02, YF - 0.01, HZ0 + 0.12)], 0.016, "dark_metal", sides=6))
P(L.cyl(0.024, 0.4, (0, YF - 0.1, HZ0 + 0.1), "neon_red", verts=8, rot=(0, 90, 0), bevel=0.008, seg=1))
# a window, fogged, and a dent
P(L.box((0.4, 0.012, 0.2), (0, YF - 0.006, HZ0 + 0.29), "dark_metal", bevel=0.006, seg=1))
P(L.box((0.36, 0.012, 0.16), (0, YF - 0.011, HZ0 + 0.29), "glass_dark", bevel=0.0))
P(ML.flat([B.blob(-0.1, 0.03, 0.06, seed=9, wob=0.35), B.blob(0.08, -0.03, 0.05, seed=10, wob=0.35),
           B.blob(0.13, 0.05, 0.03, seed=11, wob=0.35)], L.frame_from((0, YF - 0.0175, HZ0 + 0.29), (1, 0, 0), (0, 0, 1)),
          "steam", name="fog"))
P(ML.flat([B.blob(-0.24, HZ0 + 0.41, 0.06, seed=7, wob=0.3)], L.frame_from((0, YF - 0.0105, 0), (1, 0, 0), (0, 0, 1)),
          "steel_dent", name="hood_dent"))
# a WAIT FOR STEAM sticker on the hood side
P(L.box((0.012, 0.22, 0.08), (X1 + 0.012, YC, HZ0 + 0.3), "hazard_yellow", bevel=0.003, seg=1))
P(B.text("HOT!", 0.06, L.frame_from((X1 + 0.019, YC, HZ0 + 0.3), (0, 1, 0), (0, 0, 1)), 0.002, "rubber", name="hot_txt"))

# ---------------------------------------------------------------- control box and plumbing on top
P(L.box((0.4, 0.2, 0.14), (0.0, YB - 0.12, HZ1 + 0.07), "cream", bevel=0.015, seg=1))
P(L.box((0.12, 0.006, 0.05), (-0.09, YB - 0.223, HZ1 + 0.08), "screen_green", bevel=0.0))
P(L.sphere(0.02, (0.06, YB - 0.22, HZ1 + 0.08), "green_glow", seg=6, rings=4))
P(L.cyl(0.025, 0.03, (0.13, YB - 0.225, HZ1 + 0.08), "neon_red", verts=8, rot=(90, 0, 0), bevel=0.0))
P(L.cyl(0.04, 0.12, (-0.22, YB - 0.06, HZ1 + 0.06), "dark_metal", verts=10, bevel=0.0))         # vent stack
P(L.cyl(0.05, 0.02, (-0.22, YB - 0.06, HZ1 + 0.13), "rust", verts=10, bevel=0.0))
# water feed down the back corner
P(L.tube([(0.24, YB - 0.04, HZ1 + 0.05), (0.32, YB + 0.0, HZ1 + 0.02), (0.32, YB + 0.0, 0.2)], 0.014, "rust", sides=6))
# a pile of dirty plates dumped on the hood, a fork sticking out
for i in range(4):
    P(L.cyl(0.11, 0.018, (-0.1 + 0.012 * i, -0.12 + 0.008 * i, HZ1 + 0.01 + i * 0.02), "porcelain", verts=12, r2=0.12,
            bevel=0.0, rot=(3 * (i % 2), 4 * i - 6, 0)))
P(ML.flat([B.blob(-0.07, -0.1, 0.05, seed=21, wob=0.4)], L.frame_from((0, 0, HZ1 + 0.091), (1, 0, 0), (0, 1, 0)), "grease_stain",
          name="leftovers"))
P(L.sphere(0.03, (-0.06, -0.12, HZ1 + 0.1), "patty", seg=6, rings=4, scale=(1.2, 1, 0.5)))
P(L.tube([(-0.12, -0.12, HZ1 + 0.1), (-0.04, -0.2, HZ1 + 0.2)], 0.006, "steel", sides=4))

# ---------------------------------------------------------------- detergent jug on the floor beside it, plumbed in
P(L.box((0.12, 0.12, 0.2), (X1 + 0.06, YF + 0.08, 0.1), "soap_pink", bevel=0.02, seg=1))
P(L.cyl(0.025, 0.03, (X1 + 0.06, YF + 0.08, 0.215), "cream", verts=8, bevel=0.0))
P(L.tube([(X1 + 0.06, YF + 0.08, 0.23), (X1 + 0.07, YF + 0.12, 0.34), (X1 + 0.005, YF + 0.2, 0.4)], 0.008, "glass_dark",
         sides=4))

# ---------------------------------------------------------------- steam pouring out of the gap, a soapy puddle
parts += B.cloud((X0 - 0.03, -0.05, HZ0 - 0.02), 0.075, seed=2)
parts += B.cloud((0.25, YF - 0.03, HZ0 - 0.0), 0.06, seed=1)
parts += B.cloud((0.2, YF - 0.06, HZ0 + 0.06), 0.045, seed=4)
parts += B.cloud((0.05, YF - 0.0, HZ1 + 0.3), 0.07, seed=3)
P(L.prism([B.blob(-0.1, -0.41, 0.065, seed=31, wob=0.3)], L.frame_from((0, 0, 0.001), (1, 0, 0), (0, 1, 0)), 0.002, "water"))
for (x, y, r) in ((-0.15, -0.42, 0.025), (-0.05, -0.43, 0.02), (-0.1, -0.39, 0.018)):
    P(L.sphere(r, (x, y, r * 0.6 + 0.001), "suds", seg=6, rings=4, scale=(1, 1, 0.6)))

B.finish(ID, parts,
         sockets=[],
         figure=(-0.9, 0.2, 0), az=30, el=28,
         views=[("front", (0, 0, 0.9), 0, 10, 4.2)],
         game_target=(0, 0, 0.8))
