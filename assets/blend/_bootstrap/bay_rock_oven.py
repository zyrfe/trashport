# Bootstrap generator for assets/blend/props/rock_oven.blend.
# WARNING: re-running this script OVERWRITES rock_oven.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_rock_oven.py
#
# 2 x 1 tiles (x = -1..1, y = -0.5..0.5), about 1.9 m to the flue cap. A squat
# lumpy dome oven of genuine space rock on a steel stand: a glowing arched
# mouth with a Meteor Pizza baking on the rock slab, glowing cracks where the
# meteorite is still hot, a dented flue, a temperature dial on the dome, a
# pizza peel resting across the stand, a bin of fuel rocks underneath and a
# GENUINE SPACE ROCK plate. The cook stands in front (-Y) facing it.

import math
import os
import random
import sys

from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "rock_oven"
parts = B.start()
B.materials()
P = parts.append
L.M("rock", "#A08E7E", 0.92, 0.0)
L.M("rock_dark", "#5E5250", 0.9, 0.05)
L.M("smoke", "#8E8884", 0.95, 0.0)
L.M("rock_hot", "#FF6A2A", 0.5, 0.0, emit=3.0)
L.M("mouth_glow", "#FFA040", 0.5, 0.0, emit=2.4)
L.M("soot", "#2A2422", 0.95, 0.0)
L.M("pizza_crust", "#E0A24E", 0.7, 0.0)
L.M("pizza_sauce", "#C8402A", 0.6, 0.0)
L.M("pizza_cheese", "#F6D36A", 0.5, 0.0)

ST = 0.72                  # stand top
HZ = ST + 0.1              # hearth top (dome floor)
DX, DY = -0.2, 0.06        # dome centre (the right end of the stand is a work shelf)
DRX, DRY, DH = 0.7, 0.4, 0.64     # dome radii and height
MW, MH = 0.44, 0.3         # mouth width and height
MY = -0.465                # front face of the mouth arch
MB = -0.38                 # back of the mouth tunnel, where the glow is

# ---------------------------------------------------------------- steel stand
for x in (-0.9, 0.9):
    for y in (-0.38, 0.38):
        P(L.box((0.05, 0.05, ST - 0.04), (x, y, (ST - 0.04) / 2), "dark_metal", bevel=0.01, seg=1))
        P(L.cyl(0.04, 0.02, (x, y, 0.01), "rubber", verts=8, bevel=0.0))
P(L.box((1.88, 0.84, 0.05), (0, 0, ST - 0.025), "steel", bevel=0.012, seg=1))
P(L.box((1.86, 0.03, 0.08), (0, -0.42, ST - 0.07), "hazard_yellow", bevel=0.008, seg=1))
P(L.box((1.82, 0.78, 0.03), (0, 0.0, 0.2), "dark_metal", bevel=0.008, seg=1))     # under shelf
for y in (-0.38, 0.38):
    P(L.box((1.8, 0.03, 0.03), (0, y, 0.2), "dark_metal", bevel=0.005, seg=1))
# a dented tub of fuel rocks under the stand, one still glowing
P(L.box((0.6, 0.46, 0.26), (-0.45, 0.02, 0.35), "rust", bevel=0.03, seg=1, taper=(1.06, 1.06)))
P(L.box((0.56, 0.42, 0.02), (-0.45, 0.02, 0.47), "rock_dark", bevel=0.0))
rnd = random.Random(3)
for i in range(7):
    x = -0.45 + rnd.uniform(-0.22, 0.22)
    y = 0.02 + rnd.uniform(-0.15, 0.15)
    r = rnd.uniform(0.05, 0.08)
    P(L.sphere(r, (x, y, 0.49 + r * 0.4), "rock_hot" if i == 2 else ("rock" if i % 2 else "rock_dark"), seg=6, rings=4,
               scale=(1.0, 0.85, 0.7), rot=(rnd.uniform(0, 40), 0, rnd.uniform(0, 180))))
# a stack of pizza boxes on the shelf
for i in range(4):
    P(L.box((0.42, 0.42, 0.045), (0.42 + 0.01 * (i % 2), 0.0, 0.24 + i * 0.047), "cream" if i != 2 else "sand_panel",
            bevel=0.006, seg=1, rot=(0, 0, 3 * (i % 3) - 3)))
P(L.box((0.12, 0.003, 0.025), (0.42, -0.212, 0.335), "neon_red", bevel=0.0))

# ---------------------------------------------------------------- hearth slab and the dome
P(L.box((1.5, 0.86, 0.1), (-0.2, -0.0, ST + 0.05), "rock_dark", bevel=0.025, seg=1))
P(L.box((MW + 0.2, 0.1, 0.02), (DX, MY + 0.05, HZ + 0.0), "rock", bevel=0.008, seg=1))     # landing lip
prof = []
for i in range(8):
    t = math.radians(i * 90 / 7)
    prof.append((math.cos(t), math.sin(t)))
prof[-1] = (0.0, 1.0)
dome = L.lathe([(r, z) for (r, z) in prof], (0, 0, 0), "rock", verts=22)


def lumpy(v):
    n = (math.sin(v.x * 9.1 + v.y * 3.3) * 0.5 + math.sin(v.y * 11.7 - v.z * 5.1) * 0.35
         + math.sin(v.z * 13.3 + v.x * 4.7) * 0.3)
    k = 1.0 + 0.045 * n * (0.3 + v.z)       # flat at the base so it sits on the hearth
    return Vector((DX + v.x * DRX * k, DY + v.y * DRY * k, HZ - 0.01 + v.z * DH * (1.0 + 0.03 * n)))


L.deform(dome, lumpy)
P(dome)
# embedded meteorite chunks bulging out of the dome, some hot
rnd = random.Random(11)
for i in range(14):
    az = rnd.uniform(0, 2 * math.pi)
    el = rnd.uniform(0.15, 1.2)
    if abs(math.degrees(az) - 270) < 30 and el < 0.7:
        continue              # keep the mouth clear
    x = DX + math.cos(el) * math.cos(az) * DRX
    y = DY + math.cos(el) * math.sin(az) * DRY
    z = HZ + math.sin(el) * DH
    r = rnd.uniform(0.06, 0.11)
    if y + r > 0.49:
        continue              # stay inside the footprint
    P(L.sphere(r, (x, y, z), "rock_dark" if i % 3 else "rock", seg=6, rings=4, scale=(1.0, 0.8, 0.7),
               rot=(rnd.uniform(-30, 30), rnd.uniform(-30, 30), math.degrees(az))))
# glowing cracks on the front of the dome where the rock is still hot
def crack_on_dome(pts, mat="rock_hot", r=0.011):
    out = []
    for (az, el) in pts:
        a, e = math.radians(az), math.radians(el)
        out.append((DX + math.cos(e) * math.cos(a) * DRX * 1.03, DY + math.cos(e) * math.sin(a) * DRY * 1.07, HZ + math.sin(e) * DH * 1.02))
    return L.tube(out, r, mat, sides=4)


P(crack_on_dome([(232, 30), (240, 42), (236, 52), (246, 62)]))
P(crack_on_dome([(302, 34), (296, 44), (306, 55)]))
P(crack_on_dome([(200, 22), (190, 30), (194, 40)]))

# ---------------------------------------------------------------- the mouth: stone arch, glow and the pizza
HS = MH - MW / 2 * 0.6      # where the arch springs
T = 0.08                    # arch ring thickness


def ring_pt(r_add, a):
    return (DX + (MW / 2 + r_add) * math.cos(a), HS + (MW / 2 * 0.6 + r_add) * math.sin(a))


# the arch: a ring of rock segments and two jambs, open in the middle, so the
# glow sits recessed at the back of a short tunnel
mf = L.frame_from((0, MB, HZ), (1, 0, 0), (0, 0, 1))             # extrudes toward -Y
segs = []
N = 7
for i in range(N):
    a0, a1 = math.radians(i * 180 / N), math.radians((i + 1) * 180 / N)
    segs.append([ring_pt(0, a0), ring_pt(T, a0), ring_pt(T, a1), ring_pt(0, a1)])
segs.append([(DX + MW / 2, 0.0), (DX + MW / 2 + T, 0.0), (DX + MW / 2 + T, HS), (DX + MW / 2, HS)])
segs.append([(DX - MW / 2 - T, 0.0), (DX - MW / 2, 0.0), (DX - MW / 2, HS), (DX - MW / 2 - T, HS)])
P(L.prism(segs, mf, MB - MY, "rock"))
# darker keystones proud of the ring
for i in range(N):
    a = math.radians((i + 0.5) * 180 / N)
    cx, cz = ring_pt(T / 2, a)
    P(L.box((0.06, 0.03, T * 0.8), (cx, MY - 0.008, HZ + cz), "rock_dark", bevel=0.008, seg=1,
            rot=(0, -math.degrees(a) + 90, 0)))
# glow at the back of the tunnel, soot on its roof, flames at the corners
inner = [(DX - MW / 2, 0.0), (DX + MW / 2, 0.0)] + [ring_pt(0, math.radians(i * 180 / N)) for i in range(N + 1)]
P(ML.flat([inner], L.frame_from((0, MB - 0.001, HZ), (1, 0, 0), (0, 0, 1)), "mouth_glow", name="mouth"))
P(L.box((MW, MB - MY, 0.01), (DX, (MB + MY) / 2, HZ + 0.001), "soot", bevel=0.0))
fl = L.frame_from((0, MB - 0.003, HZ), (1, 0, 0), (0, 0, 1))
P(ML.flat([[(DX - 0.2, 0.02), (DX - 0.12, 0.02), (DX - 0.13, 0.12), (DX - 0.16, 0.21), (DX - 0.17, 0.11), (DX - 0.21, 0.15)],
           [(DX + 0.11, 0.02), (DX + 0.2, 0.02), (DX + 0.2, 0.14), (DX + 0.17, 0.1), (DX + 0.15, 0.23), (DX + 0.12, 0.1)]],
          fl, "neon_red_glow", name="flames"))
# the rock slab with a Meteor Pizza on it, half slid out of the mouth
PY = MB - 0.015
P(L.box((0.26, 0.16, 0.025), (DX, PY, HZ + 0.0125), "rock_dark", bevel=0.006, seg=1))
PZ = HZ + 0.034
P(L.cyl(0.1, 0.02, (DX, PY, PZ), "pizza_crust", verts=14, bevel=0.006, seg=1))
P(L.cyl(0.083, 0.006, (DX, PY, PZ + 0.01), "pizza_sauce", verts=14, bevel=0.0))
P(L.prism([B.blob(DX, PY, 0.072, n=10, seed=61, wob=0.2)], L.frame_from((0, 0, PZ + 0.013), (1, 0, 0), (0, 1, 0)), 0.004,
          "pizza_cheese"))
# meteor toppings: little charred rocks and a glowing one in the middle
for i, (x, y) in enumerate(((-0.045, 0.015), (0.04, 0.035), (0.05, -0.03), (-0.03, -0.045), (0.0, 0.0))):
    P(L.sphere(0.017, (DX + x, PY + y, PZ + 0.022), "rock_hot" if i == 4 else "rock_dark", seg=6, rings=4, scale=(1, 1, 0.7)))

# ---------------------------------------------------------------- temperature dial and the plate
DZ = HZ + 0.46
dn = Vector((0, -0.62, 0.78)).normalized()       # roughly the dome normal up there
dc = Vector((DX + 0.34, DY - DRY * 0.7, DZ))
P(L.cyl(0.08, 0.04, tuple(dc), "steel", verts=14, rot=(52, 0, 0), bevel=0.006, seg=1))
P(L.cyl(0.065, 0.006, tuple(dc + dn * 0.022), "cream", verts=14, rot=(52, 0, 0), bevel=0.0))
up = Vector((0, 0.78, 0.62))
df = L.frame_from(tuple(dc + dn * 0.026), (1, 0, 0), tuple(up))
P(L.prism(L.arc_quads(0, 0, 0.058, 0.058, 0.045, 0.045, 140, 220, 4), df, 0.002, "neon_red"))
P(L.prism([[(-0.006, -0.004), (0.006, 0.004), (-0.05, 0.03)]], df, 0.003, "board_dark"))
# GENUINE SPACE ROCK plate on the stand front
P(L.box((0.62, 0.015, 0.08), (0.5, -0.437, ST - 0.07), "sign_blue", bevel=0.006, seg=1))
P(B.text("GENUINE SPACE ROCK", 0.038, L.frame_from((0.5, -0.445, ST - 0.07), (1, 0, 0), (0, 0, 1)), 0.003, "cream",
         name="plate_txt"))

# ---------------------------------------------------------------- flue
FX, FY = DX - 0.12, DY + 0.08
P(L.cyl(0.11, 0.08, (FX, FY, HZ + DH - 0.02), "dark_metal", verts=12, bevel=0.01, seg=1))
P(L.tube([(FX, FY, HZ + DH), (FX, FY, HZ + DH + 0.28), (FX + 0.04, FY + 0.03, HZ + DH + 0.38),
          (FX + 0.04, FY + 0.03, HZ + DH + 0.48)], 0.075, "steel", sides=10))
P(L.cyl(0.08, 0.03, (FX, FY, HZ + DH + 0.22), "rust", verts=10, bevel=0.0))
P(L.cyl(0.13, 0.05, (FX + 0.04, FY + 0.03, HZ + DH + 0.52), "dark_metal", verts=10, r2=0.04, bevel=0.0))
for i in range(3):
    P(L.box((0.016, 0.016, 0.05), (FX + 0.04 + 0.07 * math.cos(i * 2.1), FY + 0.03 + 0.07 * math.sin(i * 2.1),
                                   HZ + DH + 0.48), "dark_metal", bevel=0.0))
parts += B.cloud((FX + 0.06, FY + 0.03, HZ + DH + 0.66), 0.08, mat="smoke", seed=2)

# ---------------------------------------------------------------- work shelf at the right end: peel, cutter, flour
PX = 0.77
P(L.box((0.3, 0.3, 0.012), (PX, -0.24, ST + 0.008), "wood", bevel=0.006, seg=1, rot=(0, 0, -4)))
P(L.tube([(PX + 0.01, -0.09, ST + 0.016), (PX + 0.03, 0.42, ST + 0.03)], 0.016, "wood_dark", sides=6))
P(L.cyl(0.04, 0.008, (0.68, 0.24, ST + 0.006), "steel", verts=12, bevel=0.0))
P(L.tube([(0.68, 0.24, ST + 0.015), (0.66, 0.38, ST + 0.025)], 0.012, "neon_red", sides=5))
P(L.prism([B.blob(0.86, 0.12, 0.07, seed=81, wob=0.3)], L.frame_from((0, 0, ST + 0.001), (1, 0, 0), (0, 1, 0)), 0.004,
          "paper"))
# a spare hunk of meteorite, still warm
P(L.sphere(0.09, (0.86, 0.3, ST + 0.06), "rock_dark", seg=7, rings=5, scale=(1.0, 0.8, 0.65), rot=(10, 20, 30)))
P(L.prism([B.blob(0.86, 0.28, 0.03, seed=91, wob=0.3)], L.frame_from((0, 0, ST + 0.117), (1, 0, 0), (0, 1, 0)), 0.003,
          "rock_hot"))

B.finish(ID, parts,
         sockets=[("staff", (0, -0.8, 0), (0, 1))],   # the cook faces the oven (+Y)
         figure=(-1.5, 0.35, 0), az=30, el=30,
         views=[("front", (0, 0, 0.9), 0, 10, 6.0), ("side", (0, 0, 0.9), 70, 20, 6.0)],
         game_target=(0, 0, 0.8))
