# Bootstrap generator for assets/blend/props/fuel_pump.blend.
# WARNING: re-running this script OVERWRITES fuel_pump.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/props_fuel_pump.py

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "fuel_pump"
L.new_scene()

parts = []
P = parts.append

# ---------------------------------------------------------------- base island
P(L.box((0.92, 0.72, 0.12), (0, 0.0, 0.06), "concrete", bevel=0.035, seg=2))
fr_top = L.frame_from((0, 0, 0.12), (1, 0, 0), (0, 1, 0))
# hazard edge on the front of the island
fr_island = L.frame_from((0, -0.361, 0.06), (1, 0, 0), (0, 0, 1))
parts += L.hazard_band(fr_island, 0.84, 0.07, stripe=0.05, depth=0.004)
# grime and oil stains on the island top
P(L.prism([L.circle2d(0.22, -0.2, 0.09, 10), L.circle2d(-0.3, 0.2, 0.06, 8)], fr_top, 0.002, "grime"))

# ---------------------------------------------------------------- body
BW, BD = 0.58, 0.42
zb0, zb1 = 0.12, 1.3
P(L.box((BW, BD, zb1 - zb0), (0, 0.02, (zb0 + zb1) / 2), "teal", bevel=0.06, seg=3))
# cream front panel inset
yf = 0.02 - BD / 2
P(L.box((BW - 0.12, 0.03, 0.62), (0, yf - 0.002, 0.82), "cream", bevel=0.03, seg=2))
# "FUEL" on the panel
fr_panel = L.frame_from((0, yf - 0.018, 0.68), (1, 0, 0), (0, 0, 1))
P(L.text_mesh("FUEL", 0.12, fr_panel, 0.006, "rust", name="fuel_txt"))
# a big rust-orange droplet icon above the text
drop = [(0.0, 0.11)] + [(0.05 * math.cos(math.radians(a)), 0.05 * math.sin(math.radians(a)))
                        for a in range(140, 401, 20)]
fr_drop = L.frame_from((0, yf - 0.018, 0.86), (1, 0, 0), (0, 0, 1))
P(L.prism([drop], fr_drop, 0.006, "rust"))
# hazard stripe band low on the body: front and both sides
fr_hz = L.frame_from((0, yf - 0.004, 0.3), (1, 0, 0), (0, 0, 1))
parts += L.hazard_band(fr_hz, BW - 0.1, 0.16, stripe=0.06, depth=0.006)
for sx in (-1, 1):
    fr_s = L.frame_from((sx * (BW / 2 + 0.003), 0.02, 0.3), (0, -sx, 0), (0, 0, 1))
    parts += L.hazard_band(fr_s, BD - 0.1, 0.16, stripe=0.06, depth=0.004)

# ---------------------------------------------------------------- head
HW, HD = 0.66, 0.5
zh0, zh1 = 1.3, 1.7
P(L.box((HW, HD, zh1 - zh0), (0, 0.02, (zh0 + zh1) / 2), "rust", bevel=0.08, seg=3))
P(L.box((HW + 0.02, HD + 0.02, 0.05), (0, 0.02, zh0 + 0.01), "dark_metal", bevel=0.02))
# gauge: dark bezel, cream face, ticks and a red needle
yh = 0.02 - HD / 2
gz = 1.5
P(L.cyl(0.15, 0.05, (-0.1, yh - 0.005, gz), "dark_metal", verts=20, rot=(90, 0, 0), bevel=0.015))
P(L.cyl(0.12, 0.02, (-0.1, yh - 0.03, gz), "cream", verts=20, rot=(90, 0, 0), bevel=0.0))
fr_g = L.frame_from((-0.1, yh - 0.04, gz), (1, 0, 0), (0, 0, 1))
ticks = []
for i in range(7):
    a = math.radians(210 - i * 40)
    c, s = math.cos(a), math.sin(a)
    ticks.append([(0.08 * c - 0.008 * s, 0.08 * s + 0.008 * c), (0.105 * c - 0.008 * s, 0.105 * s + 0.008 * c),
                  (0.105 * c + 0.008 * s, 0.105 * s - 0.008 * c), (0.08 * c + 0.008 * s, 0.08 * s - 0.008 * c)])
P(L.prism(ticks, fr_g, 0.003, "dark_metal"))
na = math.radians(60)
P(L.prism([[(-0.012 * math.sin(na), 0.012 * math.cos(na)), (0.095 * math.cos(na), 0.095 * math.sin(na)),
            (0.012 * math.sin(na), -0.012 * math.cos(na))]], fr_g, 0.006, "neon_red"))
P(L.cyl(0.018, 0.012, (-0.1, yh - 0.048, gz), "dark_metal", verts=8, rot=(90, 0, 0), bevel=0.0))
# digital readout
P(L.box((0.18, 0.03, 0.11), (0.17, yh - 0.005, 1.53), "dark_metal", bevel=0.015))
P(L.box((0.14, 0.01, 0.07), (0.17, yh - 0.022, 1.53), "amber_light", bevel=0.0))
for i in range(3):
    P(L.box((0.03, 0.006, 0.045), (0.125 + i * 0.045, yh - 0.028, 1.53), "rust_stain", bevel=0.0))
# two chunky buttons
for i, m in enumerate(("teal", "neon_red")):
    P(L.cyl(0.022, 0.03, (0.13 + i * 0.08, yh - 0.01, 1.39), m, verts=10, rot=(90, 0, 0), bevel=0.008))

# ---------------------------------------------------------------- crown and status light
P(L.lathe([(0.0, 0.0), (0.22, 0.0), (0.2, 0.05), (0.12, 0.09), (0.0, 0.1)], (0, 0.02, zh1 - 0.02),
          "cream", verts=16, sharp_angle=50))
P(L.cyl(0.03, 0.06, (0, 0.02, zh1 + 0.1), "dark_metal", verts=8, bevel=0.0))
P(L.sphere(0.05, (0, 0.02, zh1 + 0.16), "teal_glow", seg=10, rings=6))
P(L.torus(0.05, 0.008, (0, 0.02, zh1 + 0.16), (0, 0, 0), "dark_metal", seg=10, sides=4))
P(L.torus(0.05, 0.008, (0, 0.02, zh1 + 0.16), (90, 0, 0), "dark_metal", seg=10, sides=4))
# antenna whip for silliness
P(L.tube([(0.22, 0.12, zh1 - 0.02), (0.24, 0.13, zh1 + 0.15)], 0.006, "dark_metal", sides=4))
P(L.sphere(0.018, (0.24, 0.13, zh1 + 0.16), "neon_red", seg=6, rings=4))

# ---------------------------------------------------------------- hose coil and nozzle
# hose leaves the right side of the body high up, hangs in a coil on a hook,
# then runs to the nozzle parked in a holster on the front right corner.
hx = BW / 2
hook = (hx + 0.03, 0.06, 1.12)
P(L.box((0.06, 0.04, 0.04), (hx + 0.02, 0.06, 1.12), "dark_metal", bevel=0.01))
P(L.tube([(hx + 0.04, 0.06, 1.1), (hx + 0.09, 0.06, 1.1), (hx + 0.09, 0.06, 1.15)], 0.012, "dark_metal", sides=6))
coil = []
R = 0.2
cz = 1.1 - R
turns = 2.3
n = 44
for i in range(n + 1):
    t = i / n
    th = math.pi / 2 + t * turns * 2 * math.pi
    coil.append((hx + 0.07 + 0.08 * t, 0.06 + R * math.cos(th) * 0.95, cz + R * math.sin(th)))
start = [(hx - 0.01, 0.12, 1.2), (hx + 0.05, 0.12, 1.17)]
end_pt = coil[-1]
tail = [(end_pt[0] + 0.02, end_pt[1] - 0.08, end_pt[2] + 0.02), (hx + 0.06, -0.14, 0.92),
        (hx + 0.03, -0.2, 0.98)]
P(L.tube(start + coil + tail, 0.026, "rubber", sides=8))
# holster on the front-right of the body
P(L.box((0.1, 0.1, 0.12), (hx - 0.02, -0.19, 0.98), "dark_metal", bevel=0.02))
# nozzle: yellow grip body, guard, steel spout pointing down into the holster
nz = (hx + 0.01, -0.24, 1.08)
P(L.box((0.07, 0.2, 0.09), (nz[0], nz[1], nz[2]), "hazard_yellow", bevel=0.025, rot=(-25, 0, 0)))
P(L.tube([(nz[0], nz[1] + 0.06, nz[2] - 0.04), (nz[0], nz[1] + 0.03, nz[2] - 0.12),
          (nz[0], nz[1] - 0.06, nz[2] - 0.08)], 0.01, "dark_metal", sides=6))
spout_a = (nz[0], nz[1] - 0.09, nz[2] + 0.02)
spout_b = (nz[0], nz[1] - 0.17, nz[2] - 0.05)
P(L.tube([spout_a, spout_b], 0.018, "steel", sides=8))
P(L.cyl(0.03, 0.05, (nz[0], nz[1] + 0.1, nz[2] + 0.04), "rubber", verts=8, rot=(-65, 0, 0), bevel=0.0))

# ---------------------------------------------------------------- wear
# mismatched sand panel on the left side, rust patches, a scuffed corner
P(L.box((0.012, 0.26, 0.34), (-BW / 2 - 0.004, 0.04, 0.78), "sand_panel", bevel=0.004, seg=1))
for by in (-0.06, 0.14):
    for bz in (0.64, 0.92):
        P(L.cyl(0.011, 0.01, (-BW / 2 - 0.012, by, bz), "dark_metal", verts=6, rot=(0, 90, 0), bevel=0.0))
fr_l = L.frame_from((-BW / 2 - 0.002, 0.02, 0), (0, 1, 0), (0, 0, -1))
fr_front = L.frame_from((0, yf - 0.003, 0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(-0.24, 1.14), (-0.2, 1.15), (-0.215, 1.2), (-0.235, 1.24)],
           [(0.2, 0.42), (0.235, 0.42), (0.235, 0.54), (0.22, 0.5)]], fr_front, 0.003, "rust_stain"))
fr_head = L.frame_from((0, yh - 0.003, 0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(0.02, 1.36), (0.08, 1.36), (0.06, 1.4), (0.03, 1.42)]], fr_head, 0.003, "rust_stain"))

body = L.join(parts, ID)


def dent(co):
    # a knock in the front-left corner of the head
    d = ((co.x + 0.26) ** 2 + (co.z - 1.62) ** 2) ** 0.5
    if co.y < -0.18 and d < 0.12:
        co.y += 0.03 * (1 - d / 0.12) ** 2
    return co


L.deform(body, dent)

L.socket("use", (0, -0.8, 0), face=(0, 1))   # -Y faces the pump
L.socket("hose", spout_b, 0)
print("TRIS", L.tri_count())
L.setup_preview(figure=(-0.9, 0.4, 0))
L.render_preview(ID)
L.save("props", ID)
