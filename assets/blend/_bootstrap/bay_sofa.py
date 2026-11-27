# Bootstrap generator for assets/blend/props/sofa.blend.
# WARNING: re-running this script OVERWRITES sofa.blend and any manual edits
# made to it in Blender. The .blend is the source of truth; this script is kept
# for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_sofa.py
#
# 2 x 1 tiles (x = -1..1, y = -0.5..0.5), about 0.9 m tall. A worn lounge
# sofa: chunky teal upholstery on stubby legs, two seat cushions (the left one
# patched with a mustard square, the right one sagging), a split arm with a
# spring poking out, tape on the other arm, a lost coin and a wrapper down the
# crack. socket.seat_1 and seat_2 face out from the backrest; socket.use is in
# front, facing the sofa.

import math
import os
import sys

from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "sofa"
parts = B.start()
B.materials()
P = parts.append

W = 1.9            # overall width
YF, YB = -0.44, 0.44
SEAT = 0.46        # top of the seat cushions
ARM_H = 0.64
BACK_H = 0.9

# ---------------------------------------------------------------- legs and base
for x in (-0.86, 0.86):
    for y in (YF + 0.08, YB - 0.08):
        P(L.cyl(0.045, 0.1, (x, y, 0.05), "wood_dark", verts=8, r2=0.035, rot=(180, 0, 0), bevel=0.0))
P(L.box((W - 0.04, YB - YF - 0.04, 0.16), (0, 0.0, 0.1 + 0.08), "fabric_teal_dark", bevel=0.04, seg=2))
# seat platform under the cushions
P(L.box((W - 0.36, YB - YF - 0.18, 0.1), (0, -0.04, 0.3), "fabric_teal_dark", bevel=0.03, seg=1))

# ---------------------------------------------------------------- arms
for sx in (-1, 1):
    ax = sx * (W / 2 - 0.1)
    P(L.box((0.2, YB - YF, ARM_H - 0.12), (ax, 0.0, 0.12 + (ARM_H - 0.12) / 2), "fabric_teal", bevel=0.07, seg=3))
    # rolled arm top
    P(L.cyl(0.11, YB - YF - 0.04, (ax, 0.0, ARM_H - 0.04), "fabric_teal", verts=14, rot=(90, 0, 0), bevel=0.03, seg=2))

# ---------------------------------------------------------------- back
P(L.box((W - 0.2, 0.2, BACK_H - 0.2), (0, YB - 0.12, 0.2 + (BACK_H - 0.2) / 2), "fabric_teal", bevel=0.07, seg=3,
        rot=(-6, 0, 0)))
# two back cushions, the right one a slumped rust-orange replacement
for k, x in enumerate((-0.42, 0.42)):
    rx = -14 if k == 0 else -22
    P(L.box((0.8, 0.17, 0.4), (x, YB - 0.28 + 0.02 * k, SEAT + 0.2 - 0.03 * k), ("fabric_teal", "fabric_rust")[k], bevel=0.07, seg=3,
            rot=(rx, 0, 4 * (k * 2 - 1))))

# ---------------------------------------------------------------- seat cushions
for k, x in enumerate((-0.42, 0.42)):
    sag = 0.0 if k == 0 else 0.03
    cus = L.box((0.82, 0.66, 0.17), (x, -0.1, SEAT - 0.085 - sag), "fabric_teal", bevel=0.07, seg=3)
    if k == 1:
        # the right cushion sags in the middle
        L.deform(cus, lambda v, x=x: v - Vector((0, 0, 0.04 * max(0.0, 1 - ((v.x - x) / 0.4) ** 2)
                                                    * max(0.0, 1 - ((v.y + 0.1) / 0.33) ** 2)
                                                    * (1 if v.z > SEAT - 0.1 else 0))))
    P(cus)
# the mustard patch on the left cushion, with cream tack stitches
pf = L.frame_from((-0.5, -0.16, SEAT + 0.0015), (math.cos(0.15), math.sin(0.15), 0), (-math.sin(0.15), math.cos(0.15), 0))
P(L.prism([[(-0.15, -0.13), (0.15, -0.13), (0.15, 0.13), (-0.15, 0.13)]], pf, 0.006, "fabric_patch"))
stitches = []
for i in range(6):
    t = -0.11 + i * 0.044
    for y0 in (-0.13, 0.13):      # dashes across the top and bottom edges
        stitches.append([(t - 0.005, y0 - 0.014), (t + 0.005, y0 - 0.014), (t + 0.005, y0 + 0.014), (t - 0.005, y0 + 0.014)])
    for x0 in (-0.15, 0.15):      # and across the side edges
        tt = t * 0.9
        stitches.append([(x0 - 0.014, tt - 0.005), (x0 + 0.014, tt - 0.005), (x0 + 0.014, tt + 0.005), (x0 - 0.014, tt + 0.005)])
P(ML.flat(stitches, (pf[0] + Vector((0, 0, 0.0065)), pf[1], pf[2]), "cream", name="stitches"))
# a split on the left arm with stuffing and a spring poking out
LA = -(W / 2 - 0.1)
P(L.sphere(0.06, (LA + 0.02, -0.2, ARM_H + 0.05), "paper", seg=8, rings=5, scale=(1.1, 1.3, 0.6)))
spring = [(LA + 0.02 + 0.025 * math.cos(t * 1.6), -0.22 + 0.025 * math.sin(t * 1.6), ARM_H + 0.06 + 0.012 * t)
          for t in range(14)]
P(L.tube(spring, 0.006, "steel", sides=4))
# grey tape across the right arm
RA = W / 2 - 0.1
P(L.box((0.24, 0.07, 0.006), (RA, -0.15, ARM_H + 0.068), "tape", bevel=0.0, rot=(0, 0, 30)))
P(L.box((0.24, 0.07, 0.006), (RA, -0.15, ARM_H + 0.072), "tape", bevel=0.0, rot=(0, 0, -30)))
# a lost coin and a snack wrapper down the crack between the seat cushions
P(L.cyl(0.03, 0.006, (0.02, -0.3, SEAT - 0.01), "coin", verts=10, rot=(70, 0, 10), bevel=0.0))
P(ML.wrapper((-0.02, 0.08, SEAT - 0.02), (0.14, 0.1), "neon_red", rot_z=70, seed=3, mat2="cream", normal=(0.4, 0, 1)))
# grime where heads rest, and a stain on the right cushion
P(L.prism([B.blob(-0.42, 0.0, 0.14, seed=16, wob=0.3, n=10), B.blob(0.45, 0.02, 0.12, seed=17, wob=0.3, n=10)],
          L.frame_from((0, YB - 0.012, BACK_H - 0.16), (1, 0, 0), (0, 0.1, 0.995)), 0.004, "fabric_teal_dark"))
P(L.prism([B.blob(0.36, -0.2, 0.08, seed=18, wob=0.35)], L.frame_from((0, 0, SEAT - 0.028), (1, 0, 0), (0, 1, 0)), 0.004,
          "fabric_teal_dark"))
# a little cream maker's badge on the front of the base
P(L.box((0.16, 0.01, 0.05), (0, YF + 0.015, 0.18), "cream", bevel=0.0))

B.finish(ID, parts,
         sockets=[("seat_1", (-0.42, -0.05, SEAT), (0, -1)),     # seated, facing out (-Y)
                  ("seat_2", (0.42, -0.05, SEAT), (0, -1)),
                  ("use", (0, -0.8, 0), (0, 1))],                # standing in front, facing the sofa
         figure=(-1.4, 0.45, 0), az=30, el=28,
         views=[("front", (0, 0, 0.5), 0, 12, 4.5)],
         game_target=(0, 0, 0.4))
