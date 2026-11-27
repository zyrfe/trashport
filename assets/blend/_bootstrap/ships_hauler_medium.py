# Bootstrap generator for assets/blend/ships/hauler_medium.blend.
# WARNING: re-running this script OVERWRITES hauler_medium.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/ships_hauler_medium.py
#
# A space truck: teal cab-forward freighter with a cargo hold, a deck of
# mismatched containers strapped on its back, two outboard engine pods and two
# big main nozzles with a teal glow, and four splayed landing legs. The left
# cargo door and ramp sit in the same place as shuttle_small's, so the ramp
# foot lands on landing_pad's socket.ramp. Fits 9 x 11 m. Nose toward -Y,
# origin on the ground under the hull centre.
#
# Objects in Export:
#   hauler_medium        hull and everything fixed (one mesh)
#   hauler_medium_ramp   ramp, origin on its hinge, rotate about local Y to raise
#   socket.ramp          on the ground at the foot of the ramp
#   socket.fuel          at the fuel port on the right side of the hold

import math
import os
import sys

from mathutils import Matrix, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "hauler_medium"
L.new_scene()

L.M("cargo_crate", "#B98A55", 0.8, 0.0)
L.M("hull_grime", "#5E8C84", 0.9, 0.0)      # dusty teal

HW = 1.6
BELLY = 0.95
HOLD_TOP = 3.0
CAB_TOP = 4.0
parts = []
P = parts.append

# ---------------------------------------------------------------- hold (main hull)
hold_prof = [(-2.6, BELLY), (-2.6, HOLD_TOP), (4.1, HOLD_TOP), (4.45, 2.6), (4.45, 1.3), (4.1, BELLY)]
hold = L.prism([hold_prof], L.frame_from((-HW, 0, 0), (0, 1, 0), (0, 0, 1)), 2 * HW, "teal", name="hold")
L.finish(hold, bevel=0.22, seg=3, angle=25)

# cab: taller, narrower nose, big glazing
CW = 1.7
cab_prof = [(-4.75, BELLY + 0.05), (-5.3, 1.55), (-5.35, 2.45), (-4.95, 2.95), (-4.2, CAB_TOP), (-2.4, CAB_TOP),
            (-2.4, BELLY + 0.05)]
cab = L.prism([cab_prof], L.frame_from((-CW, 0, 0), (0, 1, 0), (0, 0, 1)), 2 * CW, "teal", name="cab")


def cab_taper(co):
    if co.y < -4.2:
        co.x *= 1.0 - 0.1 * min(1.0, (-4.2 - co.y) / 1.1)
    return co


L.deform(cab, cab_taper)
L.finish(cab, bevel=0.3, seg=4, angle=25)

# cargo door cut into the left side of the hold
DOOR_Y0, DOOR_Y1 = -0.4, 1.6
SILL, LINTEL = 1.0, 2.75
DOOR_C = (DOOR_Y0 + DOOR_Y1) / 2
cutter = L.box((1.5, DOOR_Y1 - DOOR_Y0, LINTEL - SILL), (-HW - 0.1 + 0.75, DOOR_C, (SILL + LINTEL) / 2),
               "dark_metal", bevel=0.0, name="cutter")
L.boolean_cut(hold, cutter, "dark_metal")
P(hold)
P(cab)


def bay_reject(c, n):
    return -HW + 0.02 < c.x < -0.1 and DOOR_Y0 - 0.05 < c.y < DOOR_Y1 + 0.05 and SILL - 0.05 < c.z < LINTEL + 0.05


# ---------------------------------------------------------------- paint
for src, nm in ((hold, "h"), (cab, "c")):
    # cream band and a hazard-yellow pinstripe along the flanks
    P(L.shell(src, [((0, 0, 1.55), (0, 0, 1)), ((0, 0, 1.95), (0, 0, -1))], 0.012, "cream", name="band" + nm,
              reject=bay_reject))
    P(L.shell(src, [((0, 0, 2.05), (0, 0, 1)), ((0, 0, 2.13), (0, 0, -1))], 0.012, "hazard_yellow",
              name="pin" + nm, reject=bay_reject))
    # dark belly
    P(L.shell(src, [((0, 0, BELLY + 0.12), (0, 0, -1))], 0.008, "dark_metal", name="belly" + nm))
    # dust on the lower flanks
    P(L.shell(src, [((0, 0, BELLY + 0.1), (0, 0, 1)), ((0, 0, 1.4), (0, 0, -1))], 0.01, "hull_grime",
              name="grime" + nm, reject=bay_reject))
# cab roof in cream
P(L.shell(cab, [((0, 0, CAB_TOP - 0.25), (0, 0, 1)), ((0, -4.15, 0), (0, 1, 0))], 0.012, "cream", name="cabroof"))
# mismatched replacement plates and rust
patches = [
    ("sand_panel", [((HW - 0.05, 0, 0), (1, 0, 0)), ((0, -1.8, 0), (0, 1, 0)), ((0, -0.6, 0), (0, -1, 0)),
                    ((0, 0, 2.2), (0, 0, 1)), ((0, 0, 2.85), (0, 0, -1))]),
    ("cream", [((-HW + 0.05, 0, 0), (-1, 0, 0)), ((0, 2.4, 0), (0, 1, 0)), ((0, 3.5, 0), (0, -1, 0)),
               ((0, 0, 2.2), (0, 0, 1)), ((0, 0, 2.85), (0, 0, -1))]),
    ("rust_stain", [((0, 3.4, 0), (0, 1, 0)), ((0, 3.7, 1.4), (0, 0.5, -1)), ((0.3, 0, 0), (1, 0, 0))]),
    ("rust_stain", [((-HW + 0.05, 0, 0), (-1, 0, 0)), ((0, -2.5, 0), (0, 1, 0)), ((0, -1.0, 0), (0, -1, 0)),
                    ((0, 0, 2.2), (0, 0, 1)), ((0, -1.7, 2.7), (0, 0.5, -1))]),
    ("rust_stain", [((0, 0, HOLD_TOP - 0.03), (0, 0, 1)), ((0, 3.3, 0), (0, 1, 0)), ((-1.4, 0, 0), (1, 0, 0)),
                    ((-0.3, 0, 0), (-1, 0, 0))]),
]
for i, (m, planes) in enumerate(patches):
    P(L.shell(hold, planes, 0.016, m, name="patch%d" % i, reject=bay_reject))
P(L.shell(cab, [((0, -5.0, 0), (0, -1, 0)), ((-0.4, 0, 0), (-1, 0, 0)), ((0, 0, 1.2), (0, 0, 1)),
                ((0, -5.0, 1.5), (0, -0.4, -1))], 0.016, "rust_stain", name="cabrust"))
for i, ys in enumerate((-0.9, 2.0, 3.6)):
    P(L.shell(hold, [((0, ys, 0), (0, 1, 0)), ((0, ys + 0.035, 0), (0, -1, 0))], 0.02, "dark_metal",
              name="seam%d" % i, reject=bay_reject))

# ---------------------------------------------------------------- cab glazing and details
ws0 = Vector((0, -4.95, 2.95))
ws1 = Vector((0, -4.2, CAB_TOP))
v_ws = (ws1 - ws0).normalized()
mid = (ws0 + ws1) / 2
fr_ws = L.frame_from(mid + Vector((0, -0.006, 0.004)), (1, 0, 0), v_ws)
ln = (ws1 - ws0).length
P(L.prism([[(-0.7, -ln / 2 + 0.16), (0.7, -ln / 2 + 0.16), (0.66, ln / 2 - 0.22), (-0.66, ln / 2 - 0.22)],
           [(0.8, -ln / 2 + 0.16), (1.27, -ln / 2 + 0.16), (1.12, ln / 2 - 0.25), (0.76, ln / 2 - 0.22)],
           [(-0.8, -ln / 2 + 0.16), (-1.27, -ln / 2 + 0.16), (-1.12, ln / 2 - 0.25), (-0.76, ln / 2 - 0.22)]],
          fr_ws, 0.02, "glass_dark", name="windscreen"))
P(L.prism([[(-0.5, -0.05), (-0.36, -0.05), (-0.46, 0.25), (-0.6, 0.25)]], fr_ws, 0.024, "glass", name="glint"))
for sx in (-1, 1):
    fr_side = L.frame_from((sx * (CW + 0.004), 0, 0), (0, sx, 0), (0, 0, 1))
    win = [(-2.75, 2.75), (-4.0, 2.75), (-4.25, 3.15), (-4.25, 3.6), (-2.75, 3.6)]
    P(L.prism([[(y * sx, z) for (y, z) in win]], fr_side, 0.02, "glass_dark", name="cabwin"))
    P(L.text_mesh("HX-42", 0.36, L.frame_from((sx * (CW + 0.004), -3.6, 2.35), (0, sx, 0), (0, 0, 1)), 0.012,
                  "dark_metal", name="reg"))
    # big wing mirrors, silly
    P(L.tube([(sx * (CW - 0.05), -4.4, 3.0), (sx * (CW + 0.35), -4.55, 3.1)], 0.03, "dark_metal", sides=6))
    P(L.box((0.1, 0.22, 0.32), (sx * (CW + 0.4), -4.55, 3.1), "dark_metal", bevel=0.04))
    P(L.box((0.02, 0.17, 0.26), (sx * (CW + 0.4) - sx * 0.0, -4.67, 3.1), "glass", bevel=0.0))
    # headlights and a chunky bumper
    P(L.cyl(0.17, 0.06, (sx * 0.95, -5.33, 1.85), "dark_metal", verts=12, rot=(90, 0, 0), bevel=0.012, seg=1))
    P(L.cyl(0.12, 0.04, (sx * 0.95, -5.37, 1.85), "cream_glow", verts=12, rot=(90, 0, 0), bevel=0.0))
P(L.box((2.9, 0.3, 0.3), (0, -5.15, 1.25), "hazard_yellow", bevel=0.08))
for k in range(5):
    P(L.box((0.16, 0.31, 0.31), (-1.2 + k * 0.6, -5.15, 1.25), "rubber", bevel=0.0))
# grille
P(L.box((1.2, 0.05, 0.4), (0, -5.36, 2.15), "dark_metal", bevel=0.03))
for k in range(4):
    P(L.box((1.1, 0.06, 0.04), (0, -5.38, 2.0 + k * 0.1), "steel", bevel=0.0))
# roof light bar and horns
P(L.box((1.8, 0.3, 0.12), (0, -3.6, CAB_TOP + 0.08), "dark_metal", bevel=0.04))
for k in range(4):
    P(L.box((0.3, 0.2, 0.1), (-0.66 + k * 0.44, -3.66, CAB_TOP + 0.16), "amber_light", bevel=0.02))
for sx in (-1, 1):
    P(L.lathe([(0.04, 0.0), (0.06, 0.25), (0.14, 0.45), (0.12, 0.47), (0.0, 0.3)], (sx * 0.6, -3.05, CAB_TOP + 0.1),
              "steel", verts=10, rot=(90, 0, 0)))
P(L.tube([(1.2, -2.8, CAB_TOP), (1.2, -2.8, CAB_TOP + 0.7)], 0.02, "dark_metal", sides=6))
P(L.sphere(0.06, (1.2, -2.8, CAB_TOP + 0.72), "neon_red_glow", seg=8, rings=5))

# ---------------------------------------------------------------- deck and containers
P(L.box((2 * HW - 0.1, 6.5, 0.12), (0, 0.85, HOLD_TOP + 0.04), "dark_metal", bevel=0.04))
for sx in (-1, 1):
    P(L.box((0.08, 6.5, 0.1), (sx * (HW - 0.05), 0.85, HOLD_TOP + 0.15), "hazard_yellow", bevel=0.03))
CW_, CL, CH = 1.45, 2.05, 1.25
slots = [(-0.78, -1.15, "rust", 0), (0.78, -1.15, "cream", 0), (-0.78, 1.0, "sand_panel", 0),
         (0.78, 1.0, "neon_red", 4), (-0.78, 3.15, "teal", -3), (0.78, 3.15, None, 0)]
for (cx, cy, m, tilt) in slots:
    if m is None:
        # empty slot with a couple of loose crates
        P(L.box((0.7, 0.7, 0.6), (cx - 0.1, cy - 0.3, HOLD_TOP + 0.1 + 0.3), "cargo_crate", bevel=0.04, rot=(0, 0, 9)))
        P(L.box((0.55, 0.55, 0.5), (cx + 0.15, cy + 0.55, HOLD_TOP + 0.1 + 0.25), "cargo_crate", bevel=0.04,
                rot=(0, 0, -14)))
        P(L.box((0.4, 0.4, 0.4), (cx - 0.05, cy - 0.25, HOLD_TOP + 0.7 + 0.2), "teal", bevel=0.04, rot=(0, 0, 30)))
        continue
    zc = HOLD_TOP + 0.1 + CH / 2
    P(L.box((CW_, CL, CH), (cx, cy, zc), m, bevel=0.05, seg=2, rot=(0, 0, tilt)))
    # corrugation ribs on the long sides and door bars on the ends
    for sx in (-1, 1):
        for k in range(6):
            P(L.box((0.03, 0.1, CH - 0.16), (cx + sx * (CW_ / 2 + 0.005), cy - CL / 2 + 0.25 + k * 0.31, zc), m,
                    bevel=0.0, rot=(0, 0, tilt)))
    for sy in (-1, 1):
        for k in (-1, 1):
            P(L.box((0.05, 0.04, CH - 0.2), (cx + k * 0.25, cy + sy * (CL / 2 + 0.01), zc), "dark_metal", bevel=0.0,
                    rot=(0, 0, tilt)))
    # corner castings
    for sx in (-1, 1):
        for sy in (-1, 1):
            P(L.box((0.12, 0.12, 0.1), (cx + sx * (CW_ / 2 - 0.05), cy + sy * (CL / 2 - 0.05), HOLD_TOP + 0.15),
                    "dark_metal", bevel=0.02, seg=1))
# tie-down straps across each row
for cy in (-1.15, 1.0, 3.15):
    P(L.box((2 * HW - 0.04, 0.12, 0.03), (0, cy, HOLD_TOP + 0.1 + CH + 0.02), "hazard_yellow", bevel=0.01))
    for sx in (-1, 1):
        P(L.box((0.03, 0.12, CH + 0.05), (sx * (HW - 0.03), cy, HOLD_TOP + 0.1 + CH / 2), "hazard_yellow",
                bevel=0.0))

# ---------------------------------------------------------------- rear engine block and main nozzles
P(L.box((2 * HW - 0.1, 0.9, 1.9), (0, 4.45, 2.0), "dark_metal", bevel=0.12))
for sx in (-1, 1):
    x = sx * 0.78
    P(L.lathe([(0.62, 0.0), (0.66, 0.3), (0.56, 0.55), (0.46, 0.5)], (x, 4.85, 1.85), "dark_metal", verts=18,
              rot=(-90, 0, 0), cap=False))
    P(L.cyl(0.665, 0.12, (x, 5.0, 1.85), "hazard_yellow", verts=18, rot=(90, 0, 0), bevel=0.0, caps=False))
    P(L.cyl(0.46, 0.05, (x, 5.15, 1.85), "teal_glow", verts=16, rot=(90, 0, 0), bevel=0.0))
for sx in (-1, 1):
    P(L.box((0.34, 0.06, 0.2), (sx * 1.2, 4.92, 2.75), "neon_red_glow", bevel=0.03))

# ---------------------------------------------------------------- outboard engine pods
EX, EZ = 3.1, 2.1
EY0, EY1 = 2.35, 5.3
for sx in (-1, 1):
    x = sx * EX
    Ln = EY1 - EY0
    prof = [(0.5, 0.0), (0.66, 0.08), (0.72, 0.35), (0.72, Ln - 0.6), (0.62, Ln - 0.3), (0.55, Ln - 0.25)]
    pod = L.lathe(prof, (x, EY0, EZ), "dark_metal", verts=18, rot=(-90, 0, 0), sharp_angle=40, cap=False)
    L.paint_faces(pod, "hazard_yellow", lambda c, n: c.y < EY0 + 0.4)
    P(pod)
    P(L.cyl(0.73, 0.5, (x, EY0 + 1.3, EZ), "teal", verts=18, rot=(90, 0, 0), bevel=0.0, caps=False))
    P(L.cyl(0.735, 0.14, (x, EY0 + 1.3, EZ), "cream", verts=18, rot=(90, 0, 0), bevel=0.0, caps=False))
    P(L.lathe([(0.52, 0.0), (0.52, 0.25), (0.0, 0.42)], (x, EY0 + 0.05, EZ), "rubber", verts=12, rot=(-90, 0, 0)))
    P(L.lathe([(0.2, 0.0), (0.0, -0.22)], (x, EY0 + 0.26, EZ), "steel", verts=10, rot=(-90, 0, 0)))
    P(L.cyl(0.5, 0.05, (x, EY1 - 0.3, EZ), "teal_glow", verts=16, rot=(90, 0, 0), bevel=0.0))
    # pylon
    P(L.box((EX - HW + 0.2, 1.8, 0.36), (sx * (HW + (EX - HW) / 2), EY0 + 1.5, EZ + 0.1), "teal", bevel=0.08,
            taper=(1.0, 0.75)))
    P(L.box((EX - HW + 0.22, 0.2, 0.37), (sx * (HW + (EX - HW) / 2), EY0 + 1.0, EZ + 0.1), "hazard_yellow",
            bevel=0.04))
    # rust on the pod
    P(L.cyl(0.725, 0.3, (x, EY1 - 1.0, EZ), "rust_stain", verts=18, rot=(90, 0, 0), bevel=0.0, caps=False))

# ---------------------------------------------------------------- landing legs
legs = [((-2.35, -2.6), (-1.2, -2.4)), ((2.35, -2.6), (1.2, -2.4)),
        ((-3.1, 3.7), (-3.1, 3.7)), ((3.1, 3.7), (3.1, 3.7))]
for (fx, fy), (ax, ay) in legs:
    top_z = BELLY + 0.1 if abs(ax) < 2 else EZ - 0.6
    P(L.tube([(ax, ay, top_z), (fx, fy, 0.35)], 0.1, "dark_metal", sides=10))
    P(L.tube([(fx * 0.92 + ax * 0.08, fy, 0.9), (fx, fy, 0.3)], 0.065, "steel", sides=8))
    P(L.cyl(0.36, 0.1, (fx, fy, 0.05), "dark_metal", verts=14, bevel=0.03, seg=1))
    P(L.cyl(0.2, 0.2, (fx, fy, 0.2), "hazard_yellow", verts=12, bevel=0.03, seg=1))
    if abs(ax) < 2:
        P(L.tube([(ax * 0.6, ay + 0.5, BELLY + 0.05), (fx * 0.85, fy + 0.2, 0.55)], 0.05, "dark_metal", sides=8))

# ---------------------------------------------------------------- cargo bay interior, door frame, roll-up door
P(L.box((1.2, DOOR_Y1 - DOOR_Y0 - 0.1, 0.04), (-HW + 0.65, DOOR_C, SILL + 0.02), "steel", bevel=0.0))
P(L.box((1.0, DOOR_Y1 - DOOR_Y0 - 0.2, 0.04), (-HW + 0.8, DOOR_C, LINTEL - 0.04), "cream_glow", bevel=0.0))
P(L.box((0.62, 0.62, 0.6), (-0.6, 0.05, SILL + 0.33), "cargo_crate", bevel=0.04))
P(L.box((0.62, 0.62, 0.6), (-0.65, 1.0, SILL + 0.33), "rust", bevel=0.04, rot=(0, 0, 8)))
P(L.box((0.5, 0.5, 0.45), (-0.62, 0.15, SILL + 0.86), "cream", bevel=0.04, rot=(0, 0, -10)))
for cy in (DOOR_Y0 - 0.07, DOOR_Y1 + 0.07):
    fr = L.frame_from((-HW - 0.012, cy, (SILL + LINTEL) / 2 + 0.04), (0, 0, 1), (0, 1, 0))
    parts += L.hazard_band(fr, LINTEL - SILL + 0.1, 0.14, stripe=0.12, depth=0.01, name="doorframe")
P(L.cyl(0.16, DOOR_Y1 - DOOR_Y0 + 0.3, (-HW - 0.1, DOOR_C, LINTEL + 0.19), "cream", verts=14, rot=(90, 0, 0),
        bevel=0.04, seg=2))
for sy in (-1, 1):
    P(L.cyl(0.18, 0.06, (-HW - 0.1, DOOR_C + sy * (DOOR_Y1 - DOOR_Y0 + 0.3) / 2, LINTEL + 0.19), "dark_metal",
            verts=14, rot=(90, 0, 0), bevel=0.015, seg=1))
P(L.box((0.08, DOOR_Y1 - DOOR_Y0 - 0.02, 0.1), (-HW - 0.06, DOOR_C, LINTEL), "dark_metal", bevel=0.02))

# ---------------------------------------------------------------- fuel port (right side) and logos
FUEL = Vector((HW, 0.6, 1.3))
P(L.cyl(0.2, 0.04, (FUEL.x, FUEL.y, FUEL.z), "hazard_yellow", verts=14, rot=(0, 90, 0), bevel=0.012, seg=1))
P(L.cyl(0.13, 0.06, (FUEL.x + 0.02, FUEL.y, FUEL.z), "dark_metal", verts=12, rot=(0, 90, 0), bevel=0.015, seg=1))
P(L.box((0.03, 0.17, 0.03), (FUEL.x + 0.055, FUEL.y, FUEL.z), "neon_red", bevel=0.008))
P(L.text_mesh("FUEL", 0.14, L.frame_from((HW + 0.004, FUEL.y, FUEL.z + 0.32), (0, 1, 0), (0, 0, 1)), 0.008,
              "dark_metal", name="fueltxt"))
for sx in (-1, 1):
    fr = L.frame_from((sx * (HW + 0.004), 2.75 if sx < 0 else -1.2, 2.5), (0, sx, 0), (0, 0, 1))
    parts += L.planet_logo(fr, 0.2, "cream", "cream", depth=0.006, tilt=-14, gap_mat="teal", name="logo")
# duct tape on the cab door
P(L.prism([[(-0.25, -0.05), (0.25, -0.05), (0.25, 0.05), (-0.25, 0.05)]],
          L.frame_from((-CW - 0.02, -3.0, 1.45), (0, -0.83, 0.55), (0, 0.55, 0.83)), 0.006, "steel"))

body = L.join(parts, ID)


def dents(co):
    for (cx, cy, cz, r, d) in ((-HW, -1.9, 1.4, 0.35, 0.05), (HW, 3.2, 2.4, 0.3, 0.04)):
        dist = (Vector((co.x, co.y, co.z)) - Vector((cx, cy, cz))).length
        if dist < r:
            co.x -= math.copysign(d * (1 - dist / r) ** 2, cx)
    return co


L.deform(body, dents)

# ---------------------------------------------------------------- ramp (separate, hinged at the sill)
HINGE = Vector((-HW + 0.05, DOOR_C, SILL))
RL = 2.1   # foot lands on landing_pad socket.ramp (x = -3.48)
RW = DOOR_Y1 - DOOR_Y0 - 0.12
rparts = []
R = rparts.append
R(L.box((RL, RW, 0.07), (RL / 2, 0, -0.035), "dark_metal", bevel=0.02))
R(L.box((RL - 0.1, RW - 0.24, 0.02), (RL / 2, 0, 0.005), "steel", bevel=0.0))
for k in range(8):
    R(L.box((0.05, RW - 0.3, 0.03), (0.22 + k * (RL - 0.4) / 7, 0, 0.02), "rubber", bevel=0.01, seg=1))
for sv in (-1, 1):
    R(L.box((RL, 0.1, 0.12), (RL / 2, sv * (RW / 2 - 0.05), 0.03), "hazard_yellow", bevel=0.025))
    for k in range(int(RL / 0.3)):
        R(L.box((0.12, 0.104, 0.124), (0.15 + k * 0.3, sv * (RW / 2 - 0.05), 0.03), "rubber", bevel=0.0))
R(L.box((0.12, RW, 0.05), (RL - 0.02, 0, -0.06), "dark_metal", bevel=0.02))
ramp = L.join(rparts, ID + "_ramp")
local = [v.co.copy() for v in ramp.data.vertices]


def lowest(a):
    m = Matrix.Rotation(a, 3, "Y")
    return min((m @ c).z for c in local) + HINGE.z


lo_a, hi_a = 0.0, math.radians(80)
for _ in range(40):
    mid_a = (lo_a + hi_a) / 2
    if lowest(mid_a) > 0.0:
        lo_a = mid_a
    else:
        hi_a = mid_a
ang = lo_a
ramp.data.transform(Matrix.Rotation(math.pi, 4, "Z") @ Matrix.Rotation(ang, 4, "Y"))
FOOT_X = HINGE.x + min(v.co.x for v in ramp.data.vertices)
print("RAMP angle %.1f deg, foot x %.2f" % (math.degrees(ang), FOOT_X))
ramp.location = HINGE
ramp.parent = body

L.socket("ramp", (round(FOOT_X, 2), DOOR_C, 0.0), face=(-1, 0))   # down the ramp, away from the hull
L.socket("fuel", (FUEL.x + 0.08, FUEL.y, FUEL.z), 90)

print("TRIS", L.tri_count())
L.setup_preview(figure=(-4.4, -1.6, 0), az=-38, el=35, lens=45)
L.render_preview(ID)
L.save("ships", ID)
