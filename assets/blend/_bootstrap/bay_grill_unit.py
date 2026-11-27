# Bootstrap generator for assets/blend/props/grill_unit.blend.
# WARNING: re-running this script OVERWRITES grill_unit.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_grill_unit.py
#
# 2 x 1 tiles (x = -1..1, y = -0.5..0.5), about 2 m tall. A greasy short-order
# cooker: a flat griddle with patties, eggs and a curled tentacle sizzling, a
# fryer with a basket of fries in glowing oil, a stainless extractor hood with
# a filthy baffle filter, a gas bottle chained under a side shelf and a stack
# of plates. The cook stands in front (-Y) facing it.

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "grill_unit"
parts = B.start()
B.materials()
P = parts.append

TOP = 0.9                 # worktop height
YF, YB = -0.36, 0.42      # cabinet front / back
XL, XR = -0.97, 0.56      # cabinet ends; the side shelf and gas bottle run XR..0.97
XC = (XL + XR) / 2

# ---------------------------------------------------------------- cabinet
P(L.box((XR - XL - 0.06, YB - YF - 0.06, 0.1), (XC, (YF + YB) / 2 + 0.02, 0.05), "rubber", bevel=0.015, seg=1))
P(L.box((XR - XL, YB - YF, TOP - 0.2), (XC, (YF + YB) / 2, 0.1 + (TOP - 0.2) / 2), "dark_metal", bevel=0.025, seg=2))
# control strip under the worktop, angled toward the cook
P(L.box((XR - XL + 0.01, 0.1, 0.12), (XC, YF + 0.03, TOP - 0.08), "steel", bevel=0.02, seg=1, rot=(-12, 0, 0)))
# knobs
for i, x in enumerate((-0.8, -0.62, -0.44, -0.26, 0.2, 0.38)):
    P(L.cyl(0.03, 0.04, (x, YF - 0.035, TOP - 0.08), "neon_red" if i != 2 else "dark_metal", verts=8,
            rot=(78, 0, 0), bevel=0.0))
    P(L.box((0.008, 0.012, 0.03), (x, YF - 0.058, TOP - 0.075), "cream", bevel=0.0, rot=(78, 0, i * 25)))
# burner glow showing through a slot under the griddle
P(L.box((0.8, 0.02, 0.035), (-0.5, YF + 0.0, TOP - 0.16), "heat_glow", bevel=0.0))
# two steel doors, the left one dented and patched
for k, x in enumerate((-0.6, 0.14)):
    w = 0.66 if k == 0 else 0.7
    P(L.box((w, 0.03, 0.5), (x, YF - 0.005, 0.42), "steel", bevel=0.015, seg=1))
    P(L.box((0.2, 0.03, 0.03), (x, YF - 0.03, 0.62), "dark_metal", bevel=0.01, seg=1))
P(L.box((0.22, 0.012, 0.16), (-0.75, YF - 0.022, 0.3), "rust", bevel=0.004, seg=1, rot=(0, -6, 0)))
P(B.bolts(L.frame_from((0, YF - 0.028, 0), (1, 0, 0), (0, 0, 1)), [(-0.84, 0.24), (-0.66, 0.24), (-0.84, 0.36), (-0.66, 0.36)],
          r=0.01, depth=0.006))
# hazard stripe on the kick plate and grease runs down the front
P(L.box((XR - XL - 0.1, 0.012, 0.04), (XC, YF + 0.025, 0.12), "hazard_yellow", bevel=0.0))
front = L.frame_from((0, YF - 0.021, 0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(-0.32, 0.67), (-0.3, 0.67), (-0.3, 0.5), (-0.31, 0.47), (-0.32, 0.5)],
           [(-0.1, 0.67), (-0.085, 0.67), (-0.085, 0.58), (-0.093, 0.56), (-0.1, 0.58)],
           [(0.45, 0.67), (0.47, 0.67), (0.47, 0.44), (0.46, 0.41), (0.45, 0.44)]], front, 0.004, "grease"))

# ---------------------------------------------------------------- worktop, griddle and splash guard
P(L.box((XR - XL + 0.02, YB - YF + 0.02, 0.04), (XC, (YF + YB) / 2, TOP - 0.02), "steel", bevel=0.012, seg=1))
GX0, GX1 = -0.93, -0.06
GXC = (GX0 + GX1) / 2
GY0, GY1 = YF + 0.06, YB - 0.1
P(L.box((GX1 - GX0, GY1 - GY0, 0.04), (GXC, (GY0 + GY1) / 2, TOP + 0.02), "rubber", bevel=0.008, seg=1))
# low splash guard round the back and sides of the griddle
P(L.box((GX1 - GX0 + 0.04, 0.03, 0.1), (GXC, GY1 + 0.015, TOP + 0.05), "steel", bevel=0.01, seg=1))
for x in (GX0 - 0.015, GX1 + 0.015):
    P(L.box((0.03, GY1 - GY0, 0.08), (x, (GY0 + GY1) / 2, TOP + 0.04), "steel", bevel=0.01, seg=1))
# grease trough at the front edge
P(L.box((GX1 - GX0 - 0.1, 0.05, 0.02), (GXC, YF + 0.02, TOP + 0.005), "grease", bevel=0.005, seg=1))
gtop = L.frame_from((0, 0, TOP + 0.0405), (1, 0, 0), (0, 1, 0))
P(L.prism([B.blob(-0.25, 0.12, 0.08, seed=4), B.blob(-0.7, -0.15, 0.06, seed=5)], gtop, 0.001, "grease"))

# food: three patties, two fried eggs, a curled tentacle sausage, a spatula
FZ = TOP + 0.04
for (x, y) in ((-0.78, 0.1), (-0.58, 0.14), (-0.66, -0.08)):
    P(L.cyl(0.07, 0.028, (x, y, FZ + 0.014), "patty", verts=10, bevel=0.0))
for (x, y, s) in ((-0.3, -0.12, 0), (-0.18, 0.03, 1)):
    P(L.prism([B.blob(x, y, 0.075, n=10, seed=11 + s, wob=0.22)], gtop, 0.008, "egg_white"))
    P(L.sphere(0.03, (x + 0.01, y - 0.005, FZ + 0.012), "yolk", seg=8, rings=5, scale=(1, 1, 0.55)))
tent = []
for i in range(9):
    a = math.radians(30 + i * 34)
    rr = 0.1 - i * 0.008
    tent.append((-0.36 + rr * math.cos(a), 0.17 + rr * math.sin(a), FZ + 0.022))
P(L.tube(tent, 0.022, "tentacle", sides=6))
P(L.sphere(0.024, tent[0], "tentacle", seg=8, rings=5))
for i in range(1, 8, 2):
    P(L.cyl(0.009, 0.01, (tent[i][0], tent[i][1], FZ + 0.042), "cream", verts=6, bevel=0.0))   # suckers
# spatula resting on the griddle edge
P(L.box((0.11, 0.09, 0.006), (-0.1, -0.2, FZ + 0.01), "steel", bevel=0.0, rot=(0, 4, 20)))
P(L.tube([(-0.06, -0.23, FZ + 0.015), (0.08, -0.33, FZ + 0.05)], 0.011, "wood_dark", sides=5))
# sizzle: steam and smoke puffs
parts += B.cloud((-0.68, -0.1, FZ + 0.22), 0.09)
parts += B.cloud((-0.28, -0.16, FZ + 0.32), 0.07, seed=1)

# ---------------------------------------------------------------- fryer
FRX0, FRX1 = 0.02, 0.5
FRC = (FRX0 + FRX1) / 2
P(L.box((FRX1 - FRX0, 0.6, 0.06), (FRC, 0.02, TOP + 0.03), "steel", bevel=0.012, seg=1))
P(L.box((FRX1 - FRX0 - 0.08, 0.5, 0.01), (FRC, 0.02, TOP + 0.055), "fry_oil", bevel=0.0))
# a basket sunk in the oil with fries poking up, handle out to the front
BK = (FRC - 0.05, -0.02)
P(L.box((0.26, 0.32, 0.06), (BK[0], BK[1], TOP + 0.075), "dark_metal", bevel=0.008, seg=1))
P(L.box((0.22, 0.28, 0.01), (BK[0], BK[1], TOP + 0.106), "fries", bevel=0.0))
for i in range(9):
    fx = BK[0] - 0.09 + (i % 3) * 0.08 + (0.015 if i // 3 == 1 else 0)
    fy = BK[1] - 0.09 + (i // 3) * 0.09
    P(L.box((0.022, 0.022, 0.1), (fx, fy, TOP + 0.13), "fries", bevel=0.0, rot=((i % 2) * 14 - 7, (i % 3) * 10 - 10, i * 20)))
P(L.tube([(BK[0], BK[1] - 0.16, TOP + 0.1), (BK[0], BK[1] - 0.3, TOP + 0.14), (BK[0], BK[1] - 0.42, TOP + 0.15)],
         0.012, "steel", sides=5))
P(L.cyl(0.022, 0.12, (BK[0], BK[1] - 0.42, TOP + 0.15), "dark_metal", verts=8, rot=(90, 0, 0), bevel=0.006, seg=1))
# the spare basket hangs on the splashback
P(L.box((0.22, 0.08, 0.16), (FRC + 0.1, YB - 0.06, TOP + 0.3), "dark_metal", bevel=0.008, seg=1, rot=(0, 0, 0)))
parts += B.cloud((FRC + 0.05, -0.1, TOP + 0.32), 0.07, seed=2)

# ---------------------------------------------------------------- splashback (cream tiles with grease splats)
SBZ0, SBZ1 = TOP, 1.5
P(L.box((1.94, 0.04, SBZ1 - SBZ0), (0.0, YB + 0.02, (SBZ0 + SBZ1) / 2), "cream", bevel=0.01, seg=1))
sb = L.frame_from((0, YB - 0.001, 0), (1, 0, 0), (0, 0, 1))
grid = []
for i in range(1, 12):
    x = -0.97 + i * 0.162
    grid.append([(x - 0.004, SBZ0 + 0.02), (x + 0.004, SBZ0 + 0.02), (x + 0.004, SBZ1 - 0.02), (x - 0.004, SBZ1 - 0.02)])
for j in range(1, 4):
    z = SBZ0 + j * 0.15
    grid.append([(-0.96, z - 0.004), (0.96, z - 0.004), (0.96, z + 0.004), (-0.96, z + 0.004)])
P(ML.flat(grid, sb, "sand_panel"))
sb2 = L.frame_from((0, YB - 0.002, 0), (1, 0, 0), (0, 0, 1))
P(ML.flat([B.blob(-0.6, 1.08, 0.09, seed=21, wob=0.35), B.blob(-0.2, 1.0, 0.07, seed=22, wob=0.35),
           B.blob(0.3, 1.15, 0.1, seed=23, wob=0.3)], sb2, "grease_stain"))
# order slips clipped to a rail
P(L.tube([(-0.9, YB - 0.03, 1.4), (0.5, YB - 0.03, 1.4)], 0.01, "steel", sides=5))
for i, x in enumerate((-0.8, -0.62, -0.46, -0.1)):
    P(L.box((0.1, 0.006, 0.13), (x, YB - 0.04, 1.33), "paper", bevel=0.0, rot=(0, (i % 2) * 8 - 4, 0)))
    P(L.box((0.06, 0.004, 0.01), (x, YB - 0.045, 1.32), "neon_red", bevel=0.0))
    P(L.box((0.07, 0.004, 0.008), (x, YB - 0.045, 1.29), "dark_metal", bevel=0.0))

# ---------------------------------------------------------------- extractor hood with a filthy filter
HZ0, HZ1 = 1.5, 1.86
HY0, HY1 = -0.3, 0.46          # bottom front / back
HYT = 0.02                     # top front (the front face leans back as it rises)
hood = L.prism([[(HY0, HZ0), (HY1, HZ0), (HY1, HZ1), (HYT, HZ1), (HY0, HZ0 + 0.08)]],
               L.frame_from((-0.97, 0, 0), (0, 1, 0), (0, 0, 1)), 1.94, "steel", name="hood", bevel=0.025, seg=2)
P(hood)
# rust-orange lip band round the bottom
P(L.box((1.96, 0.05, 0.08), (0.0, HY0 + 0.0, HZ0 + 0.04), "rust", bevel=0.015, seg=1))
# the filter: dark baffle slats on the sloping front face, caked in grease
ang = math.atan2(HZ1 - (HZ0 + 0.08), HYT - HY0)      # slope of the front face
fv = (0, math.cos(ang), math.sin(ang))
mid = (0.0, (HY0 + HYT) / 2 - 0.012, (HZ0 + 0.08 + HZ1) / 2 + 0.006)
fr_f = L.frame_from(mid, (1, 0, 0), fv)
slope_len = math.hypot(HZ1 - HZ0 - 0.08, HYT - HY0)
P(L.prism([[(-0.9, -slope_len / 2 + 0.04), (0.9, -slope_len / 2 + 0.04), (0.9, slope_len / 2 - 0.04),
            (-0.9, slope_len / 2 - 0.04)]], fr_f, 0.006, "dark_metal"))
slats = []
for i in range(14):
    x = -0.84 + i * 0.13
    slats.append([(x - 0.035, -slope_len / 2 + 0.07), (x + 0.035, -slope_len / 2 + 0.07),
                  (x + 0.035, slope_len / 2 - 0.07), (x - 0.035, slope_len / 2 - 0.07)])
fr_f2 = L.frame_from((mid[0], mid[1] - 0.006 * math.sin(ang) * 0, mid[2]), (1, 0, 0), fv)
P(L.prism(slats, fr_f2, 0.014, "grime"))
P(L.prism([B.blob(-0.5, 0.0, 0.12, seed=31, wob=0.3), B.blob(0.35, 0.03, 0.1, seed=32, wob=0.3)], fr_f2, 0.018, "grease_stain"))
# grease drips hanging off the lip
for i, x in enumerate((-0.7, -0.38, -0.05, 0.42, 0.7)):
    ln = 0.05 + (i % 3) * 0.025
    P(L.cyl(0.012, ln, (x, HY0 - 0.01, HZ0 - ln / 2 + 0.01), "grease", verts=6, r2=0.006, rot=(0, 0, 0), bevel=0.0))
    P(L.sphere(0.014, (x, HY0 - 0.01, HZ0 - ln + 0.005), "grease", seg=5, rings=4))
# warm light strip under the hood
P(L.box((1.6, 0.04, 0.012), (0.0, 0.05, HZ0 - 0.005), "cream_glow", bevel=0.0))
# duct stub on top, out the back
P(L.cyl(0.13, 0.12, (-0.2, 0.25, HZ1 + 0.05), "steel", verts=12, bevel=0.01, seg=1))
P(L.cyl(0.14, 0.03, (-0.2, 0.25, HZ1 + 0.11), "dark_metal", verts=12, bevel=0.0))
P(L.box((0.9, 0.12, 0.09), (0.45, 0.36, HZ1 + 0.045), "dark_metal", bevel=0.02, seg=1))   # fan housing
for i in range(4):
    P(L.box((0.6, 0.02, 0.012), (0.45, 0.296, HZ1 + 0.02 + i * 0.018), "rubber", bevel=0.0))
# hood side stays down to the worktop
for x in (-0.95, 0.95):
    P(L.box((0.04, 0.04, HZ0 - TOP), (x, YB + 0.0, (TOP + HZ0) / 2), "dark_metal", bevel=0.008, seg=1))

# ---------------------------------------------------------------- side shelf, plates and gas bottle (right end)
SX0, SX1 = XR, 0.97
SXC = (SX0 + SX1) / 2
P(L.box((SX1 - SX0, 0.62, 0.04), (SXC, 0.03, TOP - 0.02), "steel", bevel=0.012, seg=1))
for y in (-0.22, 0.28):
    P(L.tube([(SX0 + 0.01, y, 0.55), (SX1 - 0.04, y, TOP - 0.04)], 0.014, "dark_metal", sides=5))
# a leaning stack of plates, one chipped teal-rimmed odd one
for i in range(6):
    m = "porcelain" if i != 3 else "teal"
    P(L.cyl(0.12, 0.022, (SXC + 0.005 * i, -0.06, TOP + 0.011 + i * 0.024), m, verts=12, r2=0.13, bevel=0.0))
# squeeze bottles
P(L.cyl(0.035, 0.15, (SXC + 0.08, 0.2, TOP + 0.075), "neon_red", verts=10, bevel=0.01, seg=1))
P(L.cyl(0.012, 0.05, (SXC + 0.08, 0.2, TOP + 0.175), "neon_red", verts=6, r2=0.004, bevel=0.0))
P(L.cyl(0.035, 0.15, (SXC - 0.06, 0.22, TOP + 0.075), "hazard_yellow", verts=10, bevel=0.01, seg=1))
P(L.cyl(0.012, 0.05, (SXC - 0.06, 0.22, TOP + 0.175), "hazard_yellow", verts=6, r2=0.004, bevel=0.0))
# gas bottle, chained to the cabinet, hose into the side
GBX, GBY = SXC + 0.01, 0.06
P(L.lathe([(0.0, 0.0), (0.13, 0.0), (0.15, 0.04), (0.15, 0.56), (0.12, 0.64), (0.05, 0.67), (0.0, 0.67)],
          (GBX, GBY, 0.0), "neon_red", verts=16))
P(L.cyl(0.152, 0.07, (GBX, GBY, 0.42), "cream", verts=16, bevel=0.0))
P(L.cyl(0.03, 0.08, (GBX, GBY, 0.7), "steel", verts=8, bevel=0.0))
P(L.cyl(0.045, 0.03, (GBX, GBY, 0.75), "dark_metal", verts=8, bevel=0.0))
# a cream warning diamond with a red flame on the front
gfr = L.frame_from((GBX, GBY - 0.151, 0.26), (1, 0, 0), (0, 0, 1))
P(L.prism([[(0, -0.08), (0.08, 0), (0, 0.08), (-0.08, 0)]], gfr, 0.004, "cream"))
P(L.prism([[(-0.025, -0.04), (0.025, -0.04), (0.03, 0.0), (0.0, 0.05), (0.004, 0.012), (-0.03, 0.0)]],
          L.frame_from((GBX, GBY - 0.155, 0.26), (1, 0, 0), (0, 0, 1)), 0.003, "neon_red"))
P(L.tube([(GBX, GBY, 0.72), (GBX - 0.08, GBY - 0.02, 0.76), (SX0 - 0.0, GBY - 0.05, 0.62), (SX0 - 0.0, GBY - 0.05, 0.5)],
         0.014, "rubber", sides=5))
P(L.tube([(SX0, GBY - 0.17, 0.48), (GBX - 0.08, GBY - 0.16, 0.5), (GBX + 0.06, GBY - 0.155, 0.5), (SX1 - 0.02, GBY - 0.12, 0.48)],
         0.008, "steel", sides=4))
# grease puddle in front

B.finish(ID, parts,
         sockets=[("staff", (0, -0.8, 0), (0, 1))],   # the cook faces the grill (+Y)
         figure=(-1.5, 0.35, 0), az=30, el=30,
         views=[("front", (0, 0, 1.0), 0, 10, 6.5), ("side", (0, 0, 1.0), 70, 20, 6.5)],
         game_target=(0, 0, 0.8))
