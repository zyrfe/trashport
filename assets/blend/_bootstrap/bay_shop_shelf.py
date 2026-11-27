# Bootstrap generator for assets/blend/props/shop_shelf.blend.
# WARNING: re-running this script OVERWRITES shop_shelf.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_shop_shelf.py
#
# 2 x 1 tiles (x = -1..1, y = -0.5..0.5), about 1.9 m tall. A retail shelving
# unit open on the front: teal uprights, a sand back panel, four shelves with
# price strips, stocked bottom to top with crates and fuel cells, spare parts,
# snacks and souvenirs, and a rust header board on top.

import math
import os
import random
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "shop_shelf"
parts = B.start()
B.materials()
P = parts.append
rnd = random.Random(5)

L.M("snack_red", "#FF4B3E", 0.45, 0.1)
L.M("snack_teal", "#2FA39A", 0.45, 0.1)
L.M("snack_yellow", "#E8B22A", 0.45, 0.1)

X0, X1 = -0.97, 0.97
YF, YB = -0.4, 0.42
SHELVES = [0.14, 0.56, 0.96, 1.36]   # shelf top surfaces
CAP = 1.72

# ---------------------------------------------------------------- frame
for x in (X0 + 0.035, X1 - 0.035):
    P(L.box((0.07, YB - YF, CAP + 0.02), (x, (YF + YB) / 2, (CAP + 0.02) / 2), "teal", bevel=0.02, seg=1))
    P(L.box((0.09, 0.1, 0.06), (x, YF + 0.05, 0.03), "dark_metal", bevel=0.012, seg=1))     # feet
P(L.box((X1 - X0 - 0.1, 0.04, CAP - 0.02), (0, YB - 0.02, CAP / 2), "sand_panel", bevel=0.01, seg=1))
# back panel slots (pegboard rows) as dark dots
bk = L.frame_from((0, YB - 0.041, 0), (1, 0, 0), (0, 0, 1))
dots = []
for k, z0 in enumerate(SHELVES):
    z = z0 + 0.33
    for i in range(-8, 9):
        dots.append(L.circle2d(i * 0.1, z, 0.008, 4))
P(ML.flat(dots, bk, "grime"))
# kick plate
P(L.box((X1 - X0 - 0.08, 0.04, 0.1), (0, YF + 0.04, 0.05), "dark_metal", bevel=0.01, seg=1))
# shelves with cream price strips
for z in SHELVES:
    P(L.box((X1 - X0 - 0.1, YB - YF - 0.06, 0.03), (0, (YF + YB) / 2 - 0.02, z - 0.015), "steel", bevel=0.006, seg=1))
    P(L.box((X1 - X0 - 0.1, 0.012, 0.05), (0, YF + 0.006, z - 0.02), "cream", bevel=0.0))
    pf = L.frame_from((0, YF - 0.0005, z - 0.02), (1, 0, 0), (0, 0, 1))
    tags = [[(x - 0.035, -0.012), (x + 0.035, -0.012), (x + 0.035, 0.012), (x - 0.035, 0.012)]
            for x in (-0.7, -0.25, 0.2, 0.65)]
    P(ML.flat(tags, pf, "neon_red" if z in (SHELVES[1], SHELVES[3]) else "dark_metal"))
# top cap and header board
P(L.box((X1 - X0 + 0.02, YB - YF + 0.02, 0.05), (0, (YF + YB) / 2, CAP + 0.02), "teal", bevel=0.015, seg=1))
P(L.box((1.3, 0.05, 0.22), (0, 0.18, CAP + 0.16), "rust", bevel=0.02, seg=1, rot=(0, 1.5, 0)))
hf = L.frame_from((0, 0.18 - 0.026, CAP + 0.16), (1, 0, 0), (0, 0, 1))
P(B.text("SUPPLIES", 0.12, hf, 0.004, "cream", name="hdr_txt"))
for x in (-0.55, 0.55):
    P(L.box((0.04, 0.04, 0.1), (x, 0.2, CAP + 0.06), "dark_metal", bevel=0.0))
# wear: rust on an upright, a scuff on the kick plate
fu = L.frame_from((X0 + 0.035, YF - 0.001, 0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(-0.03, 0.06), (0.03, 0.06), (0.03, 0.28), (0.0, 0.33), (-0.03, 0.22)]], fu, 0.003, "rust_stain"))
P(L.prism([[(-0.03, 1.1), (0.03, 1.04), (0.03, 1.22), (-0.03, 1.2)]],
          L.frame_from((X1 - 0.035, YF - 0.001, 0), (1, 0, 0), (0, 0, 1)), 0.003, "rust_stain"))


def crate(x, y, z, w, d, h, mat, band=None, rz=0.0):
    out = [L.box((w, d, h), (x, y, z + h / 2), mat, bevel=0.012, seg=1, rot=(0, 0, rz))]
    if band:
        out.append(L.box((w + 0.006, d * 0.3, h + 0.006), (x, y, z + h / 2), band, bevel=0.0, rot=(0, 0, rz)))
    return out


# ---------------------------------------------------------------- bottom: crates and fuel cells
z = SHELVES[0]
parts += crate(-0.68, -0.04, z, 0.46, 0.5, 0.33, "sand_panel", band="rust", rz=3)
parts += crate(-0.68, -0.02, z + 0.33, 0.34, 0.36, 0.06, "cream", rz=-6)
parts += crate(-0.24, 0.0, z, 0.36, 0.46, 0.28, "teal", band="cream", rz=-4)
for i in range(3):
    for j in range(2):
        cx, cy = 0.13 + i * 0.14, -0.16 + j * 0.16
        P(L.cyl(0.064, 0.28, (cx, cy, z + 0.14), "hazard_yellow", verts=8, bevel=0.0))
        P(L.cyl(0.066, 0.05, (cx, cy, z + 0.19), "rubber", verts=8, bevel=0.0))
        P(L.cyl(0.022, 0.03, (cx, cy, z + 0.295), "steel", verts=6, bevel=0.0))
parts += crate(0.73, -0.02, z, 0.36, 0.46, 0.36, "rust", band="dark_metal", rz=8)
P(L.prism([[(-0.08, -0.06), (0.08, -0.06), (0.08, 0.06), (-0.08, 0.06)]],
          L.frame_from((0.72 - 0.22 * math.sin(math.radians(8)) * 0, -0.22 - 0.001, z + 0.2), (1, 0, 0), (0, 0, 1)),
          0.003, "cream"))

# ---------------------------------------------------------------- shelf 2: spare parts
z = SHELVES[1]
# a parts bin full of gears and bolts
P(L.box((0.46, 0.38, 0.2), (-0.66, -0.07, z + 0.1), "dark_metal", bevel=0.015, seg=1))
P(L.box((0.42, 0.34, 0.02), (-0.66, -0.07, z + 0.19), "steel", bevel=0.0))
for k in range(6):
    gx, gy = -0.8 + k * 0.056, -0.16 + (k % 2) * 0.13
    P(L.cyl(0.045, 0.022, (gx, gy, z + 0.21), "rust" if k % 2 else "steel", verts=8, bevel=0.0, rot=(rnd.uniform(-25, 25), 0, 0)))
P(L.box((0.32, 0.012, 0.07), (-0.66, -0.265, z + 0.1), "cream", bevel=0.0))
# a big gear leaning on the back panel
gear = []
for i in range(24):
    a = 2 * math.pi * i / 24
    rr = 0.2 if (i % 2) == 0 else 0.165
    gear.append((rr * math.cos(a), rr * math.sin(a)))
gfr = L.frame_from((-0.2, 0.28, z + 0.21), (1, 0, 0), (0, 0.26, 0.97))
P(L.prism([gear], gfr, 0.035, "steel"))
P(L.prism([L.circle2d(0, 0, 0.06, 10)], gfr, 0.04, "dark_metal"))
# coils of hose
for i in range(2):
    P(L.torus(0.12, 0.036, (0.12, -0.08, z + 0.036 + i * 0.07), (0, 0, 0), "rubber" if i == 0 else "neon_red", seg=10, sides=4))
# pipe offcuts lying in a pile
for i in range(3):
    P(L.cyl(0.045, 0.5, (0.58, -0.2 + i * 0.09, z + 0.045 + (0.075 if i == 1 else 0)), "steel" if i != 1 else "teal",
            verts=8, rot=(0, 90, rnd.uniform(-6, 6)), bevel=0.0))
# jars of bolts
for i in range(3):
    jx = 0.42 + i * 0.15
    P(L.cyl(0.06, 0.16, (jx, 0.2, z + 0.08), "glass_dark", verts=8, bevel=0.0))
    P(L.cyl(0.062, 0.03, (jx, 0.2, z + 0.175), ("neon_red", "hazard_yellow", "teal")[i], verts=8, bevel=0.0))

# ---------------------------------------------------------------- shelf 3: snacks
z = SHELVES[2]
bag_mats = ["snack_red", "snack_yellow", "snack_teal"]
for i in range(7):
    x = -0.84 + i * 0.13
    rot = (-10 + (i % 2) * 8, 0, (i % 3 - 1) * 6)
    P(L.box((0.12, 0.06, 0.27), (x, -0.15, z + 0.135), bag_mats[i % 3], bevel=0.024, seg=1, rot=rot))
    P(L.box((0.07, 0.004, 0.08), (x, -0.185, z + 0.15), "cream", bevel=0.0, rot=rot))
# a gap (sold out) then cereal-ish boxes standing in a row
for i in range(4):
    x = 0.1 + i * 0.15
    m = ("rust", "teal", "hazard_yellow", "rust")[i]
    P(L.box((0.13, 0.26, 0.33), (x, -0.04, z + 0.165), m, bevel=0.008, seg=1))
    P(L.prism([L.circle2d(0, 0, 0.045, 8)], L.frame_from((x, -0.171, z + 0.2), (1, 0, 0), (0, 0, 1)), 0.003, "cream"))
# one box toppled over
P(L.box((0.13, 0.3, 0.26), (0.76, -0.1, z + 0.065), "teal", bevel=0.008, seg=1, rot=(90, 0, 12)))
# drink cans, a pyramid
for i, (cx, cz) in enumerate(((0.7, 0.0), (0.8, 0.0), (0.75, 0.14))):
    P(L.cyl(0.048, 0.14, (cx, 0.2, z + cz + 0.07), ("snack_red", "snack_teal", "snack_yellow")[i], verts=8, bevel=0.0))

# ---------------------------------------------------------------- shelf 4: souvenirs
z = SHELVES[3]
# ringed-planet desk globes on little stands
for i, (gx, pm, rm) in enumerate(((-0.78, "rust", "cream"), (-0.5, "teal", "hazard_yellow"), (-0.22, "plant_purple", "cream"))):
    P(L.cyl(0.05, 0.03, (gx, -0.08, z + 0.015), "dark_metal", verts=8, bevel=0.0))
    P(L.cyl(0.01, 0.08, (gx, -0.08, z + 0.06), "dark_metal", verts=5, bevel=0.0))
    P(L.sphere(0.09, (gx, -0.08, z + 0.18), pm, seg=8, rings=6))
    P(L.torus(0.13, 0.012, (gx, -0.08, z + 0.18), (70, 0, 20), rm, seg=12, sides=3))
# toy rockets
for i, gx in enumerate((0.0, 0.14)):
    P(L.cyl(0.045, 0.2, (gx, 0.08, z + 0.12), "cream", verts=8, bevel=0.0))
    P(L.cyl(0.045, 0.1, (gx, 0.08, z + 0.27), "neon_red", verts=8, r2=0.0, bevel=0.0))
    for a in (0, 120, 240):
        r = math.radians(a + 30 * i)
        P(L.box((0.06, 0.01, 0.08), (gx + 0.045 * math.cos(r), 0.08 + 0.045 * math.sin(r), z + 0.05), "teal",
                bevel=0.0, rot=(0, 0, a + 30 * i)))
# a plush alien: a purple blob with two eye stalks and a cream tag
PX, PY = 0.44, -0.08
P(L.sphere(0.15, (PX, PY, z + 0.125), "plant_purple", seg=10, rings=7, scale=(1.0, 0.85, 0.85)))
for s in (-1, 1):
    P(L.tube([(PX + s * 0.05, PY - 0.02, z + 0.22), (PX + s * 0.08, PY - 0.03, z + 0.31)], 0.014, "plant_purple", sides=5))
    P(L.sphere(0.035, (PX + s * 0.08, PY - 0.035, z + 0.33), "cream", seg=8, rings=5))
    P(L.sphere(0.016, (PX + s * 0.08, PY - 0.064, z + 0.33), "rubber", seg=6, rings=4))
P(L.box((0.04, 0.004, 0.05), (PX + 0.1, PY - 0.1, z + 0.08), "cream", bevel=0.0, rot=(0, 0, 20)))
# snow globes
for i, gx in enumerate((0.7, 0.86)):
    P(L.cyl(0.075, 0.05, (gx, -0.1 + i * 0.14, z + 0.025), "wood", verts=10, bevel=0.0))
    P(L.sphere(0.08, (gx, -0.1 + i * 0.14, z + 0.12), "glass", seg=8, rings=6))
    P(L.cyl(0.04, 0.06, (gx, -0.1 + i * 0.14, z + 0.08), ("rust", "teal")[i], verts=6, r2=0.0, bevel=0.0))

# a SALE sticker on the left upright
sf = L.frame_from((X0 + 0.035, YF - 0.003, 1.15), (1, 0, 0), (0, 0, 1))
P(L.prism([L.circle2d(0, 0, 0.035, 10)], sf, 0.003, "hazard_yellow"))

B.finish(ID, parts,
         sockets=[("use", (0, -0.8, 0), (0, 1))],     # customer faces the shelf (+Y)
         figure=(-1.45, 0.4, 0), az=28, el=24,
         views=[("front", (0, 0, 0.95), 0, 8, 6.0)],
         game_target=(0, 0, 0.9))
