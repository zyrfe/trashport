# Bootstrap generator for assets/blend/props/deep_fryer.blend.
# WARNING: re-running this script OVERWRITES deep_fryer.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_deep_fryer.py
#
# 1 x 1 tile (x, y = -0.5..0.5), about 1.45 m tall. A back-kitchen twin-vat
# deep fryer: two vats of glowing oil, one basket down with a battered
# moonfish, one basket hooked up dripping with orbit rings, a drip tray across
# the front, a big temperature dial pinned in the red on the flue, grease runs
# down a dented steel cabinet. The cook stands in front (-Y) facing it.

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import props_lib as L  # noqa: E402

ID = "deep_fryer"
parts = B.start()
B.materials()
P = parts.append
L.M("oil_glow", "#F08A24", 0.15, 0.0, emit=1.1)
L.M("oil_bubble", "#FFD27A", 0.2, 0.0, emit=1.6)
L.M("batter", "#D99A3A", 0.7, 0.0)
L.M("batter_dark", "#A8642A", 0.75, 0.0)

TOP = 0.9
X0, X1 = -0.42, 0.42
YF, YB = -0.36, 0.4

# ---------------------------------------------------------------- cabinet
P(L.box((X1 - X0 - 0.05, YB - YF - 0.05, 0.1), (0, (YF + YB) / 2 + 0.02, 0.05), "rubber", bevel=0.012, seg=1))
P(L.box((X1 - X0, YB - YF, TOP - 0.15), (0, (YF + YB) / 2, 0.1 + (TOP - 0.15) / 2), "dark_metal", bevel=0.025, seg=2))
# a steel door, slightly sprung, with a dent patch and a vent grille
P(L.box((X1 - X0 - 0.08, 0.03, 0.5), (0, YF - 0.006, 0.42), "steel", bevel=0.015, seg=1, rot=(0, 0, 1.5)))
P(L.box((0.24, 0.03, 0.03), (0, YF - 0.03, 0.63), "dark_metal", bevel=0.01, seg=1))
front = L.frame_from((0, YF - 0.022, 0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(-0.26 + i * 0.065, 0.24), (-0.23 + i * 0.065, 0.24), (-0.23 + i * 0.065, 0.36), (-0.26 + i * 0.065, 0.36)]
           for i in range(4)], front, 0.004, "rubber"))
P(L.box((0.13, 0.012, 0.11), (0.22, YF - 0.025, 0.32), "rust", bevel=0.004, seg=1, rot=(0, 8, 0)))
P(B.bolts(L.frame_from((0, YF - 0.031, 0), (1, 0, 0), (0, 0, 1)), [(0.17, 0.28), (0.27, 0.28), (0.17, 0.36), (0.27, 0.36)],
          r=0.008, depth=0.005))
# kick stripe and grease running down from the vats
P(L.box((X1 - X0 - 0.08, 0.012, 0.04), (0, YF + 0.02, 0.12), "hazard_yellow", bevel=0.0))
P(L.prism([[(-0.3, 0.74), (-0.28, 0.74), (-0.28, 0.5), (-0.29, 0.46), (-0.3, 0.5)],
           [(0.06, 0.68), (0.075, 0.68), (0.075, 0.56), (0.067, 0.53), (0.06, 0.56)],
           [(0.3, 0.74), (0.32, 0.74), (0.32, 0.4), (0.31, 0.36), (0.3, 0.4)]],
          L.frame_from((0, YF - 0.0205, 0), (1, 0, 0), (0, 0, 1)), 0.003, "grease"))
# control strip: two knobs and a pilot light
P(L.box((X1 - X0 + 0.01, 0.1, 0.1), (0, YF + 0.03, TOP - 0.12), "steel", bevel=0.02, seg=1, rot=(-12, 0, 0)))
for k, x in enumerate((-0.24, 0.24)):
    P(L.cyl(0.035, 0.04, (x, YF - 0.03, TOP - 0.12), "neon_red", verts=8, rot=(78, 0, 0), bevel=0.0))
    P(L.box((0.008, 0.012, 0.034), (x, YF - 0.053, TOP - 0.115), "cream", bevel=0.0, rot=(78, 0, 30 + k * 70)))
P(L.cyl(0.018, 0.02, (0.0, YF - 0.025, TOP - 0.12), "green_glow", verts=8, rot=(78, 0, 0), bevel=0.0))

# ---------------------------------------------------------------- top and the two vats
P(L.box((X1 - X0 + 0.02, YB - YF + 0.02, 0.05), (0, (YF + YB) / 2, TOP - 0.025), "steel", bevel=0.012, seg=1))
VY0, VY1 = YF + 0.1, YB - 0.12
VYC = (VY0 + VY1) / 2
for xc in (-0.2, 0.2):
    # raised vat rim and the glowing oil, a darker skin of old oil at the edge
    P(L.box((0.36, VY1 - VY0 + 0.04, 0.05), (xc, VYC, TOP + 0.02), "steel", bevel=0.01, seg=1))
    P(L.box((0.3, VY1 - VY0 - 0.02, 0.01), (xc, VYC, TOP + 0.042), "oil_glow", bevel=0.0))
# bubbles rolling in the oil
for i, (x, y) in enumerate(((-0.3, -0.13), (-0.1, 0.1), (0.08, -0.15), (0.3, -0.02), (0.16, 0.0), (0.24, 0.13),
                            (0.1, 0.12), (0.3, -0.16), (-0.31, 0.13))):
    P(L.sphere(0.014 + 0.006 * (i % 2), (x, y, TOP + 0.047), "oil_bubble", seg=6, rings=4, scale=(1, 1, 0.5)))

# left basket: down in the oil, a battered moonfish poking out
BX = -0.2
P(L.box((0.26, 0.3, 0.05), (BX, VYC + 0.01, TOP + 0.065), "dark_metal", bevel=0.006, seg=1))
grid_f = L.frame_from((0, 0, TOP + 0.0905), (1, 0, 0), (0, 1, 0))
P(L.prism([[(BX - 0.125 + i * 0.05, VYC - 0.14), (BX - 0.117 + i * 0.05, VYC - 0.14), (BX - 0.117 + i * 0.05, VYC + 0.16),
            (BX - 0.125 + i * 0.05, VYC + 0.16)] for i in range(6)], grid_f, 0.004, "steel"))
fish = L.sphere(0.1, (BX, VYC + 0.03, TOP + 0.11), "batter", seg=10, rings=6, scale=(0.55, 1.2, 0.35), rot=(0, 0, 10))
P(fish)
P(L.prism([[(BX - 0.02, VYC + 0.14), (BX + 0.06, VYC + 0.24), (BX - 0.08, VYC + 0.23)]],
          L.frame_from((0, 0, TOP + 0.1), (1, 0, 0), (0, 1, 0)), 0.02, "batter_dark"))       # tail
P(L.sphere(0.014, (BX + 0.03, VYC - 0.07, TOP + 0.14), "egg_white", seg=6, rings=4))          # an eye, still looking
P(L.sphere(0.007, (BX + 0.035, VYC - 0.078, TOP + 0.148), "board_dark", seg=5, rings=3))
P(L.tube([(BX, VYC - 0.14, TOP + 0.08), (BX, VYC - 0.3, TOP + 0.12), (BX, YF - 0.06, TOP + 0.13)], 0.011, "steel", sides=5))
P(L.cyl(0.02, 0.11, (BX, YF - 0.08, TOP + 0.13), "rubber", verts=8, rot=(90, 0, 0), bevel=0.005, seg=1))

# right basket: hooked up on the back rail to drain, full of orbit rings, dripping
RX = 0.2
RZ = TOP + 0.24
P(L.box((0.26, 0.24, 0.12), (RX, YB - 0.2, RZ), "dark_metal", bevel=0.008, seg=1, rot=(-18, 0, 0)))
for k, (x, y) in enumerate(((-0.06, -0.04), (0.05, -0.05), (0.0, 0.04), (-0.07, 0.05), (0.07, 0.04))):
    P(L.torus(0.042, 0.016, (RX + x, YB - 0.2 + y, RZ + 0.07 + 0.012 * (k % 2)), (14 * (k % 3) - 14, 10 * (k % 2), 0),
              "batter" if k % 2 else "batter_dark", seg=10, sides=5))
for x in (-0.07, 0.02, 0.09):
    P(L.cyl(0.006, 0.07, (RX + x, YB - 0.2, RZ - 0.11), "fry_oil", verts=5, r2=0.002, bevel=0.0))
P(L.tube([(RX, YB - 0.33, RZ + 0.02), (RX, YF - 0.0, RZ + 0.05)], 0.011, "steel", sides=5))
P(L.cyl(0.02, 0.11, (RX, YF - 0.05, RZ + 0.055), "rubber", verts=8, rot=(90, 0, 0), bevel=0.005, seg=1))

# drip tray across the front edge, sticky and overflowing
P(L.box((X1 - X0 - 0.04, 0.07, 0.025), (0, YF + 0.0, TOP + 0.012), "steel", bevel=0.006, seg=1))
P(L.box((X1 - X0 - 0.08, 0.05, 0.004), (0, YF + 0.0, TOP + 0.026), "grease", bevel=0.0))
for k in range(5):
    P(L.box((0.006, 0.06, 0.006), (-0.3 + k * 0.15, YF, TOP + 0.03), "dark_metal", bevel=0.0))

# ---------------------------------------------------------------- flue panel with the temperature dial
FZ0, FZ1 = TOP, 1.42
P(L.box((X1 - X0, 0.08, FZ1 - FZ0), (0, YB - 0.04, (FZ0 + FZ1) / 2), "steel", bevel=0.02, seg=1))
P(L.box((X1 - X0 + 0.02, 0.1, 0.05), (0, YB - 0.04, FZ1), "rust", bevel=0.015, seg=1))
# the hooking rail the baskets hang from
P(L.tube([(X0 + 0.03, YB - 0.1, TOP + 0.33), (X1 - 0.03, YB - 0.1, TOP + 0.33)], 0.012, "dark_metal", sides=6))
for x in (X0 + 0.03, X1 - 0.03):
    P(L.box((0.03, 0.06, 0.03), (x, YB - 0.08, TOP + 0.33), "dark_metal", bevel=0.005, seg=1))
# dial
DZ = 1.25
P(L.cyl(0.11, 0.03, (-0.1, YB - 0.095, DZ), "dark_metal", verts=16, rot=(90, 0, 0), bevel=0.008, seg=1))
P(L.cyl(0.09, 0.006, (-0.1, YB - 0.112, DZ), "cream", verts=16, rot=(90, 0, 0), bevel=0.0))
dial = L.frame_from((-0.1, YB - 0.115, DZ), (1, 0, 0), (0, 0, 1))
P(L.prism(L.arc_quads(0, 0, 0.08, 0.08, 0.065, 0.065, -40, 30, 4), dial, 0.002, "green_glow"))
P(L.prism(L.arc_quads(0, 0, 0.08, 0.08, 0.065, 0.065, 30, 140, 5), dial, 0.002, "hazard_yellow"))
P(L.prism(L.arc_quads(0, 0, 0.08, 0.08, 0.065, 0.065, 140, 220, 4), dial, 0.002, "neon_red"))
a = math.radians(205)       # needle pinned past the red
P(L.prism([[(0.012 * math.sin(a), -0.012 * math.cos(a)), (0.075 * math.cos(a), 0.075 * math.sin(a)),
            (-0.012 * math.sin(a), 0.012 * math.cos(a))]], L.frame_from((-0.1, YB - 0.118, DZ), (1, 0, 0), (0, 0, 1)),
          0.003, "board_dark"))
P(L.cyl(0.012, 0.01, (-0.1, YB - 0.12, DZ), "neon_red", verts=8, rot=(90, 0, 0), bevel=0.0))
# a red warning lamp and a timer box beside the dial
P(L.box((0.13, 0.05, 0.1), (0.2, YB - 0.1, DZ + 0.01), "cream", bevel=0.012, seg=1))
P(L.box((0.09, 0.006, 0.04), (0.2, YB - 0.127, DZ + 0.025), "screen_green", bevel=0.0))
P(L.sphere(0.026, (0.2, YB - 0.125, DZ - 0.03), "neon_red_glow", seg=8, rings=5))
# grease splats on the flue
P(L.prism([B.blob(0.18, 1.06, 0.06, seed=41, wob=0.35), B.blob(-0.28, 1.0, 0.05, seed=42, wob=0.35)],
          L.frame_from((0, YB - 0.081, 0), (1, 0, 0), (0, 0, 1)), 0.001, "grease_stain"))
# exhaust stub
P(L.cyl(0.06, 0.1, (0.24, YB - 0.05, FZ1 + 0.07), "dark_metal", verts=10, bevel=0.006, seg=1))

# ---------------------------------------------------------------- smoke and a grease puddle
parts += B.cloud((-0.18, -0.04, TOP + 0.3), 0.07)
parts += B.cloud((0.2, -0.08, TOP + 0.48), 0.06, seed=1)
P(L.prism([B.blob(0.16, -0.41, 0.065, seed=51, wob=0.25)], L.frame_from((0, 0, 0.001), (1, 0, 0), (0, 1, 0)), 0.002,
          "grease_stain"))

B.finish(ID, parts,
         sockets=[("staff", (0, -0.75, 0), (0, 1))],   # the cook faces the fryer (+Y)
         figure=(-0.9, 0.2, 0), az=30, el=30,
         views=[("front", (0, 0, 0.9), 0, 12, 4.0), ("side", (0, 0, 0.9), 70, 25, 4.0)],
         game_target=(0, 0, 0.7))
