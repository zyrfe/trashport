# Bootstrap generator for assets/blend/props/neon_sign.blend.
# WARNING: re-running this script OVERWRITES neon_sign.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/mess_neon_sign.py
#
# A roadside sign on a pole, 1 x 1 tile, about 4 m tall: a concrete footing, a
# slightly leaning pole, and a sign head knocked a few degrees crooked carrying
# the ringed-planet logo in red neon tubes and a bent arrow lined with amber
# bulbs pointing down toward the port. Only the neon and the bulbs emit.

import math
import os
import sys

from mathutils import Matrix, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "neon_sign"
L.new_scene()

L.M("sign_face", "#283044", 0.7, 0.2)
L.M("bulb_glow", "#FFB347", 0.3, 0.0, 4.0)

base, pole, head = [], [], []

# ---------------------------------------------------------------- footing
base.append(L.box((0.5, 0.5, 0.2), (0, 0, 0.1), "concrete", bevel=0.03, seg=1))
fr_f = L.frame_from((0, -0.2505, 0.1), (1, 0, 0), (0, 0, 1))
base += L.hazard_band(fr_f, 0.44, 0.08, stripe=0.05, depth=0.003)
base.append(L.box((0.3, 0.3, 0.03), (0, 0, 0.215), "dark_metal", bevel=0.008, seg=1))
for sx in (-1, 1):
    for sy in (-1, 1):
        base.append(L.cyl(0.018, 0.04, (sx * 0.11, sy * 0.11, 0.24), "steel", verts=6, bevel=0.0))
fr_top = L.frame_from((0, 0, 0.2005), (1, 0, 0), (0, 1, 0))
base.append(L.prism([[(0.16, -0.24), (0.24, -0.2), (0.22, -0.15), (0.17, -0.17)]], fr_top, 0.002, "grime"))

# ---------------------------------------------------------------- pole (leans a touch)
POLE_TOP = 2.9
pole.append(L.cyl(0.055, POLE_TOP - 0.23, (0, 0, (0.23 + POLE_TOP) / 2), "dark_metal", verts=12, bevel=0.0))
pole.append(L.cyl(0.075, 0.08, (0, 0, 0.27), "dark_metal", verts=12, bevel=0.015))
# rust bands where the paint has gone
pole.append(L.cyl(0.057, 0.12, (0, 0, 0.42), "rust_stain", verts=12, bevel=0.0))
pole.append(L.cyl(0.057, 0.05, (0, 0, 1.95), "rust_stain", verts=12, bevel=0.0))
# electrical box with a warning sticker, and the conduit running up
pole.append(L.box((0.2, 0.12, 0.28), (0, -0.11, 1.25), "cream", bevel=0.02, seg=1))
pole.append(L.box((0.17, 0.02, 0.24), (0, -0.175, 1.25), "sand_panel", bevel=0.006, seg=1))
fr_box = L.frame_from((0, -0.186, 1.27), (1, 0, 0), (0, 0, 1))
pole.append(L.prism([[(-0.05, -0.04), (0.05, -0.04), (0.0, 0.045)]], fr_box, 0.003, "hazard_yellow"))
pole.append(L.prism([[(-0.006, -0.02), (0.006, -0.02), (0.006, 0.02), (-0.006, 0.02)]],
                    L.frame_from((0, -0.19, 1.27), (1, 0, 0), (0, 0, 1)), 0.003, "rubber"))
pole.append(L.tube([(0.07, -0.1, 1.38), (0.075, -0.07, 1.6), (0.07, -0.06, POLE_TOP + 0.05)], 0.018, "rubber", sides=6))
for z in (1.7, 2.2):
    pole.append(L.torus(0.07, 0.008, (0, 0, z), (0, 0, 0), "steel", seg=12, sides=4))
# climbing pegs
for i, z in enumerate((1.6, 1.85, 2.1, 2.35)):
    s = 1 if i % 2 else -1
    pole.append(L.cyl(0.012, 0.12, (s * 0.1, 0.0, z), "steel", verts=6, rot=(0, 90, 0), bevel=0.0))

# ---------------------------------------------------------------- sign head
BW, BH = 0.86, 0.86
BZ0 = POLE_TOP + 0.04
BC = BZ0 + BH / 2
# yoke from the pole to the board
head.append(L.box((0.5, 0.08, 0.08), (0, 0.0, BZ0 - 0.02), "dark_metal", bevel=0.015, seg=1))
for sx in (-1, 1):
    head.append(L.tube([(sx * 0.03, 0, POLE_TOP - 0.2), (sx * 0.22, 0, BZ0 - 0.04)], 0.014, "dark_metal", sides=6))
# board: teal frame, dark face
head.append(L.box((BW, 0.1, BH), (0, 0.02, BC), "teal", bevel=0.035, seg=2))
head.append(L.box((BW - 0.1, 0.02, BH - 0.1), (0, -0.03, BC), "sign_face", bevel=0.01, seg=1))
# the patched panel: a mismatched sand plate riveted over the lower left corner
PXC, PZC = -0.22, BZ0 + 0.17
head.append(L.box((0.3, 0.012, 0.22), (PXC, -0.043, PZC), "sand_panel", bevel=0.006, seg=1, rot=(0, -6, 0)))
for dx in (-0.12, 0.12):
    for dz in (-0.08, 0.08):
        head.append(L.cyl(0.011, 0.008, (PXC + dx, -0.05, PZC + dz - dx * 0.1), "steel", verts=6,
                          rot=(90, 0, 0), bevel=0.0))
# rust streak from the top frame
head.append(L.prism([[(-0.3, BZ0 + BH - 0.05), (-0.26, BZ0 + BH - 0.05), (-0.27, BZ0 + BH - 0.3), (-0.29, BZ0 + BH - 0.35)]],
                    L.frame_from((0, -0.0705, 0), (1, 0, 0), (0, 0, 1)), 0.002, "rust_stain"))
# finial on top
head.append(L.cyl(0.02, 0.08, (0, 0.02, BZ0 + BH + 0.04), "dark_metal", verts=8, bevel=0.0))
head.append(L.sphere(0.05, (0, 0.02, BZ0 + BH + 0.11), "rust", seg=10, rings=6))
head.append(L.torus(0.075, 0.01, (0, 0.02, BZ0 + BH + 0.11), (70, 15, 0), "dark_metal", seg=14, sides=4))

# neon planet logo
NY = -0.06
PR = 0.2
PC = Vector((0.0, NY, BC + 0.02))
NR = 0.02
circle = [PC + Vector((PR * math.cos(t), 0, PR * math.sin(t))) for t in
          [2 * math.pi * i / 20 for i in range(20)]]
head.append(L.tube(circle, NR, "neon_red_glow", sides=6, closed=True))
# inner highlight arc
arc = [PC + Vector((0.13 * math.cos(t), -0.005, 0.13 * math.sin(t))) for t in
       [math.radians(a) for a in range(105, 175, 14)]]
head.append(L.tube(arc, NR * 0.8, "neon_red_glow", sides=6))
# ring: an ellipse tilted -18 degrees, front half in front of the planet,
# back half hidden where it passes behind it
RA, RB, TILT = 0.38, 0.11, math.radians(-18)
ring = []
for i in range(40):
    t = 2 * math.pi * i / 40
    x, z = RA * math.cos(t), RB * math.sin(t)
    xr = x * math.cos(TILT) - z * math.sin(TILT)
    zr = x * math.sin(TILT) + z * math.cos(TILT)
    front = math.sin(t) < 0
    hidden = (not front) and math.hypot(xr, zr) < PR + 0.03
    ring.append((Vector((PC.x + xr, NY - (0.025 if front else -0.01), PC.z + zr)), hidden))
runs, cur = [], []
for k in range(41):
    p, hid = ring[k % 40]
    if hid:
        if len(cur) > 1:
            runs.append(cur)
        cur = []
    else:
        cur.append(p)
if len(cur) > 1:
    runs.append(cur)
# the run that wraps past index 0 is split in two; join them
if len(runs) > 1 and (runs[0][0] - runs[-1][-1]).length < 1e-6:
    runs[0] = runs[-1][:-1] + runs[0]
    runs.pop()
for r in runs:
    head.append(L.tube(r, NR, "neon_red_glow", sides=6))
# little four-point sparkles
for (sx_, sz_, s) in ((-0.26, 0.24, 0.05), (0.3, -0.24, 0.04), (0.27, 0.27, 0.03)):
    c = Vector((sx_, NY, BC + sz_))
    head.append(L.tube([c + Vector((-s, 0, 0)), c + Vector((s, 0, 0))], NR * 0.7, "neon_red_glow", sides=5))
    head.append(L.tube([c + Vector((0, 0, -s)), c + Vector((0, 0, s))], NR * 0.7, "neon_red_glow", sides=5))
# tube standoffs
for p in (circle[0], circle[5], circle[10], circle[15]):
    head.append(L.cyl(0.008, 0.03, (p.x, NY + 0.02, p.z), "dark_metal", verts=4, rot=(90, 0, 0), bevel=0.0))

# ---------------------------------------------------------------- arrow of bulbs, hung below the board
AY = -0.08                # back face of the arrow panel; its front face is AY - AD
AD = 0.04
fr_a = L.frame_from((0, AY, 0), (1, 0, 0), (0, 0, 1))    # extrudes toward -Y
AZ = BZ0 - 0.12           # top of the arrow
arrow = [(-0.36, AZ), (0.3, AZ), (0.3, AZ - 0.5), (0.43, AZ - 0.5), (0.2, AZ - 0.8), (-0.03, AZ - 0.5),
         (0.1, AZ - 0.5), (0.1, AZ - 0.18), (-0.36, AZ - 0.18)]
head.append(L.prism([arrow], fr_a, AD, "rust", bevel=0.01, seg=1))
# dark face inside a rust rim, so the bulbs sit on a contrasting track
inner = [(-0.33, AZ - 0.03), (0.27, AZ - 0.03), (0.27, AZ - 0.53), (0.35, AZ - 0.53), (0.2, AZ - 0.73),
         (0.05, AZ - 0.53), (0.13, AZ - 0.53), (0.13, AZ - 0.15), (-0.33, AZ - 0.15)]
head.append(L.prism([inner], L.frame_from((0, AY - AD, 0), (1, 0, 0), (0, 0, 1)), 0.004, "dark_metal"))
bulbs = [(-0.27 + 0.095 * i, AZ - 0.09) for i in range(5)] + [(0.2, AZ - 0.09 - 0.095 * i) for i in range(1, 5)]
bulbs += [(0.2, AZ - 0.66), (0.29, AZ - 0.57), (0.11, AZ - 0.57)]
for (bx, bz) in bulbs:
    head.append(L.sphere(0.03, (bx, AY - AD - 0.012, bz), "bulb_glow", seg=8, rings=5))
# hangers from the yoke
for x in (-0.3, 0.2):
    head.append(L.tube([(x, AY + 0.03, BZ0 - 0.02), (x, AY + 0.03, AZ - 0.02)], 0.008, "dark_metal", sides=4))

# ---------------------------------------------------------------- assemble with the lean and the knock
pole_ob = L.join(pole, "pole_part")
head_ob = L.join(head, "head_part")
pivot0 = Vector((0, 0, 0.23))
lean = Matrix.Translation(pivot0) @ Matrix.Rotation(math.radians(-1.4), 4, "Y") @ \
    Matrix.Rotation(math.radians(1.0), 4, "X") @ Matrix.Translation(-pivot0)
pivot1 = Vector((0, 0, POLE_TOP))
knock = Matrix.Translation(pivot1) @ Matrix.Rotation(math.radians(4.5), 4, "Y") @ \
    Matrix.Rotation(math.radians(-6), 4, "Z") @ Matrix.Translation(-pivot1)
pole_ob.data.transform(lean)
head_ob.data.transform(lean @ knock)
base_ob = L.join(base, "base_part")
body = L.join([base_ob, pole_ob, head_ob], ID)

print("TRIS", L.tri_count())
L.setup_preview(figure=(-0.9, -0.4, 0), az=32, el=24)
L.render_preview(ID)
ML.aim_camera((0, 0, 2.0), 0, 5, 11, lens=50)
ML.render_to(os.path.join(ML.TMP, "neon_sign_front.png"))
ML.aim_camera((0, 0, 1.5), 40, 40, 16, res=(720, 480))
ML.render_to(os.path.join(ML.TMP, "neon_sign_game.png"))
ML.remove_refs()
L.save("props", ID)
