# Bootstrap generator for assets/blend/props/prep_counter.blend.
# WARNING: re-running this script OVERWRITES prep_counter.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_prep_counter.py
#
# 2 x 1 tiles (x = -1..1, y = -0.5..0.5), 0.9 m worktop. A steel prep table on
# four legs: a big stained chopping board with a cleaver stuck in it and a
# pink tentacle half chopped into rounds, the rest of it flopping over the
# front edge, a bowl of the chopped bits, a tray of eyeball veg, a squeeze
# bottle and a ticket spike, a tea towel over the front rail, and a shelf
# underneath with a crate of purple space veg, a sack and a stack of pans.

import math
import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "prep_counter"
parts = B.start()
B.materials()
P = parts.append
L.M("blood_veg", "#8A2F5A", 0.6, 0.0)
L.M("sack", "#B8A27A", 0.95, 0.0)

TOP = 0.9
X0, X1 = -0.96, 0.96
YF, YB = -0.4, 0.44
YC = (YF + YB) / 2

# ---------------------------------------------------------------- frame, worktop and shelf
for x in (X0 + 0.04, X1 - 0.04):
    for y in (YF + 0.04, YB - 0.04):
        P(L.box((0.045, 0.045, TOP - 0.05), (x, y, (TOP - 0.05) / 2), "steel", bevel=0.008, seg=1))
        P(L.cyl(0.032, 0.025, (x, y, 0.0125), "rubber", verts=8, bevel=0.0))
P(L.box((X1 - X0 + 0.02, YB - YF + 0.02, 0.04), (0, YC, TOP - 0.02), "steel", bevel=0.012, seg=1))
P(L.box((X1 - X0 + 0.02, 0.04, 0.1), (0, YB - 0.0, TOP + 0.05), "steel", bevel=0.01, seg=1))        # back upstand
# apron under the top with two drawers, one hanging open a crack
P(L.box((X1 - X0 - 0.04, YB - YF - 0.04, 0.12), (0, YC, TOP - 0.1), "steel", bevel=0.01, seg=1))
for k, x in enumerate((-0.45, 0.45)):
    dy = -0.04 if k == 1 else 0.0
    P(L.box((0.7, 0.02, 0.1), (x, YF + dy, TOP - 0.1), "dark_metal", bevel=0.008, seg=1))
    P(L.box((0.2, 0.025, 0.022), (x, YF + dy - 0.02, TOP - 0.1), "steel", bevel=0.006, seg=1))
# undershelf and cross rails
SZ = 0.2
P(L.box((X1 - X0 - 0.06, YB - YF - 0.06, 0.025), (0, YC, SZ), "steel", bevel=0.006, seg=1))
for y in (YF + 0.04, YB - 0.04):
    P(L.box((X1 - X0 - 0.08, 0.025, 0.025), (0, y, SZ - 0.02), "dark_metal", bevel=0.004, seg=1))
# front towel rail with a grubby tea towel
P(L.tube([(X0 + 0.06, YF - 0.05, TOP - 0.12), (X1 - 0.06, YF - 0.05, TOP - 0.12)], 0.01, "steel", sides=5))
for x in (X0 + 0.06, X1 - 0.06):
    P(L.box((0.02, 0.05, 0.02), (x, YF - 0.025, TOP - 0.12), "steel", bevel=0.0))
towel_f = L.frame_from((0.55, YF - 0.065, 0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(-0.12, TOP - 0.11), (0.12, TOP - 0.11), (0.13, TOP - 0.36), (0.07, TOP - 0.38), (-0.01, TOP - 0.35),
            (-0.11, TOP - 0.37)]], towel_f, 0.008, "cream"))
P(L.prism([[(-0.12, TOP - 0.2), (0.125, TOP - 0.2), (0.126, TOP - 0.23), (-0.12, TOP - 0.23)],
           [(-0.12, TOP - 0.28), (0.128, TOP - 0.28), (0.13, TOP - 0.31), (-0.115, TOP - 0.31)]],
          L.frame_from((0.55, YF - 0.0735, 0), (1, 0, 0), (0, 0, 1)), 0.001, "teal"))
P(L.prism([B.blob(0.04, TOP - 0.3, 0.035, seed=5, wob=0.4)], L.frame_from((0.55, YF - 0.074, 0), (1, 0, 0), (0, 0, 1)), 0.001,
          "grease_stain"))

# ---------------------------------------------------------------- chopping board, cleaver and the tentacle
BX, BY = -0.3, -0.04
BW, BD = 0.7, 0.46
P(L.box((BW, BD, 0.04), (BX, BY, TOP + 0.02), "wood", bevel=0.008, seg=1, rot=(0, 0, -3)))
bt = L.frame_from((0, 0, TOP + 0.0405), (1, 0, 0), (0, 1, 0))
P(L.prism([[(BX - 0.3, BY - 0.18), (BX + 0.1, BY - 0.2), (BX + 0.1, BY - 0.19), (BX - 0.3, BY - 0.17)],
           [(BX - 0.2, BY + 0.18), (BX + 0.25, BY + 0.12), (BX + 0.25, BY + 0.13), (BX - 0.2, BY + 0.19)],
           [(BX - 0.28, BY + 0.05), (BX - 0.05, BY + 0.2), (BX - 0.055, BY + 0.207), (BX - 0.285, BY + 0.057)]],
          bt, 0.001, "wood_dark"))
P(L.prism([B.blob(BX + 0.22, BY - 0.12, 0.04, seed=12, wob=0.4), B.blob(BX - 0.18, BY + 0.1, 0.035, seed=13, wob=0.4),
           B.blob(BX + 0.3, BY + 0.1, 0.025, seed=14, wob=0.4)], bt, 0.0015, "blood_veg"))
BT = TOP + 0.04
# the tentacle: thick end lying on the board, chopped rounds, the tip flopping over the front edge
TX0 = BX + 0.06
tent = [(TX0, BY + 0.02, BT + 0.035), (TX0 + 0.12, BY + 0.03, BT + 0.035), (TX0 + 0.22, BY - 0.01, BT + 0.033)]
P(L.tube(tent, 0.035, "tentacle", sides=8))
for i in range(1, 3):
    p = tent[i]
    P(L.cyl(0.011, 0.01, (p[0], p[1] - 0.032, p[2] - 0.006), "cream", verts=6, rot=(90, 0, 0), bevel=0.0))
# the flop: from the thick end it curls off the front of the board and hangs over the worktop edge
flop = [(TX0, BY + 0.02, BT + 0.035), (TX0 - 0.1, BY - 0.06, BT + 0.03), (TX0 - 0.16, BY - 0.2, BT + 0.02),
        (TX0 - 0.18, YF - 0.0, TOP + 0.02), (TX0 - 0.17, YF - 0.035, TOP - 0.06), (TX0 - 0.15, YF - 0.04, TOP - 0.16),
        (TX0 - 0.1, YF - 0.035, TOP - 0.22), (TX0 - 0.07, YF - 0.03, TOP - 0.2)]
P(L.tube(flop, 0.028, "tentacle", sides=7))
P(L.sphere(0.012, flop[-1], "tentacle", seg=6, rings=4))
for i in (2, 4, 5):
    p = flop[i]
    P(L.cyl(0.01, 0.01, (p[0] + 0.02, p[1] - 0.02, p[2]), "cream", verts=6, rot=(90, 0, 0), bevel=0.0))
# chopped rounds, cut faces up showing pale flesh
for i in range(6):
    x = TX0 + 0.28 + i * 0.045 + (0.008 if i % 2 else 0.0)
    y = BY - 0.03 + (0.012 if i % 3 == 1 else 0.0)
    P(L.cyl(0.03 - i * 0.002, 0.016, (x, y, BT + 0.008), "tentacle", verts=8, bevel=0.0, rot=(0, (i % 2) * 14 - 7, 0)))
    P(L.cyl(0.022 - i * 0.002, 0.004, (x, y, BT + 0.017), "porcelain_stain", verts=8, bevel=0.0, rot=(0, (i % 2) * 14 - 7, 0)))
# the cleaver, stuck blade-down in the board
CX, CY = TX0 + 0.25, BY + 0.0
# the blade leans back so its face catches the light
P(L.box((0.24, 0.01, 0.13), (CX, CY + 0.02, BT + 0.05), "mirror", bevel=0.003, seg=1, rot=(-30, 0, 8)))
P(L.box((0.24, 0.012, 0.02), (CX, CY + 0.05, BT + 0.105), "dark_metal", bevel=0.0, rot=(-30, 0, 8)))     # spine
P(L.cyl(0.014, 0.006, (CX - 0.07, CY + 0.035, BT + 0.08), "board_dark", verts=8, rot=(60, 0, 8), bevel=0.0))
P(L.tube([(CX + 0.11, CY + 0.05, BT + 0.09), (CX + 0.25, CY + 0.075, BT + 0.115)], 0.018, "board_dark", sides=6))
for d in (0.16, 0.22):
    P(L.cyl(0.005, 0.038, (CX + d, CY + 0.05 + (d - 0.11) * 0.18, BT + 0.09 + (d - 0.11) * 0.18), "steel", verts=5,
            rot=(60, 0, 8), bevel=0.0))

# ---------------------------------------------------------------- the rest of the worktop
# a steel bowl of chopped bits
BWX, BWY = 0.22, 0.16
P(L.lathe([(0.0, 0.0), (0.06, 0.0), (0.12, 0.04), (0.14, 0.09), (0.13, 0.09), (0.0, 0.03)], (BWX, BWY, TOP), "steel", verts=14))
P(L.cyl(0.12, 0.01, (BWX, BWY, TOP + 0.07), "tentacle", verts=12, bevel=0.0))
rnd = random.Random(21)
for i in range(7):
    a = rnd.uniform(0, 2 * math.pi)
    r = rnd.uniform(0.0, 0.08)
    P(L.cyl(0.02, 0.012, (BWX + r * math.cos(a), BWY + r * math.sin(a), TOP + 0.08), "tentacle", verts=6, bevel=0.0,
            rot=(rnd.uniform(-30, 30), rnd.uniform(-30, 30), 0)))
# a tray of eyeball veg staring at whoever is cooking
P(L.box((0.34, 0.24, 0.03), (0.62, -0.15, TOP + 0.015), "dark_metal", bevel=0.006, seg=1, rot=(0, 0, 6)))
for i, (x, y) in enumerate(((-0.1, -0.05), (0.0, -0.06), (0.1, -0.04), (-0.06, 0.05), (0.05, 0.05), (0.12, 0.06))):
    ex, ey = 0.62 + x, -0.15 + y
    P(L.sphere(0.04, (ex, ey, TOP + 0.06), "egg_white", seg=8, rings=6))
    P(L.cyl(0.02, 0.008, (ex + 0.005, ey - 0.03, TOP + 0.07), "plant_purple" if i % 2 else "teal", verts=8, rot=(70, 0, 8 * i - 20),
            bevel=0.0))
    P(L.cyl(0.009, 0.004, (ex + 0.006, ey - 0.036, TOP + 0.071), "board_dark", verts=6, rot=(70, 0, 8 * i - 20), bevel=0.0))
# squeeze bottle and a ticket spike with orders on it
P(L.cyl(0.035, 0.16, (0.86, 0.26, TOP + 0.08), "hazard_yellow", verts=10, bevel=0.01, seg=1))
P(L.cyl(0.012, 0.05, (0.86, 0.26, TOP + 0.185), "hazard_yellow", verts=6, r2=0.004, bevel=0.0))
P(L.cyl(0.05, 0.015, (0.55, 0.3, TOP + 0.008), "dark_metal", verts=10, bevel=0.0))
P(L.cyl(0.004, 0.18, (0.55, 0.3, TOP + 0.1), "steel", verts=4, r2=0.001, bevel=0.0))
for i in range(4):
    P(L.box((0.09, 0.11, 0.003), (0.55, 0.3, TOP + 0.03 + i * 0.012), "paper", bevel=0.0, rot=(3 * i - 4, 2 * i, 20 * i)))
# a grimy splash on the back upstand
P(ML.flat([B.blob(-0.5, TOP + 0.06, 0.04, seed=31, wob=0.4), B.blob(0.1, TOP + 0.05, 0.03, seed=32, wob=0.4)],
          L.frame_from((0, YB - 0.021, 0), (1, 0, 0), (0, 0, 1)), "grease_stain", name="splash"))

# ---------------------------------------------------------------- under the shelf: veg crate, sack, pans
CRX = -0.5
P(L.box((0.5, 0.36, 0.2), (CRX, 0.0, SZ + 0.11), "wood_dark", bevel=0.01, seg=1))
P(L.box((0.46, 0.32, 0.01), (CRX, 0.0, SZ + 0.2), "board_dark", bevel=0.0))
rnd = random.Random(41)
for i in range(9):
    x = CRX + rnd.uniform(-0.18, 0.18)
    y = rnd.uniform(-0.12, 0.12)
    P(L.sphere(0.055, (x, y, SZ + 0.22), "plant_purple" if i % 3 else "plant_spot", seg=7, rings=5, scale=(1, 1, 0.9)))
    if i % 2 == 0:
        P(L.cyl(0.006, 0.05, (x, y, SZ + 0.28), "plant_green", verts=4, bevel=0.0, rot=(15, 10, 0)))
P(L.lathe([(0.0, 0.0), (0.16, 0.0), (0.18, 0.12), (0.15, 0.3), (0.06, 0.4), (0.09, 0.44), (0.0, 0.44)], (0.05, 0.05, SZ + 0.012),
          "sack", verts=10))
P(L.cyl(0.07, 0.03, (0.05, 0.05, SZ + 0.4), "tape", verts=8, bevel=0.0))
for i in range(3):
    P(L.cyl(0.16 - i * 0.01, 0.07, (0.6, 0.0, SZ + 0.05 + i * 0.07), "steel" if i != 1 else "dark_metal", verts=14, bevel=0.006,
            seg=1))
P(L.tube([(0.76, 0.0, SZ + 0.2), (0.93, -0.02, SZ + 0.2)], 0.014, "rubber", sides=5))

B.finish(ID, parts,
         sockets=[],
         figure=(-1.5, 0.35, 0), az=30, el=34,
         views=[("front", (0, 0, 0.6), 0, 12, 5.5), ("top", (0, 0, 0.9), 20, 60, 3.5)],
         game_target=(0, 0, 0.5))
