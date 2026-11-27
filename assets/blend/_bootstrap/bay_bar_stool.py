# Bootstrap generator for assets/blend/props/bar_stool.blend.
# WARNING: re-running this script OVERWRITES bar_stool.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_bar_stool.py
#
# 1 x 1 tile, small: a tall bolted counter stool for the noodle bar, seat at
# 0.74 m, red cushion in a chrome band with a strip of tape, chrome post, foot
# ring and a bolted floor plate. socket.seat_1 sits on it facing its front
# (-Y); turn the stool so its front points at the counter.

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import props_lib as L  # noqa: E402

ID = "bar_stool"
parts = B.start()
B.materials()
P = parts.append

SEAT = 0.74

P(L.cyl(0.17, 0.03, (0, 0, 0.015), "dark_metal", verts=14, bevel=0.01, seg=1))
P(B.bolts(L.frame_from((0, 0, 0.03), (1, 0, 0), (0, 1, 0)),
          [(0.12 * math.cos(math.radians(a)), 0.12 * math.sin(math.radians(a))) for a in (30, 150, 270)], r=0.016, depth=0.012))
P(L.cyl(0.06, 0.08, (0, 0, 0.07), "dark_metal", verts=10, r2=0.04, bevel=0.0))
P(L.cyl(0.035, SEAT - 0.17, (0, 0, 0.1 + (SEAT - 0.17) / 2), "steel", verts=10, bevel=0.0))
# foot ring on three spokes
P(L.torus(0.19, 0.014, (0, 0, 0.32), (0, 0, 0), "steel", seg=16, sides=5))
for a in (90, 210, 330):
    r = math.radians(a)
    P(L.tube([(0, 0, 0.32), (0.19 * math.cos(r), 0.19 * math.sin(r), 0.32)], 0.011, "steel", sides=4))
# seat: a flared bracket, chrome band, fat red cushion
P(L.cyl(0.12, 0.05, (0, 0, SEAT - 0.1), "dark_metal", verts=12, r2=0.05, bevel=0.0, rot=(180, 0, 0)))
P(L.cyl(0.215, 0.05, (0, 0, SEAT - 0.065), "steel", verts=18, bevel=0.0))
P(L.cyl(0.21, 0.075, (0, 0, SEAT - 0.0375), "neon_red", verts=18, bevel=0.03, seg=2))
P(L.box((0.3, 0.06, 0.004), (0.02, -0.02, SEAT + 0.001), "tape", bevel=0.0, rot=(0, 0, 35)))
# a scuff of rust at the foot of the post
P(L.cyl(0.037, 0.05, (0, 0, 0.13), "rust_stain", verts=10, bevel=0.0))

B.finish(ID, parts,
         sockets=[("seat_1", (0, 0, SEAT), (0, -1))],     # seated, facing the stool's front (-Y)
         figure=(-0.7, 0.4, 0), az=30, el=26,
         game_target=(0, 0, 0.4))
