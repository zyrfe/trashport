# Bootstrap generator for assets/blend/props/noodle_counter.blend.
# WARNING: re-running this script OVERWRITES noodle_counter.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_noodle_counter.py
#
# 2 x 1 tiles (x = -1..1, y = -0.5..0.5), about 2.2 m tall. A ramen-bar style
# counter: a slatted wooden counter with a customer ledge (two bowls of
# noodles, a chopstick jar, a soy bottle), a raised pass, and behind it a big
# stock pot steaming on a glowing burner, a small pot, a stack of bowls and a
# chopping board. A wooden frame over it carries a short red cloth banner with
# a bowl on it and three glowing paper lanterns. Customers order in front
# (-Y); staff stand behind (+Y).

import math
import os
import sys

from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "noodle_counter"
parts = B.start()
B.materials()
P = parts.append
L.M("lantern_red", "#FF5A3C", 0.6, 0.0, emit=1.6)
L.M("lantern_cream", "#FFE2A8", 0.6, 0.0, emit=1.8)
L.M("noodle", "#F2D48A", 0.5, 0.0)
L.M("broth", "#C98A3A", 0.2, 0.0)
L.M("cloth_red", "#C8372B", 0.9, 0.0)

YF, YB = -0.3, 0.42        # body front / back
TOP = 0.98                 # customer ledge
KTOP = 0.92                # kitchen worktop
X0, X1 = -0.97, 0.97

# ---------------------------------------------------------------- counter body
P(L.box((X1 - X0 - 0.06, YB - YF - 0.06, 0.1), (0, (YF + YB) / 2 + 0.02, 0.05), "rubber", bevel=0.012, seg=1))
P(L.box((X1 - X0, YB - YF, KTOP - 0.1 - 0.04), (0, (YF + YB) / 2, 0.1 + (KTOP - 0.14) / 2), "wood", bevel=0.025, seg=1))
# vertical slats on the customer face
fr = L.frame_from((0, YF - 0.001, 0), (1, 0, 0), (0, 0, 1))
slats = []
for i in range(1, 16):
    x = X0 + i * (X1 - X0) / 16
    slats.append([(x - 0.006, 0.14), (x + 0.006, 0.14), (x + 0.006, TOP - 0.12), (x - 0.006, TOP - 0.12)])
P(ML.flat(slats, fr, "wood_dark", name="slats"))
# red band under the ledge with a cream bowl emblem in the middle
P(L.box((X1 - X0 + 0.01, 0.03, 0.1), (0, YF - 0.012, TOP - 0.11), "neon_red", bevel=0.01, seg=1))
em = L.frame_from((0, YF - 0.029, TOP - 0.11), (1, 0, 0), (0, 0, 1))
P(ML.flat([[(0.05 * math.cos(math.radians(180 + i * 20)), 0.035 * math.sin(math.radians(180 + i * 20))) for i in range(10)]],
          em, "cream", name="emblem"))
P(ML.flat([[(-0.06, 0.004), (0.06, 0.004), (0.06, 0.012), (-0.06, 0.012)]], em, "cream", name="emblem_rim"))
# customer ledge (overhanging the front) and the raised pass behind it
P(L.box((X1 - X0 + 0.02, 0.36, 0.05), (0, YF + 0.07, TOP - 0.025), "wood_dark", bevel=0.015, seg=1))
P(L.box((X1 - X0 + 0.02, 0.1, 0.16), (0, 0.06, TOP + 0.05), "wood_dark", bevel=0.015, seg=1))
P(L.box((X1 - X0 + 0.04, 0.14, 0.03), (0, 0.06, TOP + 0.145), "wood", bevel=0.01, seg=1))
# kitchen worktop
P(L.box((X1 - X0, YB - 0.11, 0.04), (0, (0.11 + YB) / 2, KTOP - 0.02), "steel", bevel=0.01, seg=1))
# wear: a burn mark and a rust bloom on the band, scuffs on the kick
P(L.prism([B.blob(-0.5, -0.15, 0.05, seed=31), B.blob(0.62, -0.2, 0.04, seed=32)],
          L.frame_from((0, 0, TOP + 0.0008), (1, 0, 0), (0, 1, 0)), 0.001, "wood"))

# ---------------------------------------------------------------- on the customer ledge
def bowl(x, y, z, rim="neon_red", full=True, chopsticks=True):
    out = [L.lathe([(0.0, 0.0), (0.045, 0.0), (0.05, 0.01), (0.1, 0.06), (0.105, 0.075), (0.095, 0.075), (0.0, 0.03)],
                   (x, y, z), "porcelain", verts=14)]
    out.append(L.torus(0.1, 0.008, (x, y, z + 0.07), (0, 0, 0), rim, seg=12, sides=3))
    if full:
        out.append(L.cyl(0.09, 0.01, (x, y, z + 0.06), "broth", verts=14, bevel=0.0))
        for k in range(3):
            a = k * 2.1
            pts = [(x + 0.05 * math.cos(a + t * 0.9) * (1 - t * 0.2), y + 0.05 * math.sin(a + t * 0.9) * (1 - t * 0.2),
                    z + 0.068) for t in range(5)]
            out.append(L.tube(pts, 0.008, "noodle", sides=4))
        out.append(L.cyl(0.03, 0.01, (x + 0.04, y - 0.03, z + 0.07), "egg_white", verts=8, bevel=0.0))
        out.append(L.cyl(0.015, 0.012, (x + 0.04, y - 0.03, z + 0.072), "yolk", verts=8, bevel=0.0))
        out.append(L.box((0.05, 0.035, 0.008), (x - 0.04, y + 0.03, z + 0.07), "patty", bevel=0.0, rot=(0, 0, 25)))
    if chopsticks:
        for d in (-0.012, 0.012):
            out.append(L.tube([(x - 0.13, y + d - 0.02, z + 0.08), (x + 0.12, y + d + 0.05, z + 0.08)], 0.006, "wood_dark",
                              sides=4))
    return out


parts += bowl(-0.55, -0.15, TOP)
parts += bowl(0.35, -0.17, TOP, rim="teal")
# chopstick jar and a soy bottle
P(L.cyl(0.045, 0.12, (-0.05, -0.14, TOP + 0.06), "cloth_red", verts=10, bevel=0.0))
for k in range(6):
    a = k * 1.05
    P(L.tube([(-0.05 + 0.02 * math.cos(a), -0.14 + 0.02 * math.sin(a), TOP + 0.05),
              (-0.05 + 0.035 * math.cos(a), -0.14 + 0.035 * math.sin(a), TOP + 0.24)], 0.005, "wood", sides=3))
P(L.lathe([(0.0, 0.0), (0.035, 0.0), (0.035, 0.09), (0.015, 0.13), (0.012, 0.16), (0.0, 0.16)], (0.08, -0.12, TOP),
          "board_dark", verts=10))
P(L.cyl(0.036, 0.04, (0.08, -0.12, TOP + 0.05), "cream", verts=10, bevel=0.0))

# ---------------------------------------------------------------- kitchen: stock pot, small pot, bowls, board
SPX, SPY = -0.5, 0.27
P(L.cyl(0.2, 0.05, (SPX, SPY, KTOP + 0.025), "dark_metal", verts=16, bevel=0.0))
P(L.torus(0.16, 0.012, (SPX, SPY, KTOP + 0.052), (0, 0, 0), "heat_glow", seg=12, sides=3))
P(L.lathe([(0.0, 0.0), (0.17, 0.0), (0.18, 0.02), (0.18, 0.33), (0.19, 0.34), (0.17, 0.34), (0.17, 0.3), (0.0, 0.3)],
          (SPX, SPY, KTOP + 0.06), "steel", verts=18))
P(L.cyl(0.165, 0.01, (SPX, SPY, KTOP + 0.06 + 0.31), "broth", verts=16, bevel=0.0))
for s in (-1, 1):
    P(L.box((0.05, 0.03, 0.03), (SPX + s * 0.2, SPY, KTOP + 0.34), "dark_metal", bevel=0.008, seg=1))
# ladle
P(L.tube([(SPX + 0.05, SPY - 0.04, KTOP + 0.3), (SPX + 0.18, SPY - 0.1, KTOP + 0.6)], 0.012, "steel", sides=5))
# big steam
parts += B.cloud((SPX, SPY - 0.05, KTOP + 0.55), 0.12)
parts += B.cloud((SPX + 0.08, SPY - 0.1, KTOP + 0.78), 0.09, seed=1)
# small pot
P(L.cyl(0.12, 0.03, (0.52, 0.28, KTOP + 0.015), "dark_metal", verts=12, bevel=0.0))
P(L.lathe([(0.0, 0.0), (0.11, 0.0), (0.115, 0.15), (0.0, 0.15)], (0.52, 0.28, KTOP + 0.03), "dark_metal", verts=14))
P(L.tube([(0.63, 0.28, KTOP + 0.15), (0.85, 0.3, KTOP + 0.15)], 0.014, "wood_dark", sides=5))
parts += B.cloud((0.5, 0.25, KTOP + 0.3), 0.07, seed=2)
# a stack of bowls
for i in range(4):
    P(L.lathe([(0.04, 0.0), (0.09, 0.05), (0.095, 0.06), (0.0, 0.06)], (0.06, 0.28, KTOP + i * 0.035), "porcelain", verts=10,
              cap=False if i < 3 else True))
    P(L.cyl(0.0955, 0.012, (0.06, 0.28, KTOP + i * 0.035 + 0.05), "neon_red", verts=10, caps=False, bevel=0.0))
# chopping board with green onions and a cleaver
P(L.box((0.3, 0.2, 0.025), (-0.12, 0.27, KTOP + 0.012), "wood", bevel=0.006, seg=1, rot=(0, 0, 8)))
for k in range(7):
    P(L.cyl(0.012, 0.02, (-0.2 + k * 0.025, 0.26 + (k % 2) * 0.01, KTOP + 0.03), "plant_green", verts=6, rot=(0, 90, 0),
            bevel=0.0))
P(L.box((0.12, 0.07, 0.006), (-0.02, 0.3, KTOP + 0.03), "steel", bevel=0.0, rot=(0, 0, -20)))
P(L.box((0.08, 0.02, 0.02), (0.07, 0.33, KTOP + 0.035), "board_dark", bevel=0.0, rot=(0, 0, -20)))

# ---------------------------------------------------------------- frame, banner and lanterns
FZ = 2.1
FY = -0.28
for x in (X0 + 0.04, X1 - 0.04):
    P(L.box((0.07, 0.07, FZ), (x, YB - 0.04, FZ / 2), "wood_dark", bevel=0.012, seg=1))
    P(L.box((0.07, YB - FY + 0.04, 0.07), (x, (YB + FY) / 2, FZ - 0.035), "wood_dark", bevel=0.012, seg=1))
P(L.box((X1 - X0, 0.08, 0.08), (0, FY, FZ - 0.04), "wood_dark", bevel=0.015, seg=1))
P(L.box((X1 - X0 + 0.04, 0.1, 0.03), (0, FY, FZ + 0.015), "neon_red", bevel=0.008, seg=1))   # red cap on the beam
# short noren banner: three panels with slits, the middle one carries a bowl with steam
for k, xc in enumerate((-0.6, 0.0, 0.6)):
    P(L.box((0.56, 0.02, 0.26), (xc, FY + 0.05, FZ - 0.2), "cloth_red", bevel=0.006, seg=1, rot=(4, 0, 0)))
nf = L.frame_from((0, FY + 0.05 - 0.012, FZ - 0.2), (1, 0, 0), (0, -0.07, 0.998))
icon = [[(x * 1.0, y) for (x, y) in L.circle2d(0, 0.0, 0.08, 14)[7:]] + [(0.08, 0.0)]]
icon.append([(-0.09, 0.0), (0.09, 0.0), (0.09, 0.015), (-0.09, 0.015)])
for xs in (-0.035, 0.0, 0.035):
    icon.append([(xs - 0.006, 0.03), (xs + 0.006, 0.03), (xs + 0.012, 0.08), (xs, 0.08)])
P(ML.flat(icon, nf, "cream", name="noren_icon"))
P(ML.flat([[(x - 0.1, -0.11), (x + 0.1, -0.11), (x + 0.1, -0.09), (x - 0.1, -0.09)] for x in (-0.6, 0.6)], nf, "cream",
          name="noren_band"))
# three paper lanterns hanging from the beam in front of the banner
for k, (x, mat) in enumerate(((-0.62, "lantern_red"), (0.0, "lantern_cream"), (0.62, "lantern_red"))):
    cz = 1.68 - (0.03 if k == 1 else 0.0)
    P(L.tube([(x, FY - 0.08, FZ - 0.04), (x, FY - 0.08, cz + 0.16)], 0.006, "board_dark", sides=4))
    P(L.sphere(0.135, (x, FY - 0.08, cz), mat, seg=12, rings=8, scale=(1.0, 1.0, 0.92)))
    for dz in (-0.055, 0.055):
        rr = math.sqrt(max(0.0, 0.135 ** 2 - (dz / 0.92) ** 2)) + 0.003
        P(L.torus(rr, 0.006, (x, FY - 0.08, cz + dz), (0, 0, 0), "wood_dark", seg=12, sides=3))
    P(L.cyl(0.137, 0.012, (x, FY - 0.08, cz), "wood_dark", verts=12, caps=False, bevel=0.0))
    for s in (-1, 1):
        P(L.cyl(0.06, 0.03, (x, FY - 0.08, cz + s * 0.125), "board_dark", verts=10, bevel=0.0))
    P(L.tube([(x, FY - 0.08, cz - 0.14), (x, FY - 0.08, cz - 0.24)], 0.012, "neon_red" if k != 1 else "hazard_yellow",
             sides=4))

B.finish(ID, parts,
         sockets=[("use", (0, -0.8, 0), (0, 1)),       # customer faces the counter (+Y)
                  ("staff", (0, 0.8, 0), (0, -1))],    # cook faces the counter (-Y)
         figure=(-1.45, 0.6, 0), az=30, el=26,
         views=[("front", (0, 0, 1.1), 0, 10, 6.5), ("back", (0, 0, 1.0), 165, 30, 6.5)],
         game_target=(0, 0, 1.0))
