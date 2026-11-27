# Bootstrap generator for assets/blend/props/service_counter.blend.
# WARNING: re-running this script OVERWRITES service_counter.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_service_counter.py
#
# 2 x 1 tiles (x = -1..1, y = -0.5..0.5). A chunky shop or diner counter, top
# at 0.95 m: a teal body with the port's planet logo, a till with a glowing
# customer display, a tip jar, a little price board, and a hinged flap with a
# swing gate at the right-hand end. Customers stand in front (-Y), staff behind.

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "service_counter"
parts = B.start()
B.materials()
P = parts.append

TOP = 0.95             # counter top surface
YF, YB = -0.40, 0.36   # body front / back faces
XL, XR = -0.97, 0.56   # main body ends (the flap section runs XR..0.97)
XF = 0.97

# ---------------------------------------------------------------- body
# plinth / kick plate
P(L.box((XR - XL - 0.04, YB - YF - 0.06, 0.1), ((XL + XR) / 2, (YF + YB) / 2 + 0.01, 0.05), "dark_metal", bevel=0.015, seg=1))
# front panel (solid, customer side)
P(L.box((XR - XL, 0.12, TOP - 0.1 - 0.05), ((XL + XR) / 2, YF + 0.06, 0.1 + (TOP - 0.15) / 2), "teal", bevel=0.03, seg=2))
# left end panel, full depth
P(L.box((0.08, YB - YF, TOP - 0.15), (XL + 0.04, (YF + YB) / 2, 0.1 + (TOP - 0.15) / 2), "teal", bevel=0.025, seg=2))
# right divider next to the gate
P(L.box((0.06, YB - YF, TOP - 0.15), (XR - 0.03, (YF + YB) / 2, 0.1 + (TOP - 0.15) / 2), "teal", bevel=0.02, seg=1))
# cream band under the top
P(L.box((XR - XL + 0.01, YB - YF + 0.01, 0.1), ((XL + XR) / 2, (YF + YB) / 2, TOP - 0.1), "cream", bevel=0.02, seg=1))
# counter top: sand slab with a dark rubber nosing on the customer edge
P(L.box((XR - XL + 0.04, YB - YF + 0.1, 0.05), ((XL + XR) / 2 - 0.005, (YF + YB) / 2 - 0.03, TOP - 0.025), "sand_panel", bevel=0.018, seg=2))
P(L.box((XR - XL + 0.04, 0.04, 0.06), ((XL + XR) / 2 - 0.005, YF - 0.06, TOP - 0.03), "rubber", bevel=0.015, seg=1))

# front decoration: planet logo, three cream racing stripes, a bolted rust patch
front = L.frame_from((-0.56, YF - 0.001, 0.5), (1, 0, 0), (0, 0, 1))
parts += L.planet_logo(front, 0.13, "cream", "cream", depth=0.006, tilt=-16, name="logo", gap_mat="teal")
stripes = L.frame_from((0.0, YF - 0.001, 0.0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(-0.18 + i * 0.15, 0.22), (-0.09 + i * 0.15, 0.22), (0.02 + i * 0.15, 0.74), (-0.07 + i * 0.15, 0.74)]
           for i in range(3)], stripes, 0.006, "cream"))
P(L.box((0.26, 0.012, 0.22), (0.36, YF - 0.006, 0.36), "rust", bevel=0.004, seg=1, rot=(0, 4, 0)))
P(B.bolts(L.frame_from((0, YF - 0.012, 0), (1, 0, 0), (0, 0, 1)),
          [(0.26, 0.27), (0.46, 0.28), (0.25, 0.45), (0.45, 0.46)], r=0.011, depth=0.008))
# grime and rust bloom near the floor, a scuff on the nosing
P(L.prism([[(XL + 0.02, 0.1), (XL + 0.25, 0.1), (XL + 0.2, 0.15), (XL + 0.1, 0.2), (XL + 0.02, 0.22)],
           [(0.1, 0.1), (0.3, 0.1), (0.25, 0.14), (0.15, 0.15)],
           [(-0.1, 0.8), (0.05, 0.8), (0.02, 0.83), (-0.08, 0.84)]], stripes, 0.004, "rust_stain"))
# left end: the logo again, small
endf = L.frame_from((XL - 0.001, -0.02, 0.52), (0, -1, 0), (0, 0, 1))
parts += L.planet_logo(endf, 0.08, "cream", "cream", depth=0.005, tilt=-16, name="logo_end", gap_mat="teal")

# ---------------------------------------------------------------- flap and swing gate (right end)
FX0, FX1 = XR + 0.01, XF
FC = (FX0 + FX1) / 2
# hinged flap: a separate hazard-yellow lid, a hair lower, with chunky hinges
P(L.box((FX1 - FX0, YB - YF + 0.1, 0.045), (FC, (YF + YB) / 2 - 0.03, TOP - 0.03), "hazard_yellow", bevel=0.015, seg=1))
for y in (YF + 0.05, YB - 0.08):
    P(L.cyl(0.02, 0.1, (XR + 0.005, y, TOP - 0.01), "steel", verts=8, rot=(90, 0, 0), bevel=0.0))
    P(L.box((0.12, 0.08, 0.008), (XR + 0.03, y, TOP + 0.001), "steel", bevel=0.0))
# finger pull on the flap's front edge
P(L.box((0.12, 0.03, 0.03), (FC, YF - 0.085, TOP - 0.04), "dark_metal", bevel=0.01, seg=1))
# hazard stripes on the flap top
fl = L.frame_from((FC + 0.02, (YF + YB) / 2 - 0.03, TOP - 0.007), (1, 0, 0), (0, 1, 0))
P(L.prism([[(-0.18, y), (0.16, y + 0.2), (0.16, y + 0.28), (-0.18, y + 0.08)] for y in (-0.38, -0.12, 0.14)],
          fl, 0.004, "rubber"))
# swing gate under the flap: a panel standing proud of the floor with a gap all round
GX0, GX1 = FX0 + 0.01, FX1 - 0.1
GC = (GX0 + GX1) / 2
P(L.box((GX1 - GX0, 0.05, 0.6), (GC, YF + 0.04, 0.22 + 0.3), "rust", bevel=0.02, seg=1))
P(L.box((GX1 - GX0 - 0.06, 0.012, 0.14), (GC, YF + 0.01, 0.64), "cream", bevel=0.004, seg=1))
gate = L.frame_from((GC, YF + 0.003, 0.64), (1, 0, 0), (0, 0, 1))
P(L.text_mesh("STAFF", 0.05, gate, 0.003, "dark_metal", name="staff_txt"))
P(L.box((GX1 - GX0 - 0.06, 0.012, 0.03), (GC, YF + 0.01, 0.36), "hazard_yellow", bevel=0.0))
for z in (0.32, 0.72):
    P(L.cyl(0.016, 0.07, (GX0 + 0.005, YF + 0.04, z), "steel", verts=8, bevel=0.0))
P(L.box((0.05, 0.03, 0.02), (GX1 + 0.01, YF + 0.02, 0.62), "steel", bevel=0.0))   # latch
# chunky end posts the flap rests on and the gate latches to
for (yc_, dy_) in ((YF + 0.07, 0.14), (YB - 0.07, 0.14)):
    P(L.box((0.09, dy_, TOP - 0.06), (FX1 - 0.045, yc_, (TOP - 0.06) / 2 + 0.0), "teal", bevel=0.02, seg=1))
    P(L.box((0.11, dy_ + 0.02, 0.1), (FX1 - 0.045, yc_, 0.05), "dark_metal", bevel=0.015, seg=1))
P(L.box((0.1, YB - YF - 0.2, 0.06), (FX1 - 0.045, (YF + YB) / 2, TOP - 0.09), "cream", bevel=0.015, seg=1))

# ---------------------------------------------------------------- staff side: open shelves
P(L.box((XR - XL - 0.1, YB - YF - 0.16, 0.03), ((XL + XR) / 2, (YF + YB) / 2 + 0.06, 0.45), "dark_metal", bevel=0.008, seg=1))
# paper cups stacked, a box of bags, a grubby mug
for i, x in enumerate((-0.8, -0.68)):
    P(L.cyl(0.045, 0.24 - i * 0.06, (x, 0.18, 0.465 + (0.24 - i * 0.06) / 2), "paper", verts=10, r2=0.052, bevel=0.0))
P(L.box((0.3, 0.24, 0.2), (-0.32, 0.17, 0.465 + 0.1), "sand_panel", bevel=0.015, seg=1, rot=(0, 0, 6)))
P(L.box((0.31, 0.02, 0.05), (-0.32, 0.05, 0.6), "neon_red", bevel=0.005, seg=1, rot=(0, 0, 6)))
P(L.box((0.34, 0.26, 0.16), (0.2, 0.16, 0.12 + 0.08), "rust", bevel=0.015, seg=1, rot=(0, 0, -4)))
P(L.cyl(0.035, 0.08, (0.05, 0.2, 0.505), "cream", verts=10, bevel=0.0))

# ---------------------------------------------------------------- till (centre)
TX, TY = 0.0, 0.02
P(L.box((0.5, 0.4, 0.12), (TX, TY, TOP + 0.06), "cream", bevel=0.03, seg=2))          # cash drawer base
P(L.box((0.44, 0.012, 0.05), (TX, TY - 0.2, TOP + 0.06), "dark_metal", bevel=0.0))    # drawer seam
P(L.box((0.12, 0.02, 0.024), (TX, TY - 0.208, TOP + 0.06), "steel", bevel=0.006, seg=1))
P(L.box((0.46, 0.32, 0.1), (TX, TY + 0.02, TOP + 0.165), "rust", bevel=0.03, seg=1))   # housing
# sloped key deck facing the staff (+Y)
P(L.box((0.42, 0.2, 0.06), (TX, TY + 0.06, TOP + 0.235), "cream", bevel=0.02, seg=1, rot=(-18, 0, 0)))
s18, c18 = math.sin(math.radians(18)), math.cos(math.radians(18))
kd_n = L.frame_from((TX, TY + 0.06 + 0.031 * s18, TOP + 0.235 + 0.031 * c18), (1, 0, 0), (0, c18, -s18))
kmats = {}
for ix in range(5):
    for iy in range(3):
        m = "neon_red" if (ix == 4 and iy == 0) else ("teal" if ix == 4 else "dark_metal")
        kmats.setdefault(m, []).append(L.circle2d(-0.14 + ix * 0.07, -0.055 + iy * 0.055, 0.021, 4, rot=45))
for m, polys in kmats.items():
    P(L.prism(polys, kd_n, 0.012, m))
# pop-up display on a stalk: glowing price toward the customer (-Y) and the staff (+Y)
DY = TY - 0.09
P(L.cyl(0.018, 0.12, (TX, DY, TOP + 0.26), "dark_metal", verts=8, bevel=0.0))
P(L.box((0.3, 0.07, 0.12), (TX, DY, TOP + 0.36), "dark_metal", bevel=0.02, seg=1))
for sgn in (-1, 1):
    dsp = L.frame_from((TX, DY + sgn * 0.0355, TOP + 0.36), (-sgn, 0, 0), (0, 0, 1))
    P(L.prism([[(-0.12, -0.04), (0.12, -0.04), (0.12, 0.04), (-0.12, 0.04)]], dsp, 0.003, "screen_green"))
# receipt curling out of the side
P(L.tube([(TX - 0.2, TY - 0.05, TOP + 0.09), (TX - 0.23, TY - 0.06, TOP + 0.06), (TX - 0.24, TY - 0.09, TOP + 0.02),
          (TX - 0.22, TY - 0.13, TOP + 0.005)], 0.012, "paper", sides=4))
# a service bell, slightly dented
P(L.cyl(0.05, 0.012, (-0.32, -0.25, TOP + 0.006), "dark_metal", verts=12, bevel=0.0))
P(L.lathe([(0.045, 0.0), (0.043, 0.02), (0.03, 0.045), (0.0, 0.052)], (-0.32, -0.25, TOP + 0.012), "steel", verts=12))
P(L.cyl(0.008, 0.02, (-0.32, -0.25, TOP + 0.07), "steel", verts=6, bevel=0.0))

# ---------------------------------------------------------------- tip jar
JX, JY = 0.36, -0.22
P(L.lathe([(0.0, 0.0), (0.075, 0.0), (0.08, 0.02), (0.08, 0.15), (0.065, 0.17), (0.068, 0.19)], (JX, JY, TOP),
          "glass", verts=14, cap=False))
P(L.lathe([(0.0, 0.004), (0.072, 0.004), (0.074, 0.05), (0.0, 0.05)], (JX, JY, TOP), "coin", verts=10))
for (dx, dy, dz, rx) in ((0.02, 0.01, 0.06, 30), (-0.03, -0.02, 0.058, -20), (0.0, 0.03, 0.064, 60)):
    P(L.cyl(0.02, 0.004, (JX + dx, JY + dy, TOP + dz), "coin", verts=8, rot=(rx, 0, 0), bevel=0.0))
# a crumpled note poking out the top
P(L.box((0.05, 0.012, 0.08), (JX + 0.02, JY, TOP + 0.18), "plant_green", bevel=0.0, rot=(10, 12, 20)))
# paper label: TIPS
P(L.box((0.13, 0.008, 0.06), (JX, JY - 0.084, TOP + 0.1), "paper", bevel=0.0, rot=(0, 0, 0)))
P(L.text_mesh("TIPS", 0.045, L.frame_from((JX, JY - 0.089, TOP + 0.1), (1, 0, 0), (0, 0, 1)), 0.002, "neon_red",
              name="tips_txt"))

# ---------------------------------------------------------------- price board (left), an easel on the counter
BX, BY = -0.7, -0.05
tilt = 14
ct, st = math.cos(math.radians(tilt)), math.sin(math.radians(tilt))
P(L.box((0.44, 0.03, 0.32), (BX, BY, TOP + 0.2), "wood", bevel=0.012, seg=1, rot=(-tilt, 0, 0)))
bd = L.frame_from((BX, BY - 0.016 * ct, TOP + 0.2 - 0.016 * st), (1, 0, 0), (0, st, ct))
P(L.prism([[(-0.19, -0.13), (0.19, -0.13), (0.19, 0.13), (-0.19, 0.13)]], bd, 0.004, "board_dark"))
bd2 = L.frame_from((BX, BY - 0.021 * ct, TOP + 0.2 - 0.021 * st), (1, 0, 0), (0, st, ct))
P(L.text_mesh("MENU", 0.07, L.frame_from((BX, BY - 0.022 * ct, TOP + 0.2 + 0.085 * ct - 0.022 * st), (1, 0, 0), (0, st, ct)),
              0.002, "cream", name="menu_txt"))
lines = []
for i in range(3):
    yy = 0.02 - i * 0.045
    lines.append([(-0.16, yy - 0.008), (0.03 - i * 0.03, yy - 0.008), (0.03 - i * 0.03, yy + 0.008), (-0.16, yy + 0.008)])
P(ML.flat(lines, bd2, "cream"))
P(ML.flat([L.circle2d(0.12, 0.02 - i * 0.045, 0.012, 6) for i in range(3)], bd2, "hazard_yellow"))
# back leg of the easel
P(L.box((0.04, 0.02, 0.3), (BX, BY + 0.1, TOP + 0.14), "wood_dark", bevel=0.006, seg=1, rot=(22, 0, 0)))

# ---------------------------------------------------------------- wear on the top: ring stains, a sticker, tape
topf = L.frame_from((0, 0, TOP + 0.0008), (1, 0, 0), (0, 1, 0))
L.M("sand_stain", "#BCA47C", 0.8, 0.0)
P(L.prism([B.blob(-0.42, 0.18, 0.06, seed=1), B.blob(0.3, 0.12, 0.05, seed=2)], topf, 0.001, "sand_stain"))
P(L.prism(L.arc_quads(0.18, -0.3, 0.045, 0.045, 0.036, 0.036, 0, 360, 10), topf, 0.0012, "rust_stain"))
P(L.box((0.22, 0.05, 0.004), (-0.2, -0.39, TOP + 0.001), "tape", bevel=0.0, rot=(0, 0, -8)))

B.finish(ID, parts,
         sockets=[("use", (0, -0.8, 0), (0, 1)),      # customer faces the counter (+Y)
                  ("staff", (0, 0.8, 0), (0, -1))],   # staff faces the counter (-Y)
         figure=(-1.45, 0.55, 0), az=32, el=30,
         views=[("front", (0, 0, 0.7), 0, 12, 5.5), ("back", (0, 0, 0.7), 160, 35, 5.5)],
         game_target=(0, 0, 0.5))
