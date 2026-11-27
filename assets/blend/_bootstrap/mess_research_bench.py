# Bootstrap generator for assets/blend/props/research_bench.blend.
# WARNING: re-running this script OVERWRITES research_bench.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/mess_research_bench.py
#
# The "Tinkering Bench": 2 x 1 tiles (x = -1..1, y = -0.5..0.5), about 1.6 m
# tall. A heavy teal bench with a wooden top, a vice, a half-dismantled fuel
# pump head, a bubbling flask on a burner, a desk lamp, a pegboard of tools and
# a blueprint behind, a little CRT showing a glowing graph, and a mug.

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "research_bench"
L.new_scene()

L.M("wood", "#A8784E", 0.75, 0.0)
L.M("wood_dark", "#7A5236", 0.8, 0.0)
L.M("pegboard", "#BE9A6C", 0.85, 0.0)
L.M("blueprint", "#3F6FA8", 0.7, 0.0)
L.M("flask_glow", "#8CFF5A", 0.3, 0.0, 2.5)
L.M("graph_glow", "#7CFFB0", 0.3, 0.0, 3.0)
L.M("screen", "#17322E", 0.25, 0.1)
L.M("coffee", "#3B2416", 0.3, 0.0)

parts = []
P = parts.append

TOP_Z = 0.9
TY0, TY1 = -0.44, 0.3          # worktop front / back edge

# ---------------------------------------------------------------- bench frame
P(L.box((1.94, TY1 - TY0, 0.07), (0, (TY0 + TY1) / 2, TOP_Z - 0.035), "wood", bevel=0.02, seg=2))
for x in (-0.9, 0.9):
    for y in (TY0 + 0.06, TY1 - 0.06):
        P(L.box((0.08, 0.08, TOP_Z - 0.07), (x, y, (TOP_Z - 0.07) / 2), "teal", bevel=0.015, seg=1))
        P(L.box((0.11, 0.11, 0.03), (x, y, 0.015), "dark_metal", bevel=0.0))
# apron rail under the top
P(L.box((1.74, 0.04, 0.09), (0, TY0 + 0.06, TOP_Z - 0.115), "teal", bevel=0.012, seg=1))
# lower shelf (left two thirds)
P(L.box((1.12, TY1 - TY0 - 0.12, 0.04), (-0.3, (TY0 + TY1) / 2, 0.2), "dark_metal", bevel=0.01, seg=1))
# drawer pedestal on the right
PX = 0.6
P(L.box((0.5, TY1 - TY0 - 0.1, 0.62), (PX, (TY0 + TY1) / 2 + 0.01, 0.12 + 0.31), "rust", bevel=0.02, seg=2))
for i, z in enumerate((0.25, 0.44, 0.65)):
    h = 0.15 if i < 2 else 0.2
    mat = "cream" if i != 1 else "sand_panel"    # one replacement drawer front
    P(L.box((0.42, 0.02, h), (PX, TY0 + 0.045, z), mat, bevel=0.01, seg=1))
    P(L.box((0.14, 0.03, 0.025), (PX, TY0 + 0.025, z + h / 2 - 0.04), "dark_metal", bevel=0.008, seg=1))
# crate and a coil of cable on the lower shelf
P(L.box((0.34, 0.3, 0.22), (-0.62, -0.1, 0.33), "sand_panel", bevel=0.015, seg=1, rot=(0, 0, 8)))
P(L.box((0.36, 0.02, 0.05), (-0.62 + 0.01, -0.26, 0.38), "rust", bevel=0.006, seg=1, rot=(0, 0, 8)))
for i in range(3):
    P(L.torus(0.12 - 0.012 * i, 0.016, (-0.12, -0.02, 0.24 + 0.03 * i), (0, 0, 0), "rubber", seg=12, sides=4))

# ---------------------------------------------------------------- pegboard and frame
PB_Y = TY1 + 0.04
P(L.box((1.8, 0.03, 0.64), (0, PB_Y, TOP_Z + 0.37), "pegboard", bevel=0.008, seg=1))
for x in (-0.93, 0.93):
    P(L.box((0.06, 0.06, 1.6 - TOP_Z + 0.02), (x, PB_Y + 0.01, (TOP_Z + 1.6) / 2), "teal", bevel=0.012, seg=1))
P(L.box((1.92, 0.08, 0.05), (0, PB_Y + 0.0, 1.6 - 0.025), "teal", bevel=0.012, seg=1))
# peg holes: a grid of dark dots
fr_pb = L.frame_from((0, PB_Y - 0.0155, 0), (1, 0, 0), (0, 0, 1))
dots = []
for ix in range(-8, 9):
    for iz in range(4):
        x = ix * 0.1 + 0.05
        z = TOP_Z + 0.13 + iz * 0.14
        if -0.15 < x < 0.42 and z > TOP_Z + 0.2:
            continue   # behind the blueprint
        dots.append(L.circle2d(x, z, 0.008, 4))
P(ML.flat(dots, fr_pb, "rubber"))
# blueprint pinned up, a little skew
fr_bp = L.frame_from((0.13, PB_Y - 0.017, TOP_Z + 0.42), (math.cos(0.05), 0, math.sin(0.05)), (-math.sin(0.05), 0, math.cos(0.05)))
P(L.prism([[(-0.25, -0.17), (0.25, -0.17), (0.25, 0.17), (-0.25, 0.17)]], fr_bp, 0.002, "blueprint"))
# white sketch on it: a rocket-ish pump with a ring
fr_bp2 = L.frame_from((0.13, PB_Y - 0.0195, TOP_Z + 0.42), (math.cos(0.05), 0, math.sin(0.05)), (-math.sin(0.05), 0, math.cos(0.05)))
sketch = [[(-0.2, -0.12), (-0.19, -0.12), (-0.19, 0.12), (-0.2, 0.12)],
          [(-0.2, -0.12), (0.2, -0.12), (0.2, -0.11), (-0.2, -0.11)]]
sketch += L.arc_quads(0.02, 0.01, 0.1, 0.1, 0.09, 0.09, 0, 360, 14)
sketch += L.arc_quads(0.02, 0.01, 0.17, 0.05, 0.16, 0.042, 0, 360, 14, rot=-15)
sketch.append([(0.12, 0.1), (0.2, 0.1), (0.2, 0.11), (0.12, 0.11)])
P(ML.flat(sketch, fr_bp2, "cream"))
for px in (-0.1, 0.36):
    P(L.cyl(0.01, 0.012, (px, PB_Y - 0.022, TOP_Z + 0.58), "neon_red", verts=6, rot=(90, 0, 0), bevel=0.0))

# tools hanging on pegs (drawn flat in the pegboard frame, a few mm proud)
fr_t = L.frame_from((0, PB_Y - 0.02, 0), (1, 0, 0), (0, 0, 1))
# wrench
wx, wz = -0.75, TOP_Z + 0.36
wrench = [[(wx - 0.015, wz - 0.17), (wx + 0.015, wz - 0.17), (wx + 0.015, wz + 0.1), (wx - 0.015, wz + 0.1)]]
wrench.append([(wx + 0.03 * math.cos(a), wz + 0.13 + 0.035 * math.sin(a)) for a in
               [math.radians(t) for t in range(-60, 241, 30)]] + [(wx - 0.008, wz + 0.15), (wx + 0.008, wz + 0.15)])
P(L.prism(wrench, fr_t, 0.012, "steel"))
# hammer
hx, hz = -0.55, TOP_Z + 0.34
P(L.prism([[(hx - 0.015, hz - 0.17), (hx + 0.015, hz - 0.17), (hx + 0.015, hz + 0.08), (hx - 0.015, hz + 0.08)]],
          fr_t, 0.018, "wood"))
P(L.prism([[(hx - 0.07, hz + 0.08), (hx + 0.06, hz + 0.08), (hx + 0.07, hz + 0.13), (hx - 0.07, hz + 0.13)]],
          fr_t, 0.03, "dark_metal"))
# screwdrivers
for i, (sxx, mat) in enumerate(((-0.36, "hazard_yellow"), (-0.29, "neon_red"))):
    sz = TOP_Z + 0.36
    P(L.prism([[(sxx - 0.018, sz), (sxx + 0.018, sz), (sxx + 0.018, sz + 0.1), (sxx - 0.018, sz + 0.1)]],
              fr_t, 0.03, mat))
    P(L.prism([[(sxx - 0.005, sz - 0.14), (sxx + 0.005, sz - 0.14), (sxx + 0.005, sz), (sxx - 0.005, sz)]],
              fr_t, 0.01, "steel"))
# saw on the right
sx0, sz0 = 0.5, TOP_Z + 0.35
P(L.prism([[(sx0, sz0 - 0.06), (sx0 + 0.32, sz0 - 0.02), (sx0 + 0.32, sz0 + 0.06), (sx0, sz0 + 0.06)]],
          fr_t, 0.004, "steel"))
P(L.prism([[(sx0 - 0.1, sz0 - 0.07), (sx0 + 0.01, sz0 - 0.07), (sx0 + 0.01, sz0 + 0.08), (sx0 - 0.1, sz0 + 0.08)]],
          fr_t, 0.03, "wood_dark"))
# pliers / coil of wire on a peg
P(L.torus(0.06, 0.012, (0.75, PB_Y - 0.035, TOP_Z + 0.55), (90, 0, 0), "rust", seg=12, sides=4))
P(L.torus(0.05, 0.012, (0.75, PB_Y - 0.04, TOP_Z + 0.54), (80, 0, 10), "teal", seg=12, sides=4))

# ---------------------------------------------------------------- vice (front left)
VX, VY = -0.74, TY0 + 0.08
P(L.box((0.16, 0.2, 0.06), (VX, VY + 0.04, TOP_Z + 0.03), "dark_metal", bevel=0.012, seg=1))
P(L.box((0.2, 0.07, 0.11), (VX, VY + 0.1, TOP_Z + 0.1), "hazard_yellow", bevel=0.015, seg=1))   # fixed jaw
P(L.box((0.2, 0.07, 0.11), (VX, VY - 0.02, TOP_Z + 0.1), "hazard_yellow", bevel=0.015, seg=1))  # moving jaw
P(L.box((0.21, 0.02, 0.03), (VX, VY + 0.06, TOP_Z + 0.145), "dark_metal", bevel=0.0))
P(L.cyl(0.015, 0.12, (VX, VY - 0.06, TOP_Z + 0.09), "steel", verts=8, rot=(90, 0, 0), bevel=0.0))
P(L.cyl(0.01, 0.2, (VX, VY - 0.11, TOP_Z + 0.09), "steel", verts=6, rot=(0, 90, 0), bevel=0.0))
for s in (-1, 1):
    P(L.sphere(0.017, (VX + s * 0.1, VY - 0.11, TOP_Z + 0.09), "dark_metal", seg=6, rings=4))
# a bent pipe clamped in it
P(L.tube([(VX - 0.2, VY + 0.04, TOP_Z + 0.12), (VX, VY + 0.04, TOP_Z + 0.12), (VX + 0.14, VY + 0.02, TOP_Z + 0.17),
          (VX + 0.2, VY - 0.02, TOP_Z + 0.26)], 0.022, "steel", sides=6))

# ---------------------------------------------------------------- half-dismantled fuel pump head
FX, FY = -0.3, -0.12
P(L.box((0.3, 0.24, 0.17), (FX, FY, TOP_Z + 0.085), "rust", bevel=0.035, seg=1))
P(L.box((0.24, 0.18, 0.02), (FX, FY, TOP_Z + 0.168), "rubber", bevel=0.0))      # open top, dark inside
P(L.cyl(0.055, 0.12, (FX - 0.04, FY, TOP_Z + 0.16), "teal", verts=12, bevel=0.0))   # motor poking out
P(L.cyl(0.03, 0.02, (FX - 0.04, FY, TOP_Z + 0.23), "steel", verts=8, bevel=0.0))
P(L.tube([(FX + 0.05, FY - 0.03, TOP_Z + 0.16), (FX + 0.08, FY - 0.06, TOP_Z + 0.26), (FX + 0.13, FY - 0.08, TOP_Z + 0.27),
          (FX + 0.17, FY - 0.1, TOP_Z + 0.2)], 0.008, "neon_red", sides=5))
P(L.tube([(FX + 0.06, FY + 0.03, TOP_Z + 0.16), (FX + 0.1, FY + 0.05, TOP_Z + 0.24), (FX + 0.15, FY + 0.07, TOP_Z + 0.21)],
         0.008, "hazard_yellow", sides=5))
# its lid, propped against the pegboard
P(L.box((0.3, 0.03, 0.24), (FX - 0.02, TY1 - 0.06, TOP_Z + 0.12), "rust", bevel=0.02, seg=1, rot=(-16, 0, 4)))
# the gauge, lying face-up next to it
GX, GY = FX + 0.26, FY - 0.17
P(L.cyl(0.085, 0.03, (GX, GY, TOP_Z + 0.015), "dark_metal", verts=14, bevel=0.0))
P(L.cyl(0.068, 0.01, (GX, GY, TOP_Z + 0.03), "cream", verts=16, bevel=0.0))
fr_g = L.frame_from((GX, GY, TOP_Z + 0.035), (1, 0, 0), (0, 1, 0))
P(L.prism([[(-0.008, -0.004), (0.055, 0.03), (0.004, 0.008)]], fr_g, 0.003, "neon_red"))
# loose bolts and a spring
for (bx, by) in ((FX - 0.2, FY - 0.2), (FX - 0.15, FY - 0.24), (FX + 0.1, FY - 0.27)):
    P(L.cyl(0.012, 0.02, (bx, by, TOP_Z + 0.01), "steel", verts=6, bevel=0.0))
spring = [(FX - 0.1 + 0.006 * t, FY - 0.24 + 0.014 * math.cos(t * 1.3), TOP_Z + 0.016 + 0.014 * math.sin(t * 1.3))
          for t in range(0, 16)]
P(L.tube(spring, 0.004, "steel", sides=4))

# ---------------------------------------------------------------- bubbling flask on a burner
KX, KY = 0.2, -0.16
# tripod stand
for a in (90, 210, 330):
    r = math.radians(a)
    P(L.tube([(KX + 0.075 * math.cos(r), KY + 0.075 * math.sin(r), TOP_Z),
              (KX + 0.055 * math.cos(r), KY + 0.055 * math.sin(r), TOP_Z + 0.1)], 0.006, "dark_metal", sides=4))
P(L.torus(0.055, 0.007, (KX, KY, TOP_Z + 0.1), (0, 0, 0), "dark_metal", seg=12, sides=4))
P(L.cyl(0.02, 0.04, (KX, KY, TOP_Z + 0.02), "steel", verts=8, bevel=0.0))
P(L.cyl(0.018, 0.04, (KX, KY, TOP_Z + 0.06), "amber_light", verts=6, r2=0.0, bevel=0.0))
prof = [(0.0, 0.0), (0.07, 0.0), (0.075, 0.012), (0.06, 0.07), (0.028, 0.13), (0.022, 0.19), (0.03, 0.2), (0.022, 0.205)]
P(L.lathe(prof, (KX, KY, TOP_Z + 0.105), "glass", verts=14, cap=False))
P(L.lathe([(0.0, 0.003), (0.068, 0.003), (0.072, 0.013), (0.055, 0.075), (0.0, 0.075)], (KX, KY, TOP_Z + 0.105),
          "flask_glow", verts=14))
for (dx, dz, r) in ((0.0, 0.33, 0.018), (0.02, 0.37, 0.013), (-0.012, 0.4, 0.01)):
    P(L.sphere(r, (KX + dx, KY, TOP_Z + dz), "flask_glow", seg=8, rings=5))
# a test tube rack with three tubes
P(L.box((0.16, 0.06, 0.05), (KX + 0.12, KY + 0.16, TOP_Z + 0.025), "wood", bevel=0.008, seg=1))
for i, m in enumerate(("flask_glow", "neon_red", "teal")):
    x = KX + 0.07 + i * 0.05
    P(L.cyl(0.014, 0.14, (x, KY + 0.16, TOP_Z + 0.08), "glass", verts=8, bevel=0.0))
    P(L.cyl(0.011, 0.06, (x, KY + 0.16, TOP_Z + 0.045), m, verts=8, bevel=0.0))

# ---------------------------------------------------------------- desk lamp (clamped at the back left)
LB = (-0.48, TY1 - 0.1, TOP_Z)
P(L.cyl(0.07, 0.03, (LB[0], LB[1], TOP_Z + 0.015), "dark_metal", verts=12, bevel=0.0))
j1 = (LB[0], LB[1], TOP_Z + 0.03)
j2 = (LB[0] - 0.02, LB[1] - 0.12, TOP_Z + 0.38)
j3 = (LB[0] + 0.12, LB[1] - 0.36, TOP_Z + 0.42)
P(L.tube([j1, j2], 0.012, "dark_metal", sides=6))
P(L.tube([j2, j3], 0.012, "dark_metal", sides=6))
P(L.sphere(0.022, j2, "neon_red", seg=8, rings=5))
P(L.lathe([(0.0, 0.07), (0.03, 0.07), (0.035, 0.05), (0.085, -0.03), (0.09, -0.04)],
          (j3[0], j3[1], j3[2]), "neon_red", verts=14, rot=(25, 0, -20), cap=False))
P(L.lathe([(0.0, 0.07), (0.028, 0.068), (0.08, -0.03), (0.0, -0.03)],
          (j3[0], j3[1], j3[2] - 0.002), "dark_metal", verts=14, rot=(25, 0, -20)))
P(L.sphere(0.032, (j3[0] + 0.01, j3[1] - 0.01, j3[2] - 0.03), "cream_glow", seg=8, rings=5))

# ---------------------------------------------------------------- little CRT with a glowing graph
CX, CY = 0.62, 0.02
P(L.box((0.36, 0.3, 0.29), (CX, CY, TOP_Z + 0.03 + 0.145), "cream", bevel=0.04, seg=1, taper=(0.92, 0.92), rot=(0, 0, -12)))
P(L.box((0.28, 0.16, 0.2), (CX + 0.03, CY + 0.18, TOP_Z + 0.13), "cream", bevel=0.03, seg=1, rot=(0, 0, -12)))
P(L.box((0.2, 0.18, 0.03), (CX, CY, TOP_Z + 0.015), "dark_metal", bevel=0.008, seg=1, rot=(0, 0, -12)))
a = math.radians(-12)
fwd = (math.sin(-a), -math.cos(a))
sc_c = (CX + fwd[0] * 0.152, CY + fwd[1] * 0.152, TOP_Z + 0.185)
u = (math.cos(a), math.sin(a), 0)
fr_s = L.frame_from(sc_c, u, (0, 0, 1))
P(L.prism([[(-0.13, -0.1), (0.13, -0.1), (0.13, 0.1), (-0.13, 0.1)]], fr_s, 0.004, "dark_metal"))
P(L.prism([[(-0.115, -0.085), (0.115, -0.085), (0.115, 0.085), (-0.115, 0.085)]],
          L.frame_from((sc_c[0], sc_c[1] - 0.003, sc_c[2]), u, (0, 0, 1)), 0.004, "screen"))
# the graph: axes and a jagged, rising line
fr_gr = L.frame_from((sc_c[0], sc_c[1] - 0.0085, sc_c[2]), u, (0, 0, 1))
pts = [(-0.09, -0.05), (-0.055, -0.02), (-0.03, -0.045), (0.0, 0.0), (0.025, -0.015), (0.06, 0.04), (0.09, 0.065)]
segs = []
for (x0, y0), (x1, y1) in zip(pts[:-1], pts[1:]):
    dx, dy = x1 - x0, y1 - y0
    ln = math.hypot(dx, dy)
    nx, ny = -dy / ln * 0.006, dx / ln * 0.006
    segs.append([(x0 - nx, y0 - ny), (x1 - nx, y1 - ny), (x1 + nx, y1 + ny), (x0 + nx, y0 + ny)])
segs.append([(-0.1, -0.07), (0.1, -0.07), (0.1, -0.064), (-0.1, -0.064)])
segs.append([(-0.1, -0.07), (-0.094, -0.07), (-0.094, 0.07), (-0.1, 0.07)])
P(L.prism(segs, fr_gr, 0.002, "graph_glow"))
# two knobs under the screen
for dxk in (-0.08, 0.08):
    P(L.cyl(0.014, 0.02, (sc_c[0] + u[0] * dxk, sc_c[1] + u[1] * dxk - 0.002, TOP_Z + 0.06), "dark_metal", verts=8,
            rot=(90, 0, -12), bevel=0.0))

# ---------------------------------------------------------------- mug, papers, burn mark
MX, MY = 0.88, -0.3
P(L.cyl(0.04, 0.09, (MX, MY, TOP_Z + 0.045), "cream", verts=12, bevel=0.0))
P(L.cyl(0.0405, 0.025, (MX, MY, TOP_Z + 0.06), "rust", verts=12, bevel=0.0))
P(L.cyl(0.034, 0.004, (MX, MY, TOP_Z + 0.082), "coffee", verts=12, bevel=0.0))
P(L.torus(0.025, 0.008, (MX + 0.045, MY, TOP_Z + 0.05), (90, 0, 0), "cream", seg=10, sides=4))
P(L.box((0.21, 0.28, 0.004), (0.45, -0.28, TOP_Z + 0.002), "cream", bevel=0.0, rot=(0, 0, 14)))
P(L.box((0.21, 0.28, 0.004), (0.5, -0.25, TOP_Z + 0.006), "cream", bevel=0.0, rot=(0, 0, -6)))
P(L.box((0.17, 0.22, 0.02), (0.02, -0.33, TOP_Z + 0.01), "teal", bevel=0.005, seg=1, rot=(0, 0, -20)))
fr_top = L.frame_from((0, 0, TOP_Z + 0.0008), (1, 0, 0), (0, 1, 0))
P(L.prism([L.circle2d(-0.05, 0.12, 0.07, 10), L.circle2d(0.33, 0.15, 0.04, 8)], fr_top, 0.001, "grime"))
# rust on the legs
fr_leg = L.frame_from((0.9, TY0 + 0.06 - 0.041, 0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(-0.03, 0.05), (0.03, 0.05), (0.03, 0.2), (0.0, 0.26), (-0.03, 0.16)]], fr_leg, 0.002, "rust_stain"))
fr_ped = L.frame_from((0, TY0 + 0.05 - 0.002, 0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(0.38, 0.13), (0.5, 0.13), (0.5, 0.2), (0.44, 0.18)]], fr_ped, 0.002, "rust_stain"))

body = L.join(parts, ID)
L.socket("use", (0, -0.8, 0), face=(0, 1))   # -Y faces the bench
print("TRIS", L.tri_count())
L.setup_preview(figure=(-1.45, 0.45, 0), az=30, el=34)
L.render_preview(ID)
ML.aim_camera((0, 0, 1.0), 0, 15, 5.5, lens=50)
ML.render_to(os.path.join(ML.TMP, "research_bench_front.png"))
ML.aim_camera((0, 0, 0.6), 40, 40, 14, res=(720, 480))
ML.render_to(os.path.join(ML.TMP, "research_bench_game.png"))
ML.remove_refs()
L.save("props", ID)
