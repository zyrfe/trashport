# Bootstrap generator for assets/blend/props/cold_store.blend.
# WARNING: re-running this script OVERWRITES cold_store.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_cold_store.py
#
# 2 x 1 tiles (x = -1..1, y = -0.5..0.5), about 2.15 m tall. A tall
# double-door kitchen fridge: dented steel doors with long bar handles, frost
# creeping round a dodgy seal that hangs loose at one corner, icicles off the
# top edge, a temperature readout that says it is far too warm, fridge
# magnets holding up notes, a cold wisp leaking at the bottom, a compressor on
# top with a box of something dumped on it, and a tentacle sneaking out
# between the doors.

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "cold_store"
parts = B.start()
B.materials()
P = parts.append
L.M("frost", "#E4F3FA", 0.55, 0.0)
L.M("ice", "#BFE6F5", 0.15, 0.0)
L.M("steel_dent", "#8E949C", 0.4, 0.8)
L.M("cold_wisp", "#D8EEF8", 0.9, 0.0)

X0, X1 = -0.96, 0.96
YF, YB = -0.36, 0.45
Z0, Z1 = 0.08, 1.98        # cabinet bottom and top

# ---------------------------------------------------------------- cabinet
for x in (X0 + 0.08, X1 - 0.08):
    for y in (YF + 0.08, YB - 0.08):
        P(L.cyl(0.035, Z0, (x, y, Z0 / 2), "dark_metal", verts=8, bevel=0.0))
P(L.box((X1 - X0, YB - YF, Z1 - Z0), (0, (YF + YB) / 2, (Z0 + Z1) / 2), "steel", bevel=0.03, seg=2))
# kick plate vent grille under the doors
P(L.box((X1 - X0 - 0.04, 0.02, 0.14), (0, YF - 0.005, Z0 + 0.08), "dark_metal", bevel=0.008, seg=1))
kf = L.frame_from((0, YF - 0.016, 0), (1, 0, 0), (0, 0, 1))
P(ML.flat([[(-0.86 + i * 0.09, Z0 + 0.04), (-0.82 + i * 0.09, Z0 + 0.04), (-0.82 + i * 0.09, Z0 + 0.12),
            (-0.86 + i * 0.09, Z0 + 0.12)] for i in range(20)], kf, "rubber", name="vent"))
# top header strip with the readout and a hazard band
HZ = Z1 - 0.12
P(L.box((X1 - X0 + 0.01, 0.04, 0.2), (0, YF - 0.01, HZ), "dark_metal", bevel=0.01, seg=1))
P(L.box((0.26, 0.01, 0.09), (0.0, YF - 0.035, HZ), "board_dark", bevel=0.004, seg=1))
P(B.text("+9", 0.07, L.frame_from((0.0, YF - 0.041, HZ), (1, 0, 0), (0, 0, 1)), 0.002, "neon_red_glow", name="readout"))
P(L.sphere(0.018, (0.2, YF - 0.035, HZ), "neon_red_glow", seg=6, rings=4))
P(L.sphere(0.018, (-0.2, YF - 0.035, HZ), "red_off", seg=6, rings=4))
P(L.hazard_band(L.frame_from((-0.62, YF - 0.031, HZ), (1, 0, 0), (0, 0, 1)), 0.5, 0.06))
P(L.hazard_band(L.frame_from((0.62, YF - 0.031, HZ), (1, 0, 0), (0, 0, 1)), 0.5, 0.06))

# ---------------------------------------------------------------- doors
DZ0, DZ1 = Z0 + 0.17, HZ - 0.11
DZC = (DZ0 + DZ1) / 2
DH = DZ1 - DZ0
DW = 0.93
for k, xc in enumerate((-0.475, 0.475)):
    P(L.box((DW, 0.05, DH), (xc, YF - 0.03, DZC), "steel", bevel=0.02, seg=1))
    # rubber seal round the door edge
    P(L.box((DW + 0.01, 0.02, DH + 0.01), (xc, YF - 0.0, DZC), "rubber", bevel=0.005, seg=1))
# long bar handles by the middle split
for s in (-1, 1):
    x = s * 0.08
    P(L.tube([(x, YF - 0.055, DZC - 0.35), (x, YF - 0.11, DZC - 0.32), (x, YF - 0.11, DZC + 0.32), (x, YF - 0.055, DZC + 0.35)],
             0.018, "dark_metal", sides=6))
# the seal has come away at the bottom left and droops
P(L.tube([(-0.93, YF - 0.06, DZ0 + 0.35), (-0.95, YF - 0.09, DZ0 + 0.2), (-0.9, YF - 0.12, DZ0 + 0.06),
          (-0.75, YF - 0.1, DZ0 + 0.02), (-0.62, YF - 0.06, DZ0 + 0.0)], 0.013, "rubber", sides=5))
# dents: darker steel patches with a lighter rim, and a big kick dent low on the right
dents = L.frame_from((0, YF - 0.0565, 0), (1, 0, 0), (0, 0, 1))
P(ML.flat([B.blob(-0.62, 0.95, 0.09, seed=1, wob=0.3), B.blob(0.55, 0.5, 0.13, seed=2, wob=0.3),
           B.blob(0.35, 1.45, 0.06, seed=3, wob=0.3)], dents, "steel_dent", name="dents"))
# frost creeping out round the top and the middle split
fr = L.frame_from((0, YF - 0.0585, 0), (1, 0, 0), (0, 0, 1))
import random
rnd = random.Random(7)
frost = []
band = [(-0.92, DZ1 + 0.005), (0.92, DZ1 + 0.005)]
n = 24
for i in range(n + 1):
    x = 0.92 - i * 1.84 / n
    band.append((x, DZ1 - 0.035 - (0.05 if i % 2 else 0.015) * rnd.uniform(0.5, 1.3)))
frost.append(band)
# down the middle split, fading out
for side in (-1, 1):
    pts = [(side * 0.002, DZ1), (side * 0.002, DZ1 - 0.55)]
    for i in range(7):
        z = DZ1 - 0.55 + i * 0.55 / 6
        pts.append((side * (0.015 + 0.025 * (i / 6) + (0.012 if i % 2 else 0.0)), z))
    frost.append(pts)
frost.append(B.blob(-0.86, DZ0 + 0.08, 0.06, seed=40, wob=0.3))
P(ML.flat(frost, fr, "frost", name="frost"))
# icicles off the header
for i, x in enumerate((-0.82, -0.66, -0.5, -0.21, 0.12, 0.3, 0.58, 0.79)):
    ln = 0.06 + 0.04 * ((i * 7) % 3)
    P(L.cyl(0.016, ln, (x, YF - 0.075, HZ - 0.105 - ln / 2), "ice", verts=5, r2=0.002, bevel=0.0))
P(L.box((X1 - X0 - 0.02, 0.05, 0.02), (0, YF - 0.05, HZ - 0.1), "dark_metal", bevel=0.005, seg=1))   # drip lip
P(L.box((X1 - X0 - 0.06, 0.054, 0.012), (0, YF - 0.05, HZ - 0.085), "frost", bevel=0.0))

# ---------------------------------------------------------------- magnets, notes and a menu
mag = L.frame_from((0, YF - 0.059, 0), (1, 0, 0), (0, 0, 1))
P(ML.flat([[(-0.78, 1.25), (-0.6, 1.27), (-0.61, 1.48), (-0.79, 1.46)],          # a note
           [(-0.42, 1.0), (-0.24, 1.0), (-0.24, 1.25), (-0.42, 1.25)]], mag, "paper", name="notes"))
P(ML.flat([[(0.24, 1.1), (0.46, 1.08), (0.48, 1.42), (0.26, 1.44)]], mag, "cream", name="menu"))
P(ML.flat([[(0.27, 1.36), (0.45, 1.35), (0.45, 1.39), (0.27, 1.4)], [(0.28, 1.15), (0.44, 1.14), (0.44, 1.16), (0.28, 1.17)],
           [(0.28, 1.2), (0.42, 1.19), (0.42, 1.21), (0.28, 1.22)], [(0.28, 1.25), (0.44, 1.24), (0.44, 1.26), (0.28, 1.27)]],
          L.frame_from((0, YF - 0.0595, 0), (1, 0, 0), (0, 0, 1)), "neon_red", name="menu_lines"))
P(ML.flat([[(-0.75, 1.42), (-0.64, 1.43), (-0.64, 1.44), (-0.75, 1.43)], [(-0.75, 1.36), (-0.65, 1.37), (-0.65, 1.38), (-0.75, 1.37)],
           [(-0.38, 1.18), (-0.28, 1.18), (-0.28, 1.19), (-0.38, 1.19)], [(-0.38, 1.12), (-0.3, 1.12), (-0.3, 1.13), (-0.38, 1.13)]],
          L.frame_from((0, YF - 0.0595, 0), (1, 0, 0), (0, 0, 1)), "board_dark", name="scrawl"))
for (x, z, m) in ((-0.69, 1.45, "neon_red"), (-0.33, 1.24, "teal"), (0.37, 1.42, "hazard_yellow"), (0.7, 1.6, "plant_purple"),
                  (-0.55, 0.62, "teal"), (0.75, 1.0, "neon_red")):
    P(L.cyl(0.03, 0.02, (x, YF - 0.065, z), m, verts=8, rot=(90, 0, 0), bevel=0.0))
# a little ringed-planet magnet
P(L.sphere(0.04, (0.7, YF - 0.075, 1.25), "rust", seg=8, rings=5))
P(L.torus(0.06, 0.008, (0.7, YF - 0.075, 1.25), (70, 0, -18), "cream", seg=10, sides=3))
# KEEP SHUT plate on the left door
P(L.box((0.4, 0.012, 0.09), (-0.5, YF - 0.06, 1.72), "sign_blue", bevel=0.005, seg=1))
P(B.text("KEEP SHUT", 0.05, L.frame_from((-0.5, YF - 0.067, 1.72), (1, 0, 0), (0, 0, 1)), 0.002, "cream", name="shut_txt"))

# ---------------------------------------------------------------- a tentacle sneaking out between the doors
tent = [(0.0, YF - 0.05, 0.86), (0.02, YF - 0.09, 0.84), (0.09, YF - 0.11, 0.78), (0.12, YF - 0.11, 0.7),
        (0.08, YF - 0.11, 0.63), (0.02, YF - 0.11, 0.62), (-0.01, YF - 0.1, 0.66)]
P(L.tube(tent, 0.026, "tentacle", sides=6))
P(L.sphere(0.02, tent[-1], "tentacle", seg=6, rings=4))
for i in range(1, 6):
    p = tent[i]
    P(L.cyl(0.009, 0.01, (p[0] - 0.02, p[1] - 0.02, p[2]), "cream", verts=6, rot=(90, 0, 0), bevel=0.0))

# ---------------------------------------------------------------- cold air leaking out the bottom and a meltwater puddle
parts += B.cloud((0.22, YF - 0.06, DZ0 + 0.05), 0.065, mat="cold_wisp")
parts += B.cloud((-0.55, YF - 0.06, DZ0 + 0.02), 0.05, mat="cold_wisp", seed=1)
P(L.prism([B.blob(0.15, -0.41, 0.07, seed=50, wob=0.3), B.blob(-0.6, -0.43, 0.045, seed=51, wob=0.3)],
          L.frame_from((0, 0, 0.001), (1, 0, 0), (0, 1, 0)), 0.002, "water"))

# ---------------------------------------------------------------- top: compressor, grille and a dumped box
P(L.box((0.8, 0.5, 0.12), (0.4, 0.12, Z1 + 0.06), "dark_metal", bevel=0.015, seg=1))
gr = L.frame_from((0.4, 0.12 - 0.251, Z1 + 0.06), (1, 0, 0), (0, 0, 1))
P(ML.flat([[(-0.36 + i * 0.06, -0.04), (-0.33 + i * 0.06, -0.04), (-0.33 + i * 0.06, 0.04), (-0.36 + i * 0.06, 0.04)]
           for i in range(12)], gr, "rubber", name="grille"))
P(L.cyl(0.11, 0.02, (0.6, 0.12, Z1 + 0.13), "rubber", verts=12, bevel=0.0))
P(L.box((0.2, 0.025, 0.02), (0.6, 0.12, Z1 + 0.145), "steel", bevel=0.0, rot=(0, 0, 30)))
P(ML.flat([B.blob(0.15, 0.12, 0.08, seed=60, wob=0.4)], L.frame_from((0, 0, Z1 + 0.121), (1, 0, 0), (0, 1, 0)), "grime",
          name="dust"))
P(L.box((0.44, 0.36, 0.2), (-0.5, 0.06, Z1 + 0.1), "sand_panel", bevel=0.01, seg=1))
P(L.box((0.45, 0.02, 0.05), (-0.5, -0.12, Z1 + 0.14), "tape", bevel=0.0))
P(B.text("FRAGILE?", 0.05, L.frame_from((-0.5, -0.122, Z1 + 0.07), (1, 0, 0), (0, 0, 1)), 0.002, "neon_red", name="box_txt"))
# a copper pipe from the compressor down the back
P(L.tube([(0.78, 0.3, Z1 + 0.05), (0.85, 0.42, Z1 + 0.02), (0.85, YB + 0.02, Z1 - 0.1), (0.85, YB + 0.02, 0.3)],
         0.012, "rust", sides=5))

B.finish(ID, parts,
         sockets=[],
         figure=(-1.5, 0.35, 0), az=30, el=26,
         views=[("front", (0, 0, 1.1), 0, 8, 6.5)],
         game_target=(0, 0, 1.0))
