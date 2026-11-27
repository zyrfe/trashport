# Bootstrap generator for assets/blend/props/drink_cabinet.blend.
# WARNING: re-running this script OVERWRITES drink_cabinet.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/props_drink_cabinet.py

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "drink_cabinet"
L.new_scene()

W, D = 0.86, 0.76          # body width (x) and depth (y)
y_front = -D / 2
parts = []
P = parts.append

# --- plinth and feet
P(L.box((W - 0.06, D - 0.08, 0.1), (0, 0.01, 0.05), "dark_metal", bevel=0.015))
for sx in (-1, 1):
    for sy in (-1, 1):
        P(L.cyl(0.035, 0.03, (sx * 0.34, sy * 0.28, 0.015), "rubber", verts=8, bevel=0.0))

# --- carcass: sides, back, top, bottom
z0, z1 = 0.1, 1.66
P(L.box((0.07, D, z1 - z0), (-W / 2 + 0.035, 0, (z0 + z1) / 2), "cream", bevel=0.025))
P(L.box((0.07, D, z1 - z0), (W / 2 - 0.035, 0, (z0 + z1) / 2), "cream", bevel=0.025))
P(L.box((W - 0.1, 0.06, z1 - z0), (0, D / 2 - 0.03, (z0 + z1) / 2), "cream", bevel=0.01))
P(L.box((W - 0.1, D - 0.04, 0.16), (0, 0.0, z0 + 0.08), "cream", bevel=0.01))
# kick grille at the bottom front
P(L.box((W - 0.12, 0.03, 0.14), (0, y_front + 0.01, z0 + 0.08), "dark_metal", bevel=0.01))
for i in range(4):
    P(L.box((W - 0.2, 0.02, 0.014), (0, y_front - 0.005, z0 + 0.035 + i * 0.03), "rubber", bevel=0.0))

# --- header sign (red, overhangs the door slightly)
hz0, hz1 = 1.66, 2.0
P(L.box((W + 0.04, D + 0.04, hz1 - hz0), (0, -0.0, (hz0 + hz1) / 2), "neon_red", bevel=0.04, seg=3))
# light trim under the header
P(L.box((W - 0.06, 0.03, 0.025), (0, y_front - 0.01, hz0 + 0.01), "cream_glow", bevel=0.0))
# logo on the header front
fr = L.frame_from((0, y_front - 0.02, (hz0 + hz1) / 2), (1, 0, 0), (0, 0, 1))
fr = (fr[0], fr[1], fr[2])
# frame normal must point to -Y (out of the front): u=(1,0,0), v=(0,0,1) gives u x v = (0,-1,0)
parts += L.planet_logo(fr, 0.1, "cream", "hazard_yellow", depth=0.006, tilt=-16)
# little side stars / ticks either side of the logo
for sx in (-1, 1):
    P(L.box((0.07, 0.012, 0.03), (sx * 0.34, y_front - 0.024, (hz0 + hz1) / 2), "cream", bevel=0.008))

# --- interior: glowing back wall, light strip, shelves, cans
ix = W / 2 - 0.07
P(L.box((2 * ix, 0.02, z1 - 0.28), (0, D / 2 - 0.07, (0.26 + z1) / 2), "interior_glow", bevel=0.0))
P(L.box((2 * ix - 0.04, 0.05, 0.03), (0, y_front + 0.09, z1 - 0.05), "cream_glow", bevel=0.0))

# Cans glow a little so the stock reads through the tinted glass from a distance.
for nm, hx in (("can_red", "#FF4B3E"), ("can_teal", "#2FA39A"), ("can_yellow", "#E8B22A"),
               ("can_cream", "#EFE3C2"), ("can_orange", "#C8552B")):
    L.M(nm, hx, 0.35, 0.3, emit=0.6)
can_mats = ["can_red", "can_teal", "can_yellow", "can_cream", "can_orange"]
band_mats = ["can_cream", "can_cream", "can_red", "can_teal", "can_cream"]
shelf_z = [0.28, 0.54, 0.80, 1.06, 1.32]
can_r, can_h = 0.046, 0.17
n_across = 6
pitch = (2 * ix - 0.06) / n_across
for row, sz in enumerate(shelf_z):
    # wire shelf
    P(L.box((2 * ix, D - 0.16, 0.018), (0, 0.0, sz), "steel", bevel=0.004, seg=1))
    P(L.box((2 * ix, 0.012, 0.025), (0, y_front + 0.1, sz + 0.012), "dark_metal", bevel=0.0))
    # back row of stock as a simple block, front row as individual cans
    P(L.box((2 * ix - 0.04, 0.16, can_h - 0.02), (0, y_front + 0.38, sz + 0.009 + can_h / 2 - 0.01),
            can_mats[(row + 2) % len(can_mats)], bevel=0.0))
    for depth_i, yy in enumerate((y_front + 0.2,)):
        for i in range(n_across):
            x = -ix + 0.03 + pitch * (i + 0.5) + (0.012 if depth_i else 0.0)
            cm = can_mats[(row + (1 if (i % 3 == 2 and depth_i == 0) else 0)) % len(can_mats)]
            zc = sz + 0.009 + can_h / 2
            P(L.cyl(can_r, can_h, (x, yy, zc), cm, verts=8, bevel=0.0))
            if depth_i == 0:
                # label band on the front cans
                P(L.cyl(can_r + 0.003, 0.05, (x, yy, zc + 0.01), band_mats[row], verts=8, bevel=0.0, caps=False))

# --- door: frame with glass pane and a chunky handle
dy = y_front - 0.025
dz0, dz1 = 0.27, z1 - 0.01
P(L.box((0.07, 0.05, dz1 - dz0), (-W / 2 + 0.035, dy, (dz0 + dz1) / 2), "dark_metal", bevel=0.015))
P(L.box((0.1, 0.05, dz1 - dz0), (W / 2 - 0.05, dy, (dz0 + dz1) / 2), "dark_metal", bevel=0.015))
P(L.box((W, 0.05, 0.07), (0, dy, dz1 - 0.035), "dark_metal", bevel=0.015))
P(L.box((W, 0.05, 0.09), (0, dy, dz0 + 0.045), "dark_metal", bevel=0.015))
P(L.pane(W - 0.17, dz1 - dz0 - 0.16, (-0.015, dy + 0.004, (dz0 + dz1) / 2 + 0.01), "glass"))
# handle
hx = W / 2 - 0.05
P(L.box((0.035, 0.05, 0.6), (hx, dy - 0.06, 0.98), "steel", bevel=0.012))
for hz in (0.72, 1.24):
    P(L.box((0.03, 0.06, 0.04), (hx, dy - 0.03, hz), "steel", bevel=0.008))

# --- wear and personality
# mismatched replacement panel bolted to the right side
P(L.box((0.012, 0.46, 0.52), (W / 2 + 0.004, 0.05, 0.62), "sand_panel", bevel=0.004, seg=1))
for by in (-0.15, 0.25):
    for bz in (0.4, 0.84):
        P(L.cyl(0.012, 0.012, (W / 2 + 0.012, by + 0.05, bz), "dark_metal", verts=6, rot=(0, 90, 0), bevel=0.0))
# rust bloom near the bottom of the left side and under the header
side_l = L.frame_from((-W / 2 - 0.001, 0.0, 0.0), (0, -1, 0), (0, 0, 1))
P(L.prism([[(0.05, 0.1), (0.3, 0.1), (0.26, 0.2), (0.18, 0.26), (0.08, 0.22)],
           [(-0.28, 1.2), (-0.2, 1.18), (-0.22, 1.38), (-0.26, 1.3)]], side_l, 0.004, "rust_stain"))
side_r = L.frame_from((W / 2 + 0.001, 0.0, 0.0), (0, 1, 0), (0, 0, 1))
P(L.prism([[(-0.34, 0.1), (-0.1, 0.1), (-0.16, 0.18), (-0.3, 0.2)],
           [(0.32, 1.5), (0.36, 1.5), (0.36, 1.62), (0.33, 1.58)]], side_r, 0.004, "rust_stain"))
# rust streaks running down the front corners from the header seam
front = L.frame_from((0, y_front - 0.051, 0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(-W / 2 + 0.005, 0.27), (-W / 2 + 0.075, 0.27), (-W / 2 + 0.07, 0.33), (-W / 2 + 0.05, 0.36),
            (-W / 2 + 0.03, 0.45), (-W / 2 + 0.005, 0.4)]], front, 0.003, "rust_stain"))
# teal sticker on the left side
P(L.prism([[(-0.12, 1.0), (0.12, 1.0), (0.12, 1.22), (-0.12, 1.22)]], side_l, 0.005, "teal"))
P(L.prism([L.circle2d(0.0, 1.11, 0.06, 12)], side_l, 0.008, "cream"))
# compressor vent box on top at the back
P(L.box((0.5, 0.22, 0.08), (0.0, 0.22, hz1 + 0.04), "dark_metal", bevel=0.02))
for i in range(4):
    P(L.box((0.44, 0.02, 0.012), (0.0, 0.14 + i * 0.05, hz1 + 0.085), "rubber", bevel=0.0))

body = L.join(parts, ID)
# a gentle dent in the left side panel
import math  # noqa: E402
from mathutils import Vector  # noqa: E402


def dent(co):
    if co.x < -W / 2 + 0.02:
        d = ((co.y + 0.12) ** 2 + (co.z - 0.95) ** 2) ** 0.5
        if d < 0.2:
            co.x += 0.025 * (1 - d / 0.2) ** 2
    return co


L.deform(body, dent)

L.socket("use", (0, -0.8, 0), face=(0, 1))   # -Y faces the cabinet

print("TRIS", L.tri_count())
L.setup_preview(figure=(-0.95, 0.4, 0))
L.render_preview(ID)
L.save("props", ID)
