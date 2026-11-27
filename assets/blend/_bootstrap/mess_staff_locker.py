# Bootstrap generator for assets/blend/props/staff_locker.blend.
# WARNING: re-running this script OVERWRITES staff_locker.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/mess_staff_locker.py
#
# A dented two-door staff locker, 1 x 1 tile, about 2 m tall with the hard hat
# on top: teal carcass, one original teal door and one mismatched replacement
# door in rust-orange, louvre vents, a name label, a padlock, a mop leaning on
# the front-right corner.

import math
import os
import sys

from mathutils import Matrix, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "staff_locker"
L.new_scene()


parts = []
P = parts.append

W, D = 0.76, 0.48
Z0, Z1 = 0.08, 1.8
YF = -D / 2

# ---------------------------------------------------------------- carcass
P(L.box((W - 0.04, D - 0.04, Z0), (0, 0, Z0 / 2), "dark_metal", bevel=0.012, seg=1))
P(L.box((W, D, Z1 - Z0), (0, 0, (Z0 + Z1) / 2), "teal", bevel=0.025, seg=2))
P(L.box((W + 0.02, D + 0.02, 0.04), (0, 0, Z1 - 0.01), "dark_metal", bevel=0.012, seg=1))

# ---------------------------------------------------------------- doors
DW = W / 2 - 0.035
DH = Z1 - Z0 - 0.1
DZ = (Z0 + Z1) / 2
for side, mat in ((-1, "teal"), (1, "rust")):
    cx = side * (DW / 2 + 0.008)
    P(L.box((DW, 0.025, DH), (cx, YF - 0.012, DZ), mat, bevel=0.012, seg=1))
    # louvre vents near the top: dark slots with a lip over each
    fr = L.frame_from((cx, YF - 0.0255, 0), (1, 0, 0), (0, 0, 1))
    slots = []
    for i in range(5):
        z = Z1 - 0.2 - i * 0.055
        slots.append([(-0.11, z - 0.016), (0.11, z - 0.016), (0.11, z + 0.016), (-0.11, z + 0.016)])
        P(L.box((0.23, 0.014, 0.012), (cx, YF - 0.03, z + 0.018), mat, bevel=0.0, rot=(-30, 0, 0)))
    P(ML.flat(slots, fr, "rubber"))
    # three more slots low down
    slots = []
    for i in range(3):
        z = Z0 + 0.18 + i * 0.055
        slots.append([(-0.11, z - 0.014), (0.11, z - 0.014), (0.11, z + 0.014), (-0.11, z + 0.014)])
    P(ML.flat(slots, fr, "rubber"))
    # handle
    hx = side * 0.045
    P(L.box((0.03, 0.035, 0.16), (hx, YF - 0.035, 1.05), "dark_metal", bevel=0.01, seg=1))
# padlock on the right door's handle
P(L.box((0.06, 0.03, 0.06), (0.06, YF - 0.06, 0.98), "hazard_yellow", bevel=0.012, seg=1))
P(L.torus(0.02, 0.006, (0.06, YF - 0.06, 1.015), (90, 0, 0), "steel", seg=10, sides=4, arc=180))

# name label on the left door: cream card in a dark holder
lx = -(DW / 2 + 0.008)
P(L.box((0.26, 0.01, 0.08), (lx, YF - 0.029, 1.3), "dark_metal", bevel=0.004, seg=1))
fr_lab = L.frame_from((lx, YF - 0.0345, 1.3), (1, 0, 0), (0, 0, 1))
P(L.prism([[(-0.115, -0.03), (0.115, -0.03), (0.115, 0.03), (-0.115, 0.03)]], fr_lab, 0.002, "cream"))
P(L.text_mesh("GLORBS", 0.052, L.frame_from((lx, YF - 0.0366, 1.298), (1, 0, 0), (0, 0, 1)), 0.002,
              "dark_metal", name="label_txt"))
# stickers: a planet-logo sticker on the right door, a hazard sticker on the left
fr_rd = L.frame_from((DW / 2 + 0.008, YF - 0.0255, 1.3), (1, 0, 0), (0, 0, 1))
P(L.prism([L.circle2d(0, 0, 0.07, 14)], fr_rd, 0.002, "cream"))
parts += L.planet_logo(L.frame_from((DW / 2 + 0.008, YF - 0.0275, 1.3), (1, 0, 0), (0, 0, 1)), 0.03,
                       "teal", "neon_red", depth=0.0015, n=16, name="sticker")
fr_ld = L.frame_from((lx, YF - 0.0255, 0.62), (1, 0, 0), (0, 0, 1))
P(L.prism([[(-0.06, -0.05), (0.06, -0.05), (0.0, 0.055)]], fr_ld, 0.002, "hazard_yellow"))
P(L.prism([[(-0.008, -0.03), (0.008, -0.03), (0.008, 0.02), (-0.008, 0.02)]],
          L.frame_from((lx, YF - 0.0275, 0.62), (1, 0, 0), (0, 0, 1)), 0.002, "rubber"))
# scuffs and rust low on the doors, a streak on the side
fr_df = L.frame_from((0, YF - 0.0252, 0), (1, 0, 0), (0, 0, 1))
P(L.prism([[(-0.34, 0.12), (-0.24, 0.12), (-0.27, 0.17), (-0.33, 0.2)],
           [(0.2, 0.12), (0.34, 0.12), (0.34, 0.22), (0.27, 0.16)]], fr_df, 0.002, "rust_stain"))
fr_side = L.frame_from((W / 2 + 0.0005, 0, 0), (0, 1, 0), (0, 0, 1))
P(L.prism([[(-0.12, 1.78), (-0.08, 1.78), (-0.09, 1.4), (-0.11, 1.3)], [(0.1, 0.2), (0.2, 0.2), (0.16, 0.35)]],
          fr_side, 0.002, "rust_stain"))
# a mismatched patch on the left side
P(L.box((0.01, 0.26, 0.3), (-W / 2 - 0.004, 0.05, 0.6), "sand_panel", bevel=0.004, seg=1, rot=(4, 0, 0)))
for dy in (-0.1, 0.1):
    for dz in (-0.12, 0.12):
        P(L.cyl(0.01, 0.008, (-W / 2 - 0.01, 0.05 + dy, 0.6 + dz), "steel", verts=6, rot=(0, 90, 0), bevel=0.0))

# ---------------------------------------------------------------- hard hat on top
# built at the origin, then tipped and turned as one piece
hat = [L.lathe([(0.0, 0.135), (0.06, 0.13), (0.1, 0.105), (0.122, 0.06), (0.128, 0.02), (0.15, 0.012),
                (0.155, 0.0), (0.0, 0.0)], (0, 0, 0), "hazard_yellow", verts=16, sharp_angle=60)]
ridge = [(0.0, 0.138 * math.cos(math.radians(t)), 0.138 * math.sin(math.radians(t)) - 0.004) for t in range(35, 150, 15)]
hat.append(L.tube(ridge, 0.016, "hazard_yellow", sides=6))
hat.append(L.prism([L.circle2d(0, 0, 0.028, 10)],
                   L.frame_from((0, -0.113, 0.072), (1, 0, 0), (0, 0.5, 1)), 0.004, "cream"))
hat_ob = L.join(hat, "hat")
hat_ob.data.transform(Matrix.Translation((-0.12, 0.04, Z1 + 0.012)) @ Matrix.Rotation(math.radians(25), 4, "Z") @
                      Matrix.Rotation(math.radians(5), 4, "Y"))
P(hat_ob)

# ---------------------------------------------------------------- mop leaning on the front-right corner
parts += ML.mop((0.3, -0.35, 0.1), (0.41, -0.262, 1.5), flop=True, n=15, spread=0.18, r=0.026,
                bounds=(-0.5, 0.5, -0.5, 0.5))

body = L.join(parts, ID)


def dent(co):
    # a fist-sized knock in the left door, and a crumple low on the right side
    d = ((co.x + 0.2) ** 2 + (co.z - 0.85) ** 2) ** 0.5
    if co.y < YF + 0.005 and d < 0.14 and co.z > 0.5:
        co.y += 0.02 * (1 - d / 0.14) ** 2
    d2 = ((co.y - 0.1) ** 2 + (co.z - 0.42) ** 2) ** 0.5
    if co.x > W / 2 - 0.03 and d2 < 0.16:
        co.x -= 0.022 * (1 - d2 / 0.16) ** 2
    return co


L.deform(body, dent)
L.socket("use", (0, -0.8, 0), face=(0, 1))   # -Y faces the locker
print("TRIS", L.tri_count())
L.setup_preview(figure=(-0.85, 0.35, 0))
L.render_preview(ID)
ML.aim_camera((0, 0, 0.9), 40, 40, 14, res=(720, 480))
ML.render_to(os.path.join(ML.TMP, "staff_locker_game.png"))
ML.remove_refs()
L.save("props", ID)
