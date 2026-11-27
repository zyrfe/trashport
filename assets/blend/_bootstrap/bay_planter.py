# Bootstrap generator for assets/blend/props/planter.blend.
# WARNING: re-running this script OVERWRITES planter.blend and any manual edits
# made to it in Blender. The .blend is the source of truth; this script is kept
# for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_planter.py
#
# 1 x 1 tile, about 1.4 m tall. Decor. A dented rust-orange drum used as a pot,
# and in it something bulbous and slightly alarming: a fat spotted bulb with
# fleshy leaves flopping over the rim, a toothy pod head on a curling neck
# that has clearly been fed something it should not have, an eye on a stalk
# keeping watch, and a DO NOT FEED stake that has been nibbled.

import math
import os
import random
import sys

from mathutils import Matrix, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "planter"
parts = B.start()
B.materials()
P = parts.append
rnd = random.Random(21)

PR = 0.3          # pot radius
PH = 0.5          # pot height

# ---------------------------------------------------------------- dented drum pot
pot = L.lathe([(0.0, 0.0), (PR - 0.02, 0.0), (PR, 0.03), (PR, PH - 0.03), (PR + 0.015, PH - 0.01), (PR + 0.015, PH),
               (PR - 0.03, PH), (PR - 0.03, PH - 0.06), (0.0, PH - 0.06)], (0, 0, 0), "rust", verts=20)


def dent(v, c, r, d):
    """Push vertices near point c inward by up to d."""
    dist = (Vector((v.x, v.y, v.z)) - c).length
    if dist >= r:
        return v
    k = (1 - dist / r) ** 2 * d
    n = Vector((v.x, v.y, 0)).normalized() if (v.x or v.y) else Vector((0, 0, 0))
    return v - n * k


dents = [(Vector((0.21, -0.21, 0.32)), 0.16, 0.05), (Vector((-0.28, -0.08, 0.15)), 0.12, 0.035)]
for c, r, d in dents:
    L.deform(pot, lambda v, c=c, r=r, d=d: dent(v, c, r, d))
P(pot)
# drum ribs, a hazard band and a bolted teal patch
for z in (0.17, 0.34):
    P(L.torus(PR + 0.004, 0.012, (0, 0, z), (0, 0, 0), "rust_stain", seg=20, sides=4))
L.deform(parts[-1], lambda v: dent(v, dents[0][0], dents[0][1], dents[0][2]))
L.deform(parts[-2], lambda v: dent(v, dents[0][0], dents[0][1], dents[0][2]))
P(L.cyl(PR + 0.004, 0.05, (0, 0, 0.045), "dark_metal", verts=20, bevel=0.0))
patch_c = Vector((-0.2, -0.22, 0.25))
a = math.atan2(patch_c.y, patch_c.x)
n = Vector((math.cos(a), math.sin(a), 0))
u = Vector((-math.sin(a), math.cos(a), 0))
pf = (n * (PR + 0.002) + Vector((0, 0, 0.25)), u, Vector((0, 0, 1)))
P(L.prism([[(-0.08, -0.07), (0.08, -0.07), (0.08, 0.07), (-0.08, 0.07)]], pf, 0.008, "teal"))
P(B.bolts((pf[0] + n * 0.008, u, pf[2]), [(-0.06, -0.05), (0.06, -0.05), (-0.06, 0.05), (0.06, 0.05)], r=0.009, depth=0.005))
# rust streaks
P(L.prism([[(0.02, 0.48), (0.05, 0.48), (0.045, 0.36), (0.03, 0.33)]], (Vector((0, -PR + 0.004, 0)), Vector((1, 0, 0)), Vector((0, 0, 1))),
          0.004, "rust_stain"))
# soil and pebbles
P(L.cyl(PR - 0.035, 0.02, (0, 0, PH - 0.05), "soil", verts=16, bevel=0.0))
for i in range(6):
    a = rnd.uniform(0, 2 * math.pi)
    rr = rnd.uniform(0.17, 0.24)
    P(L.sphere(0.025, (rr * math.cos(a), rr * math.sin(a), PH - 0.035), "concrete", seg=5, rings=4, scale=(1.2, 1, 0.6)))

# ---------------------------------------------------------------- the bulb
BZ = 0.78
bulb = L.sphere(0.3, (0, 0.03, BZ), "plant_green", seg=16, rings=12, scale=(1.0, 0.95, 0.85))
P(bulb)
# a few pale thorns
for i in range(10):
    a = math.radians(i * 36 + rnd.uniform(-12, 12))
    el = math.radians(rnd.uniform(-10, 45))
    d = Vector((math.cos(a) * math.cos(el), math.sin(a) * math.cos(el) * 0.95, math.sin(el) * 0.85)).normalized()
    c = Vector((0, 0.03, BZ)) + Vector((d.x * 0.3, d.y * 0.285, d.z * 0.255))
    th = L.cyl(0.022, 0.08, (0, 0, 0.03), "cream", verts=5, r2=0.0, bevel=0.0)
    th.data.transform(Matrix.Translation(c) @ Vector((0, 0, 1)).rotation_difference(d).to_matrix().to_4x4())
    P(th)
# purple spots pressed into the surface
for i in range(9):
    a = rnd.uniform(-math.pi, math.pi * 0.4)
    el = rnd.uniform(-0.3, 0.8)
    d = Vector((math.cos(a) * math.cos(el), math.sin(a) * math.cos(el) * 0.95, math.sin(el) * 0.85))
    c = Vector((0, 0.03, BZ)) + d * 0.29
    r = rnd.uniform(0.03, 0.055)
    spot = L.sphere(r, (0, 0, 0), "plant_spot", seg=7, rings=4, scale=(1, 1, 0.35))
    spot.data.transform(Matrix.Translation(c) @ Vector((0, 0, 1)).rotation_difference(d).to_matrix().to_4x4())
    P(spot)
# a squat collar at the bottom of the bulb
P(L.cyl(0.18, 0.08, (0, 0.03, BZ - 0.26), "plant_dark", verts=14, r2=0.22, bevel=0.0))

# fleshy leaves flopping over the rim
for k, ang in enumerate((-60, 30, 120, 200, 260)):
    a = math.radians(ang)
    d = Vector((math.cos(a), math.sin(a), 0))
    root = Vector((0, 0.03, BZ - 0.2)) + d * 0.14
    mid = root + d * 0.17 + Vector((0, 0, 0.02))
    tip = root + d * 0.28 + Vector((0, 0, -0.18 - 0.05 * (k % 2)))
    for (p0, p1, w) in ((root, mid, 0.07), (mid, tip, 0.055)):
        seg_c = (p0 + p1) / 2
        ln = (p1 - p0).length
        leaf = L.sphere(0.5, (0, 0, 0), "plant_dark" if k % 2 else "plant_green", seg=8, rings=5, scale=(ln, w * 2, 0.04))
        rot = Vector((1, 0, 0)).rotation_difference((p1 - p0).normalized()).to_matrix().to_4x4()
        leaf.data.transform(Matrix.Translation(seg_c) @ rot)
        P(leaf)

# ---------------------------------------------------------------- neck and the toothy pod head
neck = [(0.02, 0.05, BZ + 0.2), (0.06, 0.04, BZ + 0.36), (0.02, 0.0, BZ + 0.48), (-0.08, -0.03, BZ + 0.53)]
P(L.tube(neck, 0.05, "plant_dark", sides=8))
HC = Vector((-0.12, -0.08, BZ + 0.5))      # head centre
HEAD_TF = Matrix.Translation(HC) @ Matrix.Rotation(math.radians(-25), 4, "Z") @ Matrix.Rotation(math.radians(-15), 4, "X")
# upper and lower jaws: two domes, the mouth gaping toward the front (-Y)
up = L.lathe([(0.0, 0.16), (0.08, 0.15), (0.14, 0.09), (0.16, 0.0)], (0, 0, 0), "plant_purple", verts=14, cap=True)
up.data.transform(HEAD_TF @ Matrix.Rotation(math.radians(-22), 4, "X"))
P(up)
lo = L.lathe([(0.0, -0.13), (0.07, -0.12), (0.13, -0.07), (0.15, 0.0)], (0, 0, 0), "plant_purple", verts=14, cap=True)
lo.data.transform(HEAD_TF @ Matrix.Rotation(math.radians(22), 4, "X"))
P(lo)
# dark gullet
gul = L.sphere(0.11, (0, 0, 0), "plant_mouth", seg=10, rings=6, scale=(1.0, 0.6, 0.55))
gul.data.transform(HEAD_TF @ Matrix.Translation((0, -0.04, 0)))
P(gul)
# cream teeth round both lips
for sgn in (1, -1):
    for i in range(7):
        t = math.radians(-70 + i * 23.3)
        # rim of the jaw in head space: rotate the rim circle by the jaw angle
        rim = Matrix.Rotation(math.radians(-sgn * 22), 4, "X") @ Vector((0.155 * math.sin(t), -0.155 * math.cos(t), 0))
        tooth = L.cyl(0.018, 0.06, (0, 0, 0), "cream", verts=5, r2=0.0, bevel=0.0, rot=(180 if sgn > 0 else 0, 0, 0))
        tooth.data.transform(HEAD_TF @ Matrix.Translation(rim) @ Matrix.Translation((0, 0, -0.02 * sgn)))
        P(tooth)
# a frayed red ticket stub hanging out of its mouth
P(L.box((0.05, 0.11, 0.004), (0, 0, 0), "neon_red", bevel=0.0))
parts[-1].data.transform(HEAD_TF @ Matrix.Translation((0.03, -0.17, -0.03)) @ Matrix.Rotation(math.radians(-35), 4, "X"))
# little leaf frills behind the head
for s in (-1, 1):
    fr = L.sphere(0.5, (0, 0, 0), "plant_green", seg=6, rings=4, scale=(0.14, 0.06, 0.02))
    fr.data.transform(HEAD_TF @ Matrix.Translation((s * 0.12, 0.12, 0.08)) @ Matrix.Rotation(math.radians(s * 40), 4, "Y"))
    P(fr)

# ---------------------------------------------------------------- an eye on a stalk, watching the customers
stalk = [(0.18, 0.08, BZ + 0.15), (0.24, 0.02, BZ + 0.3), (0.22, -0.06, BZ + 0.44)]
P(L.tube(stalk, 0.018, "plant_green", sides=6))
EC = Vector((0.22, -0.09, BZ + 0.47))
P(L.sphere(0.06, tuple(EC), "cream", seg=10, rings=7))
P(L.sphere(0.03, tuple(EC + Vector((-0.01, -0.045, 0.0))), "hazard_yellow", seg=8, rings=5, scale=(1, 0.5, 1)))
P(L.sphere(0.015, tuple(EC + Vector((-0.012, -0.06, 0.0))), "rubber", seg=6, rings=4, scale=(1, 0.5, 1.3)))
P(L.torus(0.052, 0.012, tuple(EC + Vector((0, -0.01, 0.025))), (70, 0, 0), "plant_dark", seg=10, sides=4))  # heavy lid

# a couple of baby buds
for (bx, by, r) in ((-0.2, 0.12, 0.06), (0.17, 0.17, 0.045)):
    P(L.sphere(r, (bx, by, PH - 0.03 + r * 0.8), "plant_green", seg=8, rings=5))
    P(L.sphere(r * 0.35, (bx, by - r * 0.6, PH - 0.03 + r * 1.2), "plant_spot", seg=5, rings=4))

# ---------------------------------------------------------------- the nibbled DO NOT FEED stake
SX, SY = 0.16, -0.25
P(L.box((0.025, 0.012, 0.22), (SX, SY, PH + 0.04), "wood", bevel=0.0, rot=(0, -6, 0)))
P(L.prism([[(-0.1, -0.05), (0.1, -0.05), (0.1, 0.03), (0.06, 0.05), (0.04, 0.035), (0.02, 0.05), (-0.1, 0.05)]],
          L.frame_from((SX + 0.01, SY - 0.007, PH + 0.11), (1, 0, 0), (0, 0, 1)), -0.01, "cream"))
P(B.text("DO NOT", 0.03, L.frame_from((SX + 0.01, SY - 0.0075, PH + 0.125), (1, 0, 0), (0, 0, 1)), 0.002, "neon_red",
         name="dnf1"))
P(B.text("FEED", 0.03, L.frame_from((SX + 0.01, SY - 0.0075, PH + 0.09), (1, 0, 0), (0, 0, 1)), 0.002, "neon_red",
         name="dnf2"))

B.finish(ID, parts,
         figure=(-0.85, 0.4, 0), az=30, el=24,
         views=[("front", (0, 0, 0.8), 0, 10, 4.0)],
         game_target=(0, 0, 0.6))
