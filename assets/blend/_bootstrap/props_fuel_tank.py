# Bootstrap generator for assets/blend/props/fuel_tank.blend.
# WARNING: re-running this script OVERWRITES fuel_tank.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/props_fuel_tank.py

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "fuel_tank"
L.new_scene()

parts = []
P = parts.append

R = 0.76          # tank radius
ZC = 1.14         # tank axis height
HALF = 1.1        # half-length of the cylindrical section
HEAD = 0.3        # depth of each domed head

# ---------------------------------------------------------------- skids and saddles
for sy in (-1, 1):
    P(L.box((2.7, 0.16, 0.12), (0, sy * 0.6, 0.06), "dark_metal", bevel=0.025))
    # upturned sled tips
    for sx in (-1, 1):
        P(L.box((0.18, 0.16, 0.1), (sx * 1.38, sy * 0.6, 0.1), "dark_metal", bevel=0.025, rot=(0, sx * 30, 0)))
for sx in (-1, 1):
    P(L.box((0.14, 1.36, 0.1), (sx * 1.15, 0, 0.17), "dark_metal", bevel=0.02))
# saddles: a plate with a cut-out that cradles the tank
for sx in (-1, 1):
    poly = [(-0.66, 0.12), (0.66, 0.12), (0.6, ZC - 0.32)]
    for i in range(0, 13):
        a = math.radians(-35 - i * (110 / 12))
        poly.append(((R + 0.02) * math.cos(a), ZC + (R + 0.02) * math.sin(a)))
    poly.append((-0.6, ZC - 0.32))
    # sort out: right side top, arc from right to left along the bottom of the tank
    fr = L.frame_from((sx * 0.8 - 0.09, 0, 0), (0, 1, 0), (0, 0, 1))
    P(L.prism([poly], fr, 0.18, "rust", bevel=0.015, seg=1))

# ---------------------------------------------------------------- tank
prof = []
for t in range(0, 91, 15):
    a = math.radians(t)
    prof.append((R * math.sin(a), -(HALF + HEAD * math.cos(a))))
n_len = 12
for i in range(1, n_len):
    prof.append((R, -HALF + 2 * HALF * i / n_len))
for t in range(90, -1, -15):
    a = math.radians(t)
    prof.append((R * math.sin(a), HALF + HEAD * math.cos(a)))
tank = L.lathe(prof, (0, 0, ZC), "cream", verts=20, rot=(0, 90, 0), sharp_angle=50)


def h(x, y):
    """Cheap deterministic hash in 0..1 for patchy wear."""
    v = math.sin(x * 12.9898 + y * 78.233) * 43758.5453
    return v - math.floor(v)


# rust-orange painted hoops near each end
L.paint_faces(tank, "rust", lambda c, n: 0.62 < abs(c.x) < 0.88)
# mismatched replacement plate on the upper front
L.paint_faces(tank, "sand_panel", lambda c, n: -0.45 < c.x < 0.05 and n.z > 0.55 and n.y < -0.1)
# rust bloom along the underside and around the welds
L.paint_faces(tank, "rust_stain", lambda c, n: (n.z < -0.55 and h(c.x, c.y) > 0.35)
              or (abs(abs(c.x) - HALF) < 0.12 and n.z < 0.2 and h(c.x, c.z) > 0.55))
# grimy streaks under the hatch
L.paint_faces(tank, "grime", lambda c, n: 0.5 < c.x < 0.72 and -0.6 < n.y < -0.1 and n.z > 0.2)
P(tank)
# weld seams where the heads meet the shell
for sx in (-1, 1):
    P(L.cyl(R + 0.012, 0.05, (sx * HALF, 0, ZC), "dark_metal", verts=20, rot=(0, 90, 0), bevel=0.0, caps=False))

# ---------------------------------------------------------------- top: hatch, catwalk, fill pipe
top = ZC + R
P(L.cyl(0.2, 0.14, (0.55, 0.0, top + 0.02), "dark_metal", verts=16, bevel=0.02, seg=1))
P(L.cyl(0.23, 0.05, (0.55, 0.0, top + 0.11), "hazard_yellow", verts=16, bevel=0.015, seg=1))
for a in range(0, 360, 60):
    P(L.cyl(0.018, 0.02, (0.55 + 0.19 * math.cos(math.radians(a)), 0.19 * math.sin(math.radians(a)), top + 0.14),
            "dark_metal", verts=6, bevel=0.0))
P(L.box((0.62, 0.5, 0.04), (1.0, -0.0, top + 0.03), "dark_metal", bevel=0.01))
for i in range(5):
    P(L.box((0.6, 0.02, 0.012), (1.0, -0.2 + i * 0.1, top + 0.055), "steel", bevel=0.0))
# fill pipe with a vent cap
P(L.cyl(0.06, 0.3, (-0.55, 0.15, top + 0.1), "hazard_yellow", verts=12, bevel=0.01, seg=1))
P(L.lathe([(0.0, 0.0), (0.12, 0.0), (0.1, 0.05), (0.0, 0.08)], (-0.55, 0.15, top + 0.25), "dark_metal", verts=12))

# ---------------------------------------------------------------- ladder with hoop handrails
lx = 0.98
ly = -0.92
for sx in (-1, 1):
    x = lx + sx * 0.2
    P(L.tube([(x, ly, 0.0), (x, ly, top + 0.12), (x, ly + 0.08, top + 0.3), (x, ly + 0.35, top + 0.32),
              (x, ly + 0.55, top + 0.08)], 0.025, "hazard_yellow", sides=8))
for i in range(7):
    z = 0.3 + i * 0.27
    P(L.cyl(0.018, 0.4, (lx, ly, z), "dark_metal", verts=6, rot=(0, 90, 0), bevel=0.0))
# ladder stand-offs to the tank
for z in (0.7, 1.55):
    for sx in (-1, 1):
        P(L.tube([(lx + sx * 0.2, ly, z), (lx + sx * 0.2, -0.6, z)], 0.015, "dark_metal", sides=6))

# ---------------------------------------------------------------- pipework, valve, outlet
pr = 0.05
P(L.tube([(-1.0, 0.0, ZC - R + 0.05), (-1.0, 0.0, 0.26), (-1.0, -0.2, 0.22), (-1.0, -0.72, 0.22)],
         pr, "hazard_yellow", sides=10, sharp_angle=60))
P(L.box((0.16, 0.18, 0.16), (-1.0, -0.72, 0.22), "dark_metal", bevel=0.03))
P(L.cyl(0.02, 0.12, (-1.0, -0.72, 0.36), "steel", verts=6, bevel=0.0))
P(L.torus(0.1, 0.018, (-1.0, -0.72, 0.42), (0, 0, 0), "neon_red", seg=12, sides=5))
for a in (0, 60, 120):
    P(L.cyl(0.01, 0.2, (-1.0, -0.72, 0.42), "neon_red", verts=4, rot=(90, 0, a), bevel=0.0))
P(L.tube([(-1.0, -0.72, 0.22), (-1.25, -0.72, 0.22), (-1.3, -0.72, 0.26), (-1.3, -0.72, 0.6)],
         pr, "hazard_yellow", sides=10, sharp_angle=60))
P(L.cyl(0.08, 0.06, (-1.3, -0.72, 0.6), "dark_metal", verts=12, bevel=0.015, seg=1))
P(L.cyl(0.065, 0.04, (-1.3, -0.72, 0.65), "neon_red", verts=12, bevel=0.01, seg=1))
# pipe clamps down to the skid
P(L.box((0.12, 0.1, 0.2), (-1.0, -0.72, 0.1), "dark_metal", bevel=0.02))

# ---------------------------------------------------------------- level gauge (dial on a stem)
gx, gz = -0.5, ZC + 0.18
gy = -(R + 0.08)
P(L.tube([(gx, -R + 0.04, gz), (gx, gy + 0.03, gz)], 0.025, "dark_metal", sides=8))
P(L.cyl(0.13, 0.05, (gx, gy, gz), "dark_metal", verts=16, rot=(90, 0, 0), bevel=0.015, seg=1))
P(L.cyl(0.105, 0.02, (gx, gy - 0.02, gz), "cream", verts=16, rot=(90, 0, 0), bevel=0.0))
fr_g = L.frame_from((gx, gy - 0.032, gz), (1, 0, 0), (0, 0, 1))
# green / yellow / red arcs and a needle
P(L.prism(L.arc_quads(0, 0, 0.09, 0.09, 0.07, 0.07, 150, 90, 4), fr_g, 0.003, "neon_red"))
P(L.prism(L.arc_quads(0, 0, 0.09, 0.09, 0.07, 0.07, 90, 30, 4), fr_g, 0.003, "hazard_yellow"))
P(L.prism(L.arc_quads(0, 0, 0.09, 0.09, 0.07, 0.07, 30, -30, 4), fr_g, 0.003, "teal"))
# The game turns this node clockwise from the empty (red) end of the scale.
na = math.radians(150)
needle = L.prism([[(-0.01 * math.sin(na), 0.01 * math.cos(na)), (0.085 * math.cos(na), 0.085 * math.sin(na)),
                   (0.01 * math.sin(na), -0.01 * math.cos(na))]],
                 L.frame_from((0, 0, 0), fr_g[1], fr_g[2]), 0.006, "dark_metal", name="fuel_level_needle")
needle.location = fr_g[0]

# ---------------------------------------------------------------- hazard placard
px, pz = 0.12, ZC + 0.02
py = -(R + 0.05)
fr_p = L.frame_from((px, py, pz), (1, 0, 0), (0, 0, 1))
P(L.prism([[(0, -0.27), (0.27, 0), (0, 0.27), (-0.27, 0)]], fr_p, 0.02, "cream", bevel=0.008))
fr_p2 = L.frame_from((px, py - 0.02, pz), (1, 0, 0), (0, 0, 1))
P(L.prism([[(0, -0.23), (0.23, 0), (0, 0.23), (-0.23, 0)]], fr_p2, 0.004, "neon_red"))
flame = [(0.0, 0.13), (0.035, 0.07), (0.06, 0.02), (0.055, -0.03), (0.03, -0.06), (0.0, -0.07),
         (-0.035, -0.06), (-0.06, -0.025), (-0.055, 0.03), (-0.03, 0.05), (-0.02, 0.09)]
P(L.prism([[(x, y + 0.02) for (x, y) in flame]], fr_p2, 0.008, "cream"))
P(L.prism([[(-0.12, -0.11), (0.12, -0.11), (0.12, -0.085), (-0.12, -0.085)]], fr_p2, 0.008, "cream"))
P(L.text_mesh("3", 0.07, L.frame_from((px, py - 0.026, pz - 0.155), (1, 0, 0), (0, 0, 1)), 0.004, "cream"))
for sx in (-1, 1):
    P(L.tube([(px + sx * 0.12, py + 0.01, pz), (px + sx * 0.12, -R + 0.03, pz)], 0.012, "dark_metal", sides=6))

# big stencilled "FUEL" on the back of the tank (seen when the camera orbits)
P(L.text_mesh("FUEL", 0.4, L.frame_from((0.0, R - 0.012, ZC + 0.02), (-1, 0, 0), (0, 0, 1)), 0.03, "rust"))

body = L.join(parts, ID)
print("TRIS", L.tri_count())
L.setup_preview(figure=(-2.0, 0.6, 0))
L.render_preview(ID)
L.save("props", ID)
