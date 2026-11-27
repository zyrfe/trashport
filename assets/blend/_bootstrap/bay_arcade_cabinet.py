# Bootstrap generator for assets/blend/props/arcade_cabinet.blend.
# WARNING: re-running this script OVERWRITES arcade_cabinet.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_arcade_cabinet.py
#
# 1 x 1 tile, about 1.85 m tall. A chunky upright game cabinet for the made-up
# game GLORP!: purple body with teal and yellow side stripes, a glowing marquee,
# a glowing screen showing a little ship among blobs, and a control panel with
# three joysticks at three heights and a big slap button, for players with
# however many hands. A coin door with glowing slots, a sticky can on the
# panel. socket.use stands in front, facing the screen.

import math
import os
import sys

from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "arcade_cabinet"
parts = B.start()
B.materials()
P = parts.append
L.M("cab_purple", "#6A3C8C", 0.55, 0.05)
L.M("screen_dark", "#1E2C4A", 0.3, 0.0, emit=0.5)
L.M("marquee_glow", "#FFD36B", 0.4, 0.0, emit=1.6)
L.M("blob_glow", "#D98BFF", 0.4, 0.0, emit=3.0)
L.M("score_glow", "#FFB347", 0.4, 0.0, emit=3.0)
L.M("slot_glow", "#FF8A3D", 0.4, 0.0, emit=2.5)

HW = 0.34       # half width
# side profile (y, z): front is -Y
PROF = [(0.3, 0.0), (-0.3, 0.0), (-0.3, 0.76), (-0.44, 0.84), (-0.44, 0.94), (-0.27, 1.0), (-0.22, 1.47),
        (-0.33, 1.52), (-0.33, 1.84), (0.3, 1.84)]

# ---------------------------------------------------------------- body
side = L.frame_from((-HW, 0, 0), (0, 1, 0), (0, 0, 1))      # normal +X
P(L.prism([PROF], side, 2 * HW, "cab_purple", name="body", bevel=0.02, seg=1))
# black T-molding look: thin dark strips proud of each side along the profile edge
for sx in (-1, 1):
    fr = L.frame_from((sx * (HW + 0.001), 0, 0), (0, 1, 0) if sx > 0 else (0, -1, 0), (0, 0, 1))
    mx = 1 if sx > 0 else -1
    # zig-zag stripes, teal and yellow
    teal = [[(mx * y, z) for (y, z) in poly] for poly in
            [[(0.28, 0.2), (0.28, 0.42), (-0.1, 1.2), (-0.2, 1.2), (-0.2, 1.0)],
             [(0.28, 1.25), (0.28, 1.4), (0.05, 1.7), (-0.1, 1.7)]]]
    yel = [[(mx * y, z) for (y, z) in poly] for poly in
           [[(0.28, 0.5), (0.28, 0.62), (-0.05, 1.3), (-0.14, 1.3)]]]
    P(ML.flat(teal, fr, "teal", name="stripe"))
    P(ML.flat(yel, (fr[0] + Vector((sx * 0.001, 0, 0)), fr[1], fr[2]), "hazard_yellow", name="stripe"))

# ---------------------------------------------------------------- coin door and kick
P(L.box((0.3, 0.02, 0.34), (0, -0.305, 0.38), "dark_metal", bevel=0.01, seg=1))
for x in (-0.06, 0.06):
    P(L.box((0.05, 0.012, 0.09), (x, -0.32, 0.45), "steel", bevel=0.004, seg=1))
    P(L.box((0.01, 0.008, 0.05), (x, -0.327, 0.45), "slot_glow", bevel=0.0))
    P(L.box((0.04, 0.012, 0.03), (x, -0.32, 0.33), "neon_red", bevel=0.004, seg=1))
P(L.box(((2 * HW) - 0.04, 0.02, 0.06), (0, -0.305, 0.04), "rubber", bevel=0.0))
# scuffs on the kick
P(ML.flat([[(-0.3, 0.07), (-0.18, 0.07), (-0.2, 0.12), (-0.28, 0.14)], [(0.15, 0.07), (0.26, 0.07), (0.22, 0.1)]],
          L.frame_from((0, -0.3011, 0), (1, 0, 0), (0, 0, 1)), "grime", name="scuff"))

# ---------------------------------------------------------------- control panel
a = math.atan2(1.0 - 0.94, -0.27 + 0.44)          # slope of the panel top
v = Vector((0, math.cos(a), math.sin(a)))
cp = L.frame_from((0, -0.355, 0.97 + 0.002), (1, 0, 0), v)
P(ML.flat([[(-0.31, -0.07), (0.31, -0.07), (0.31, 0.07), (-0.31, 0.07)]], cp, "board_dark", name="panel"))
n = Vector((1, 0, 0)).cross(v)
base = Vector((0, -0.355, 0.972))
# three joysticks at three heights, for long, medium and short limbs
for x, h, m in ((-0.21, 0.22, "neon_red"), (0.0, 0.1, "teal"), (0.21, 0.05, "hazard_yellow")):
    p0 = base + Vector((x, 0, 0)) + n * 0.005
    P(L.cyl(0.03, 0.012, tuple(p0), "dark_metal", verts=8, bevel=0.0))
    P(L.tube([p0, p0 + n * h + Vector((0, -0.02, 0))], 0.008, "steel", sides=4))
    P(L.sphere(0.032 if h > 0.06 else 0.028, tuple(p0 + n * (h + 0.02) + Vector((0, -0.02, 0))), m, seg=8, rings=6))
# buttons, and the big slap button
for i, (x, y) in enumerate(((-0.12, -0.03), (-0.08, 0.02), (0.08, -0.03), (0.12, 0.02))):
    P(L.cyl(0.016, 0.012, tuple(base + Vector((x, 0, 0)) + v * y + n * 0.006), ("neon_red", "cream", "teal", "cream")[i],
            verts=8, bevel=0.0, rot=(math.degrees(a), 0, 0)))
P(L.cyl(0.045, 0.02, tuple(base + Vector((0.3, 0, 0)) + v * 0.0 + n * 0.01), "neon_red", verts=12, bevel=0.006, seg=1,
        rot=(math.degrees(a), 0, 0)))
# a sticky can left on the panel
ML_can = ML.can((-0.28, -0.4, 0.95), rot=(0, 0, 20), body="teal", band="cream", crush=0.85, r=0.03, h=0.1)
P(ML_can)

# ---------------------------------------------------------------- screen
b = math.atan2(1.47 - 1.0, -0.22 + 0.27)
sv = Vector((0, math.cos(b), math.sin(b)))
sc0 = Vector((0, (-0.27 + -0.22) / 2, (1.0 + 1.47) / 2))
bz = L.frame_from(tuple(sc0 + Vector((0, -0.001, 0))), (1, 0, 0), sv)
P(ML.flat([[(-0.3, -0.23), (0.3, -0.23), (0.3, 0.23), (-0.3, 0.23)]], bz, "board_dark", name="bezel"))
sf = L.frame_from(tuple(sc0 + Vector((0, -0.003, 0))), (1, 0, 0), sv)
P(ML.flat([[(-0.24, -0.18), (0.24, -0.18), (0.24, 0.19), (-0.24, 0.19)]], sf, "screen_dark", name="screen"))
spr = L.frame_from(tuple(sc0 + Vector((0, -0.0045, 0))), (1, 0, 0), sv)
P(ML.flat([[(-0.03, -0.14), (0.03, -0.14), (0.0, -0.09)], [(-0.004, -0.08), (0.004, -0.08), (0.004, -0.04), (-0.004, -0.04)]],
          spr, "teal_glow", name="ship"))
P(ML.flat([L.circle2d(x, y, 0.028, 8) for (x, y) in ((-0.14, 0.08), (-0.04, 0.1), (0.07, 0.07), (0.16, 0.11), (0.02, 0.0))],
          spr, "blob_glow", name="blobs"))
P(ML.flat([[(-0.2, 0.15), (-0.05, 0.15), (-0.05, 0.17), (-0.2, 0.17)], [(0.1, 0.15), (0.2, 0.15), (0.2, 0.17), (0.1, 0.17)]],
          spr, "score_glow", name="score"))
P(ML.flat([L.circle2d(x, y, 0.005, 4) for (x, y) in ((-0.2, -0.05), (0.18, -0.1), (0.12, 0.02), (-0.1, -0.12), (0.2, 0.04))],
          spr, "cream_glow", name="stars"))
# tape over a crack in the bezel
P(L.box((0.12, 0.004, 0.025), tuple(sc0 + Vector((0.25, -0.004, 0.18))), "tape", bevel=0.0, rot=(0, 40, 0)))

# ---------------------------------------------------------------- marquee
mq = L.frame_from((0, -0.3315, 1.68), (1, 0, 0), (0, 0, 1))
P(ML.flat([[(-0.31, -0.13), (0.31, -0.13), (0.31, 0.13), (-0.31, 0.13)]], mq, "marquee_glow", name="marquee"))
P(B.text("GLORP!", 0.15, L.frame_from((0, -0.3325, 1.67), (1, 0, 0), (0, 0, 1)), 0.004, "cab_purple", name="glorp"))
# a speaker grille under the marquee
P(L.box((0.5, 0.02, 0.035), (0, -0.315, 1.5), "board_dark", bevel=0.006, seg=1, rot=(-20, 0, 0)))

B.finish(ID, parts,
         sockets=[("use", (0, -0.8, 0), (0, 1))],     # player faces the screen (+Y)
         figure=(-0.85, 0.3, 0), az=30, el=22,
         views=[("front", (0, 0, 1.1), 0, 8, 4.5)],
         game_target=(0, 0, 0.9))
