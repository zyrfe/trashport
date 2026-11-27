# Bootstrap generator for assets/blend/props/jukebox.blend.
# WARNING: re-running this script OVERWRITES jukebox.blend and any manual edits
# made to it in Blender. The .blend is the source of truth; this script is kept
# for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_jukebox.py
#
# 1 x 1 tile, about 1.6 m tall, glowing. A "planet" jukebox: a rounded rust
# and cream cabinet with a porthole showing a record on its turntable, a ring
# of amber bulbs round the porthole, glowing teal tubes up the front corners,
# a lit speaker grille, a row of selection buttons, and on top the port's
# ringed planet with a neon ring. socket.use stands in front, facing it.

import math
import os
import sys

from mathutils import Matrix, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "jukebox"
parts = B.start()
B.materials()
P = parts.append
L.M("vinyl", "#1C1C22", 0.3, 0.0)
L.M("grille_glow", "#FFB347", 0.4, 0.0, emit=1.2)

W, D = 0.7, 0.46
YF = -D / 2
BODY_Z0, BODY_Z1 = 0.1, 1.12

# ---------------------------------------------------------------- base and body
P(L.box((W + 0.04, D + 0.04, 0.1), (0, 0, 0.05), "dark_metal", bevel=0.025, seg=1))
P(L.box((W, D, BODY_Z1 - BODY_Z0), (0, 0, (BODY_Z0 + BODY_Z1) / 2), "rust", bevel=0.08, seg=3))
# cream front fascia band and side trims
P(L.box((W - 0.12, 0.03, 0.5), (0, YF - 0.002, 0.8), "cream", bevel=0.02, seg=1))
# glowing teal tubes up the front corners
for sx in (-1, 1):
    P(L.cyl(0.025, BODY_Z1 - BODY_Z0 - 0.12, (sx * (W / 2 - 0.035), YF - 0.01, (BODY_Z0 + BODY_Z1) / 2), "teal_glow",
            verts=8, bevel=0.0))
# speaker grille: dark slats over glowing bars
P(L.box((W - 0.16, 0.02, 0.3), (0, YF - 0.002, 0.33), "board_dark", bevel=0.01, seg=1))
for i in range(6):
    P(L.box((W - 0.22, 0.012, 0.022), (0, YF - 0.013, 0.215 + i * 0.045), "grille_glow" if i % 2 == 0 else "steel",
            bevel=0.0))
# selection buttons and a coin slot under the porthole
for i in range(8):
    x = -0.21 + i * 0.06
    P(L.box((0.045, 0.02, 0.03), (x, YF - 0.022, 0.585), ("cream", "neon_red")[i % 4 == 2], bevel=0.006, seg=1))
P(L.box((0.4, 0.008, 0.04), (0, YF - 0.018, 0.635), "paper", bevel=0.0))
ttl = L.frame_from((0, YF - 0.0225, 0.635), (1, 0, 0), (0, 0, 1))
P(ML.flat([[(x - 0.035, -0.006), (x + 0.035, -0.006), (x + 0.035, 0.006), (x - 0.035, 0.006)] for x in (-0.14, -0.05, 0.04, 0.13)],
          ttl, "board_dark", name="titles"))
P(L.box((0.04, 0.02, 0.06), (0.27, YF - 0.012, 0.52), "dark_metal", bevel=0.006, seg=1))
P(L.box((0.008, 0.006, 0.035), (0.27, YF - 0.023, 0.52), "amber_light", bevel=0.0))

# ---------------------------------------------------------------- porthole with a record
PZ = 0.86
PR = 0.2
PY = YF - 0.017               # front face of the cream fascia
P(L.cyl(PR + 0.01, 0.02, (0, PY - 0.01, PZ), "board_dark", verts=24, rot=(90, 0, 0), bevel=0.0))
P(L.torus(PR + 0.02, 0.03, (0, PY - 0.025, PZ), (90, 0, 0), "steel", seg=24, sides=6))
P(L.cyl(0.17, 0.008, (0, PY - 0.03, PZ - 0.01), "vinyl", verts=20, rot=(80, 0, 0), bevel=0.0))
P(L.cyl(0.08, 0.004, (0, PY - 0.034, PZ - 0.01), "vinyl", verts=12, rot=(80, 0, 0), bevel=0.0))
P(L.cyl(0.06, 0.003, (0, PY - 0.037, PZ - 0.01), "neon_red", verts=12, rot=(80, 0, 0), bevel=0.0))
# tone arm
P(L.tube([(0.15, PY - 0.04, PZ + 0.1), (0.1, PY - 0.045, PZ + 0.02), (0.05, PY - 0.045, PZ - 0.01)], 0.008, "steel", sides=4))
P(ML.flat([L.circle2d(0, 0, PR, 20)], L.frame_from((0, PY - 0.052, PZ), (1, 0, 0), (0, 0, 1)), "glass", name="porthole_glass"))
# ring of amber bulbs round the porthole
for k in range(14):
    a = 2 * math.pi * k / 14
    P(L.sphere(0.018, (0.27 * math.cos(a), PY - 0.01, PZ + 0.27 * math.sin(a)), "amber_light", seg=6, rings=4))

# ---------------------------------------------------------------- ringed planet on top, with a neon ring
TZ = BODY_Z1 + 0.22
P(L.cyl(0.06, 0.08, (0, 0, BODY_Z1 + 0.02), "dark_metal", verts=10, bevel=0.0))
P(L.sphere(0.2, (0, 0, TZ), "cream", seg=16, rings=10))
# the planet's bands
for dz in (0.06, -0.07):
    P(L.torus(math.sqrt(max(0.0, 0.2 ** 2 - dz ** 2)) + 0.002, 0.012, (0, 0, TZ + dz), (0, 0, 0), "rust", seg=16, sides=4))
ring = L.torus(0.32, 0.022, (0, 0, 0), (0, 0, 0), "neon_red_glow", seg=28, sides=6)
ring.data.transform(Matrix.Translation((0, 0, TZ)) @ Matrix.Rotation(math.radians(-20), 4, "Y")
                    @ Matrix.Rotation(math.radians(14), 4, "X"))
P(ring)

# ---------------------------------------------------------------- wear: a scuff, a sticker, a drink ring on top
P(ML.flat([[(-0.3, 0.12), (-0.18, 0.12), (-0.21, 0.17), (-0.29, 0.19)]],
          L.frame_from((0, YF - 0.0005, 0), (1, 0, 0), (0, 0, 1)), "rust_stain", name="scuff"))
P(L.box((0.07, 0.004, 0.07), (-0.25, YF - 0.016, 0.66), "hazard_yellow", bevel=0.0, rot=(0, 15, 0)))
P(L.prism(L.arc_quads(0.22, 0.08, 0.04, 0.04, 0.032, 0.032, 0, 360, 10),
          L.frame_from((0, 0, BODY_Z1 + 0.0008), (1, 0, 0), (0, 1, 0)), 0.001, "rust_stain"))

B.finish(ID, parts,
         sockets=[("use", (0, -0.8, 0), (0, 1))],     # customer faces the jukebox (+Y)
         figure=(-0.8, 0.3, 0), az=30, el=22,
         views=[("front", (0, 0, 0.8), 0, 8, 4.0)],
         game_target=(0, 0, 0.8))
