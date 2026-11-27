# Bootstrap generator for assets/blend/props/toolbox_cart.blend.
# WARNING: re-running this script OVERWRITES toolbox_cart.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/mess_toolbox_cart.py
#
# A technician's tool cart, 1 x 1 tile, about 1 m tall: a rust-red drawer
# chest on casters with one drawer left open, a push bar, a teal toolbox on
# top, a wrench lying beside it and a coiled cable hanging off the side.

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "toolbox_cart"
L.new_scene()

parts = []
P = parts.append

W, D = 0.68, 0.44
Z0, Z1 = 0.13, 0.8
YF = -D / 2

# ---------------------------------------------------------------- casters
for sx in (-1, 1):
    for sy in (-1, 1):
        x, y = sx * (W / 2 - 0.07), sy * (D / 2 - 0.07)
        P(L.box((0.06, 0.06, 0.03), (x, y, Z0 - 0.015), "dark_metal", bevel=0.006, seg=1))
        for s in (-1, 1):
            P(L.box((0.012, 0.05, 0.06), (x + s * 0.025, y, Z0 - 0.06), "dark_metal", bevel=0.0))
        P(L.cyl(0.045, 0.03, (x, y, 0.045), "rubber", verts=10, rot=(0, 90, 0), bevel=0.006))
        P(L.cyl(0.02, 0.034, (x, y, 0.045), "steel", verts=6, rot=(0, 90, 0), bevel=0.0))

# ---------------------------------------------------------------- chest and drawers
P(L.box((W, D, Z1 - Z0), (0, 0, (Z0 + Z1) / 2), "rust", bevel=0.03, seg=2))
P(L.box((W + 0.02, D + 0.02, 0.03), (0, 0, Z1 + 0.012), "rubber", bevel=0.01, seg=1))
rows = [(0.2, 0.14), (0.36, 0.14), (0.52, 0.12), (0.67, 0.1)]
OPEN = 2           # this drawer is pulled out
for i, (zc, h) in enumerate(rows):
    pull = 0.16 if i == OPEN else 0.0
    yf = YF - 0.012 - pull
    P(L.box((W - 0.08, 0.024, h - 0.02), (0, yf, zc), "rust", bevel=0.008, seg=1))
    P(L.box((W - 0.22, 0.022, 0.022), (0, yf - 0.024, zc + h / 2 - 0.045), "steel", bevel=0.008, seg=1))
    for s in (-1, 1):
        P(L.box((0.02, 0.03, 0.02), (s * (W / 2 - 0.15), yf - 0.016, zc + h / 2 - 0.045), "dark_metal", bevel=0.0))
    if pull:
        # the drawer box behind the front, with sockets and a screwdriver inside
        P(L.box((W - 0.1, pull + 0.02, h - 0.04), (0, yf + 0.012 + (pull + 0.02) / 2, zc - 0.005), "dark_metal",
                bevel=0.0))
        P(L.box((W - 0.12, pull, 0.004), (0, yf + 0.012 + pull / 2 + 0.01, zc + h / 2 - 0.028), "rubber", bevel=0.0))
        for k in range(6):
            P(L.cyl(0.014 + 0.002 * k, 0.03, (-0.24 + k * 0.06, yf + 0.07, zc + h / 2 - 0.035), "steel", verts=8,
                    bevel=0.0))
        P(L.tube([(0.05, yf + 0.13, zc + h / 2 - 0.03), (0.25, yf + 0.11, zc + h / 2 - 0.03)], 0.009, "steel",
                 sides=4))
        P(L.tube([(-0.05, yf + 0.13, zc + h / 2 - 0.03), (0.06, yf + 0.13, zc + h / 2 - 0.03)], 0.016,
                 "hazard_yellow", sides=6))
# push bar on the left side
for sy in (-1, 1):
    P(L.tube([(-W / 2 + 0.01, sy * 0.14, 0.62), (-W / 2 - 0.08, sy * 0.14, 0.66)], 0.014, "steel", sides=6))
P(L.tube([(-W / 2 - 0.08, -0.16, 0.66), (-W / 2 - 0.08, 0.16, 0.66)], 0.02, "steel", sides=8))
P(L.tube([(-W / 2 - 0.08, -0.1, 0.66), (-W / 2 - 0.08, 0.1, 0.66)], 0.026, "rubber", sides=8))

# ---------------------------------------------------------------- toolbox on top
TZ = Z1 + 0.027
P(L.box((0.42, 0.22, 0.13), (0.06, 0.04, TZ + 0.065), "teal", bevel=0.02, seg=1, rot=(0, 0, -6)))
P(L.box((0.43, 0.23, 0.03), (0.06, 0.04, TZ + 0.1), "teal", bevel=0.012, seg=1, rot=(0, 0, -6)))
a = math.radians(-6)
for s in (-1, 1):
    hx, hy = 0.06 + s * 0.13 * math.cos(a), 0.04 + s * 0.13 * math.sin(a)
    P(L.box((0.04, 0.02, 0.05), (hx + 0.12 * math.sin(a), hy - 0.12 * math.cos(a), TZ + 0.09), "hazard_yellow",
            bevel=0.006, seg=1, rot=(0, 0, -6)))
handle = [(0.06 - 0.11 * math.cos(a), 0.04 - 0.11 * math.sin(a), TZ + 0.115),
          (0.06 - 0.09 * math.cos(a), 0.04 - 0.09 * math.sin(a), TZ + 0.175),
          (0.06 + 0.09 * math.cos(a), 0.04 + 0.09 * math.sin(a), TZ + 0.175),
          (0.06 + 0.11 * math.cos(a), 0.04 + 0.11 * math.sin(a), TZ + 0.115)]
P(L.tube(handle, 0.012, "dark_metal", sides=6))
P(L.tube(handle[1:3], 0.018, "rubber", sides=6))
# sticker on the toolbox
fr_tb = L.frame_from((0.06 + 0.111 * math.sin(a) - 0.08, 0.04 - 0.111 * math.cos(a), TZ + 0.05), (math.cos(a), math.sin(a), 0),
                     (0, 0, 1))
P(L.prism([L.circle2d(0, 0, 0.03, 10)], fr_tb, 0.002, "cream"))

# ---------------------------------------------------------------- wrench lying on top
fr_top = L.frame_from((-0.22, -0.05, TZ + 0.001), (math.cos(1.2), math.sin(1.2), 0), (-math.sin(1.2), math.cos(1.2), 0))
wr = [[(-0.012, -0.11), (0.012, -0.11), (0.012, 0.09), (-0.012, 0.09)]]
wr.append([(0.032 * math.cos(math.radians(t)), 0.11 + 0.032 * math.sin(math.radians(t))) for t in range(-60, 241, 30)]
          + [(-0.009, 0.125), (0.009, 0.125)])
wr.append(L.circle2d(0, -0.12, 0.026, 8))
P(L.prism(wr, fr_top, 0.01, "steel"))

# ---------------------------------------------------------------- coiled cable hanging on the right side
P(L.box((0.03, 0.05, 0.03), (W / 2 + 0.012, 0.05, 0.66), "dark_metal", bevel=0.006, seg=1))
for i in range(3):
    P(L.torus(0.11 - 0.008 * i, 0.014, (W / 2 + 0.03 + 0.012 * i, 0.05, 0.55 - 0.012 * i), (90, 0, 90 + 6 * i),
              "rubber", seg=14, sides=5))
P(L.tube([(W / 2 + 0.05, 0.05 + 0.08, 0.47), (W / 2 + 0.07, 0.15, 0.36), (W / 2 + 0.06, 0.13, 0.28)], 0.014,
         "rubber", sides=5))
P(L.box((0.04, 0.05, 0.07), (W / 2 + 0.06, 0.13, 0.25), "hazard_yellow", bevel=0.01, seg=1))

# ---------------------------------------------------------------- wear
fr_f = L.frame_from((0, YF - 0.0245, 0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(0.2, 0.24), (0.29, 0.24), (0.27, 0.3)], [(-0.3, 0.7), (-0.2, 0.7), (-0.26, 0.74)]], fr_f, 0.002,
          "rust_stain"))
fr_r = L.frame_from((W / 2 + 0.0005, 0, 0), (0, 1, 0), (0, 0, 1))
P(L.prism([[(-0.18, 0.2), (-0.05, 0.2), (-0.1, 0.32)]], fr_r, 0.002, "rust_stain"))
P(L.prism([[(-0.19, 0.72), (-0.07, 0.72), (-0.07, 0.62), (-0.19, 0.62)]], fr_r, 0.002, "cream"))

body = L.join(parts, ID)


def dent(co):
    d = ((co.x + 0.2) ** 2 + (co.z - 0.4) ** 2) ** 0.5
    if co.y < YF - 0.005 and d < 0.1 and co.y > YF - 0.05:
        co.y += 0.012 * (1 - d / 0.1) ** 2
    return co


L.deform(body, dent)
L.socket("use", (0, -0.8, 0), face=(0, 1))   # -Y faces the cart
print("TRIS", L.tri_count())
L.setup_preview(figure=(-1.1, 1.0, 0), az=32, el=32)
L.render_preview(ID)
ML.aim_camera((0, 0, 0.5), 40, 40, 14, res=(720, 480))
ML.render_to(os.path.join(ML.TMP, "toolbox_cart_game.png"))
ML.remove_refs()
L.save("props", ID)
