# Bootstrap generator for assets/blend/props/food_cabinet.blend.
# WARNING: re-running this script OVERWRITES food_cabinet.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/props_food_cabinet.py

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "food_cabinet"
L.new_scene()

# Food reads through the display glass, so it carries a faint glow.
L.M("food_bread", "#E2B060", 0.8, 0.0, emit=0.15)
L.M("food_crust", "#B9742F", 0.8, 0.0, emit=0.12)
L.M("food_lettuce", "#7DBB4B", 0.7, 0.0, emit=0.2)
L.M("food_tomato", "#FF4B3E", 0.6, 0.0, emit=0.2)
L.M("food_icing", "#F08FB0", 0.5, 0.0, emit=0.2)
L.M("food_choc", "#6B3B22", 0.6, 0.0, emit=0.1)
L.M("snack_red", "#FF4B3E", 0.4, 0.2, emit=0.25)
L.M("snack_teal", "#2FA39A", 0.4, 0.2, emit=0.25)
L.M("snack_yellow", "#E8B22A", 0.4, 0.2, emit=0.25)

parts = []
P = parts.append
W = 1.9            # counter width (x)
yF, yB = -0.42, 0.40
D = yB - yF
yc = (yF + yB) / 2

# ---------------------------------------------------------------- base counter
P(L.box((W - 0.08, D - 0.08, 0.1), (0, yc + 0.02, 0.05), "dark_metal", bevel=0.015))
# rust-orange body
P(L.box((W, D, 0.66), (0, yc, 0.1 + 0.33), "rust", bevel=0.03))
# cream band below the counter top
P(L.box((W + 0.01, D + 0.01, 0.12), (0, yc, 0.76 - 0.06 + 0.04), "cream", bevel=0.02))
# counter top slab
P(L.box((W + 0.06, D + 0.06, 0.05), (0, yc, 0.825), "sand_panel", bevel=0.02))
# planet logo on the front panel and racing stripes
front = L.frame_from((-0.35, yF - 0.001, 0.44), (1, 0, 0), (0, 0, 1))
parts += L.planet_logo(front, 0.12, "cream", "cream", depth=0.006, tilt=-16, name="logo", gap_mat="rust")
# gap around the front half of the ring so it reads as passing in front
stripes = L.frame_from((0.0, yF - 0.001, 0.0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(0.05 + i * 0.17, 0.2), (0.15 + i * 0.17, 0.2), (0.27 + i * 0.17, 0.66), (0.17 + i * 0.17, 0.66)]
           for i in range(3)], stripes, 0.006, "cream"))
# a mismatched teal patch panel bolted on at the right end of the front
P(L.box((0.3, 0.012, 0.3), (0.74, yF - 0.004, 0.34), "teal", bevel=0.004, seg=1))
for bx in (0.62, 0.86):
    for bz in (0.22, 0.46):
        P(L.cyl(0.012, 0.012, (bx, yF - 0.011, bz), "dark_metal", verts=6, rot=(90, 0, 0), bevel=0.0))
# rust bloom and scuffs
P(L.prism([[(-0.95, 0.1), (-0.72, 0.1), (-0.76, 0.16), (-0.86, 0.2), (-0.95, 0.24)],
           [(0.95, 0.1), (0.82, 0.1), (0.86, 0.15), (0.95, 0.19)],
           [(0.3, 0.62), (0.46, 0.62), (0.42, 0.66), (0.33, 0.66)]], stripes, 0.004, "rust_stain"))
# kick plate scuff strip
P(L.box((W - 0.1, 0.012, 0.05), (0, yF + 0.045, 0.06), "rubber", bevel=0.0))

# ---------------------------------------------------------------- display case
zd = 0.85            # deck height
zt = 1.27            # underside of top cap
yg0 = yF + 0.04      # bottom of the sloped front glass
yg1 = yF + 0.26      # top of the sloped front glass
xe = W / 2 - 0.02
# deck tray
P(L.box((W - 0.06, D - 0.08, 0.03), (0, yc, zd + 0.015), "steel", bevel=0.008))
# end frames (dark metal) - trapezoid outline as posts
for sx in (-1, 1):
    x = sx * xe
    P(L.tube([(x, yg0, zd), (x, yg1, zt)], 0.022, "dark_metal", sides=8))
    P(L.box((0.045, 0.045, zt - zd), (x, yB - 0.05, (zd + zt) / 2), "dark_metal", bevel=0.01))
    P(L.box((0.045, yB - yg0, 0.04), (x, (yB + yg0) / 2 - 0.01, zd + 0.02), "dark_metal", bevel=0.01))
    # side glass (single pane, trapezoid)
    P(L.ngon([(x, yg0 + 0.02, zd + 0.04), (x, yB - 0.07, zd + 0.04), (x, yB - 0.07, zt - 0.01),
              (x, yg1 + 0.01, zt - 0.01)], "glass"))
# glass top in a dark frame: front rail, back rail with the light strip, end rails
P(L.tube([(-xe, yg1, zt), (xe, yg1, zt)], 0.024, "dark_metal", sides=8))
P(L.box((W, 0.12, 0.06), (0, yB - 0.08, zt + 0.02), "dark_metal", bevel=0.02))
P(L.box((W - 0.12, 0.03, 0.02), (0, yB - 0.15, zt - 0.005), "cream_glow", bevel=0.0))
P(L.ngon([(-xe, yg1, zt + 0.01), (xe, yg1, zt + 0.01), (xe, yB - 0.14, zt + 0.01),
          (-xe, yB - 0.14, zt + 0.01)], "glass"))
# front sloped glass
P(L.ngon([(-xe + 0.02, yg0, zd + 0.01), (xe - 0.02, yg0, zd + 0.01), (xe - 0.02, yg1, zt),
          (-xe + 0.02, yg1, zt)], "glass"))
# back sliding doors (staff side): glass in a dark frame
P(L.ngon([(xe - 0.03, yB - 0.05, zd + 0.04), (-xe + 0.03, yB - 0.05, zd + 0.04),
          (-xe + 0.03, yB - 0.05, zt - 0.01), (xe - 0.03, yB - 0.05, zt - 0.01)], "glass"))
P(L.box((0.03, 0.03, zt - zd - 0.04), (0, yB - 0.05, (zd + zt) / 2), "dark_metal", bevel=0.0))
# upper glass shelf at the back
zs = 1.06
P(L.box((W - 0.1, 0.24, 0.015), (0, yB - 0.2, zs), "steel", bevel=0.004, seg=1))
for sx in (-1, 0, 1):
    P(L.box((0.02, 0.02, zs - zd), (sx * (W / 2 - 0.12), yB - 0.1, (zs + zd) / 2), "steel", bevel=0.0))


# ---------------------------------------------------------------- food
def sandwich(x, y, z, flip=False, filling="food_lettuce"):
    """Half a sandwich standing on its crust, cut face toward the customer."""
    s = 0.13
    tri = [(-s / 2, 0.0), (s / 2, 0.0), (s / 2 if flip else -s / 2, s * 0.9)]
    out = []
    for i, (mat, th, grow) in enumerate((("food_bread", 0.022, 0.0), (filling, 0.014, 0.008),
                                        ("food_tomato", 0.006, 0.006), ("food_bread", 0.022, 0.0))):
        fr = L.frame_from((x, y + 0.0 + sum((0.022, 0.014, 0.006)[:i]), z), (1, 0, 0), (0, 0, 1))
        t = [(px * (1 + grow * 4), py * (1 + grow * 4)) for (px, py) in tri]
        out.append(L.prism([t], fr, -th, mat, name="sw"))
    return out


z_food = zd + 0.03
# front row: sandwich pairs on a tray
for i, x in enumerate((-0.72, -0.4, -0.08)):
    P(L.box((0.28, 0.16, 0.012), (x, yF + 0.17, z_food + 0.006), "cream", bevel=0.004, seg=1))
    parts += sandwich(x - 0.06, yF + 0.11, z_food + 0.012, flip=False,
                      filling=("food_lettuce", "food_icing", "food_lettuce")[i])
    parts += sandwich(x + 0.07, yF + 0.13, z_food + 0.012, flip=True,
                      filling=("food_lettuce", "food_icing", "food_lettuce")[i])
# donuts on a tray at the right
P(L.box((0.5, 0.2, 0.012), (0.55, yF + 0.17, z_food + 0.006), "cream", bevel=0.004, seg=1))
for i, (x, y) in enumerate(((0.38, -0.29), (0.5, -0.24), (0.62, -0.29), (0.74, -0.24))):
    P(L.torus(0.042, 0.02, (x, y + 0.02, z_food + 0.032), (0, 0, 0),
              ("food_icing", "food_choc", "food_icing", "food_bread")[i], seg=10, sides=6))
# back row: muffins and a pie
for i, x in enumerate((-0.8, -0.66, -0.52, -0.38)):
    liner = ("snack_teal", "snack_red", "snack_teal", "snack_red")[i]
    P(L.lathe([(0.0, 0.0), (0.04, 0.0), (0.05, 0.06)], (x, 0.02, z_food), liner, verts=8))
    P(L.lathe([(0.055, 0.0), (0.05, 0.03), (0.0, 0.05)], (x, 0.02, z_food + 0.06),
              ("food_choc", "food_bread")[i % 2], verts=8, cap=True))
P(L.cyl(0.15, 0.05, (-0.02, 0.04, z_food + 0.025), "food_crust", verts=14, bevel=0.012))
P(L.cyl(0.13, 0.01, (-0.02, 0.04, z_food + 0.05), "food_tomato", verts=14, bevel=0.0))
P(L.cyl(0.16, 0.012, (0.42, 0.04, z_food + 0.006), "steel", verts=12, bevel=0.0))
for k in range(3):
    P(L.box((0.09, 0.07, 0.06), (0.36 + k * 0.06, 0.02 + (k % 2) * 0.05, z_food + 0.045),
            "food_bread", bevel=0.02, seg=1))
# chip bags on the upper shelf
bag_mats = ["snack_red", "snack_yellow", "snack_teal"]
for i in range(11):
    x = -0.8 + i * 0.16
    P(L.box((0.11, 0.035, 0.15), (x, yB - 0.2, zs + 0.085), bag_mats[i % 3],
            bevel=0.014, seg=1, rot=(-8 + (i % 2) * 6, 0, (i % 3 - 1) * 6)))
    P(L.box((0.05, 0.004, 0.05), (x, yB - 0.22, zs + 0.09), "cream", bevel=0.0, rot=(-8 + (i % 2) * 6, 0, (i % 3 - 1) * 6)))

# price tags on the glass edge
for x in (-0.72, -0.4, -0.08, 0.55):
    P(L.box((0.07, 0.008, 0.035), (x, yF + 0.03, zd + 0.02), "cream", bevel=0.0, rot=(-30, 0, 0)))

# little "SNACKS" sign on the back rail
P(L.box((0.44, 0.05, 0.1), (-0.5, yB - 0.08, zt + 0.05 + 0.05), "neon_red", bevel=0.02))
sign = L.frame_from((-0.5, yB - 0.08 - 0.026, zt + 0.1), (1, 0, 0), (0, 0, 1))
P(L.text_mesh("SNACKS", 0.07, sign, 0.004, "cream", name="sign_text"))

body = L.join(parts, ID)
L.socket("use", (0, -0.8, 0), face=(0, 1))   # -Y faces the counter
print("TRIS", L.tri_count())
L.setup_preview(figure=(-1.4, 0.3, 0))
L.render_preview(ID)
L.save("props", ID)
