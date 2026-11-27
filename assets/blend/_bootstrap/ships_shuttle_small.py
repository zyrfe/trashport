# Bootstrap generator for assets/blend/ships/shuttle_small.blend.
# WARNING: re-running this script OVERWRITES shuttle_small.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/ships_shuttle_small.py
#
# A boxy, well-used short-hop shuttle: cream hull with rust-orange stripes,
# wrap-around cockpit glazing, two side engine pods, belly lift nozzles, landing
# skids, and an open cargo bay on the left side (roll-up door rolled up) with a
# ramp down to the ground. Nose toward -Y, origin on the
# ground under the hull centre.
#
# Objects in Export:
#   shuttle_small        hull and everything fixed (one mesh)
#   shuttle_small_ramp   ramp, origin on its hinge, rotate about local Y to raise
#   socket.ramp          on the ground at the foot of the ramp
#   socket.fuel          at the fuel port on the right side of the hull

import math
import os
import sys

from mathutils import Matrix, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "shuttle_small"
L.new_scene()

L.M("exhaust_glow", "#FF8A3D", 0.4, 0.0, emit=2.0)
L.M("cargo_crate", "#B98A55", 0.8, 0.0)

HW = 1.5            # hull half width
BELLY = 0.9
ROOF = 3.3
parts = []
P = parts.append

# ---------------------------------------------------------------- hull
profile = [(-4.3, BELLY), (-4.75, 1.35), (-4.82, 1.9), (-4.45, 2.28), (-3.35, ROOF - 0.05),
           (-3.1, ROOF), (3.9, ROOF), (4.3, 2.9), (4.35, 1.25), (4.0, BELLY)]
hull = L.prism([profile], L.frame_from((-HW, 0, 0), (0, 1, 0), (0, 0, 1)), 2 * HW, "cream", name="hull")


def taper(co):
    if co.y < -3.3:
        co.x *= 1.0 - 0.12 * min(1.0, (-3.3 - co.y) / 1.5)
    return co


L.deform(hull, taper)
L.finish(hull, bevel=0.26, seg=4, angle=25)

# cargo bay cut into the left side
DOOR_Y0, DOOR_Y1 = -0.4, 1.6
SILL, LINTEL = 1.0, 2.95
DOOR_C = (DOOR_Y0 + DOOR_Y1) / 2
cutter = L.box((1.4, DOOR_Y1 - DOOR_Y0, LINTEL - SILL), (-HW - 0.1 + 0.7, DOOR_C, (SILL + LINTEL) / 2),
               "dark_metal", bevel=0.0, name="cutter")
L.boolean_cut(hull, cutter, "dark_metal")
P(hull)


def in_bay(c):
    return -HW + 0.02 < c.x < -0.25 and DOOR_Y0 - 0.05 < c.y < DOOR_Y1 + 0.05 and SILL - 0.05 < c.z < LINTEL + 0.05


def bay_reject(c, n):
    return in_bay(c)


# ---------------------------------------------------------------- paint: stripes, patches, rust
P(L.shell(hull, [((0, 0, 1.68), (0, 0, 1)), ((0, 0, 2.02), (0, 0, -1))], 0.012, "rust", name="stripe",
          reject=bay_reject))
P(L.shell(hull, [((0, 0, 2.1), (0, 0, 1)), ((0, 0, 2.18), (0, 0, -1))], 0.012, "rust", name="stripe2",
          reject=bay_reject))
# dark belly
P(L.shell(hull, [((0, 0, BELLY + 0.12), (0, 0, -1))], 0.008, "dark_metal", name="belly"))
# mismatched replacement plates
P(L.shell(hull, [((HW - 0.05, 0, 0), (1, 0, 0)), ((0, -2.7, 0), (0, 1, 0)), ((0, -1.4, 0), (0, -1, 0)),
                 ((0, 0, 1.15), (0, 0, 1)), ((0, 0, 1.6), (0, 0, -1))], 0.014, "sand_panel", name="patch1"))
P(L.shell(hull, [((-HW + 0.05, 0, 0), (-1, 0, 0)), ((0, 2.3, 0), (0, 1, 0)), ((0, 3.5, 0), (0, -1, 0)),
                 ((0, 0, 1.15), (0, 0, 1)), ((0, 0, 1.62), (0, 0, -1))], 0.014, "teal", name="patch2"))
P(L.shell(hull, [((0, 0, ROOF - 0.05), (0, 0, 1)), ((0, -2.4, 0), (0, 1, 0)), ((0, -1.2, 0), (0, -1, 0)),
                 ((0.2, 0, 0), (1, 0, 0)), ((1.2, 0, 0), (-1, 0, 0))], 0.014, "sand_panel", name="patch3"))
# rust: irregular patches cut with slanted planes
rust_specs = [
    # lower front-left corner of the nose, with a slanted top edge
    [((0, -3.0, 0), (0, -1, 0)), ((0, -3.5, 1.45), (0, -0.4, -1)), ((-0.6, 0, 0), (-1, 0, 0))],
    # rear lower corners
    [((0, 3.3, 0), (0, 1, 0)), ((0, 3.6, 1.5), (0, 0.5, -1)), ((0.4, 0, 0), (1, 0, 0))],
    [((0, 3.5, 0), (0, 1, 0)), ((0, 3.8, 1.4), (0, -0.3, -1)), ((-0.4, 0, 0), (-1, 0, 0))],
    # a streak below the stripe on the nose
    [((0, -4.3, 0), (0, -1, 0)), ((0.75, 0, 0), (1, 0, 0)), ((1.0, 0, 0), (-1, 0, 0)), ((0, 0, 1.25), (0, 0, 1)),
     ((0, 0, 1.66), (0, 0, -1))],
    # around the right engine pylon
    [((HW - 0.05, 0, 0), (1, 0, 0)), ((0, 2.9, 0), (0, 1, 0)), ((0, 3.9, 0), (0, -1, 0)), ((0, 0, 2.3), (0, 0, 1)),
     ((0, 3.4, 2.75), (0, 0.4, -1))],
    # under the left portholes
    [((-HW + 0.05, 0, 0), (-1, 0, 0)), ((0, -2.4, 0), (0, 1, 0)), ((0, -1.6, 0), (0, -1, 0)), ((0, 0, 1.1), (0, 0, 1)),
     ((0, -2.0, 1.55), (0, 0.5, -1))],
]
for i, planes in enumerate(rust_specs):
    P(L.shell(hull, planes, 0.016, "rust_stain", name="rust%d" % i, reject=bay_reject))
# rust streaks running down from the roof edge seams
for i, (y0, sx) in enumerate(((-1.0, -1), (0.0, 1), (2.15, -1), (-2.6, 1), (3.0, 1))):
    P(L.shell(hull, [((sx * (HW - 0.05), 0, 0), (sx, 0, 0)), ((0, y0, 0), (0, 1, 0)), ((0, y0 + 0.12, 0), (0, -1, 0)),
                     ((0, 0, 2.25), (0, 0, 1)), ((0, y0, 3.2), (0, 0.35 * sx, -1))], 0.017, "rust_stain",
              name="streak%d" % i, reject=bay_reject))
# panel seams: thin dark rings around the hull
for i, ys in enumerate((-2.25, 2.02, 3.35)):
    P(L.shell(hull, [((0, ys, 0), (0, 1, 0)), ((0, ys + 0.035, 0), (0, -1, 0))], 0.02, "dark_metal",
              name="seam%d" % i, reject=bay_reject))
# dusty grime along the lower flanks and nose
P(L.shell(hull, [((0, 0, BELLY + 0.1), (0, 0, 1)), ((0, 0, 1.32), (0, 0, -1))], 0.011,
          L.M("hull_grime", "#B7A386", 0.9, 0.0), name="grime", reject=bay_reject))
# rust blooms on the roof and around the door corners
roof_rust = [
    [((0, 0, ROOF - 0.03), (0, 0, 1)), ((0, -3.1, 0), (0, 1, 0)), ((0, -2.5, 0), (0, -1, 0)),
     ((-1.3, 0, 0), (1, 0, 0)), ((-0.5, -2.8, 0), (-1, -0.6, 0))],
    [((0, 0, ROOF - 0.03), (0, 0, 1)), ((0, 3.2, 0), (0, 1, 0)), ((0.3, 0, 0), (1, 0, 0)),
     ((1.3, 0, 0), (-1, 0, 0)), ((0.8, 3.5, 0), (0.5, -1, 0))],
    [((-HW + 0.05, 0, 0), (-1, 0, 0)), ((0, DOOR_Y1 + 0.15, 0), (0, 1, 0)), ((0, DOOR_Y1 + 0.75, 0), (0, -1, 0)),
     ((0, 0, 1.05), (0, 0, 1)), ((0, DOOR_Y1 + 0.15, 1.65), (0, 0.6, -1))],
    [((-HW + 0.05, 0, 0), (-1, 0, 0)), ((0, DOOR_Y0 - 0.65, 0), (0, 1, 0)), ((0, DOOR_Y0 - 0.15, 0), (0, -1, 0)),
     ((0, DOOR_Y0 - 0.15, 2.55), (0, 0.5, 1)), ((0, 0, 3.0), (0, 0, -1))],
]
for i, planes in enumerate(roof_rust):
    P(L.shell(hull, planes, 0.018, "rust_stain", name="rrust%d" % i, reject=bay_reject))
# a duct-tape repair on the left flank
P(L.prism([[(-0.28, -0.05), (0.28, -0.05), (0.28, 0.05), (-0.28, 0.05)]],
          L.frame_from((-HW - 0.02, -0.95, 1.38), (0, -0.83, 0.55), (0, 0.55, 0.83)), 0.006, "steel", name="tape1"))
P(L.prism([[(-0.28, -0.05), (0.28, -0.05), (0.28, 0.05), (-0.28, 0.05)]],
          L.frame_from((-HW - 0.026, -0.95, 1.38), (0, -0.83, -0.55), (0, -0.55, 0.83)), 0.006, "steel", name="tape2"))

# ---------------------------------------------------------------- cockpit glazing
ws0 = Vector((0, -4.45, 2.28))
ws1 = Vector((0, -3.35, ROOF - 0.05))
v_ws = (ws1 - ws0).normalized()
mid = (ws0 + ws1) / 2
fr_ws = L.frame_from(mid + Vector((0, -0.005, 0.005)), (1, 0, 0), v_ws)
ln = (ws1 - ws0).length
panes = [
    [(-0.58, -ln / 2 + 0.17), (0.58, -ln / 2 + 0.17), (0.55, ln / 2 - 0.2), (-0.55, ln / 2 - 0.2)],
    [(0.68, -ln / 2 + 0.17), (1.14, -ln / 2 + 0.17), (1.02, ln / 2 - 0.22), (0.65, ln / 2 - 0.2)],
    [(-0.68, -ln / 2 + 0.17), (-1.14, -ln / 2 + 0.17), (-1.02, ln / 2 - 0.22), (-0.65, ln / 2 - 0.2)],
]
P(L.prism(panes, fr_ws, 0.02, "glass_dark", name="windscreen"))
# glint strips on the glass
P(L.prism([[(-0.45, 0.05), (-0.3, 0.05), (-0.42, 0.3), (-0.57, 0.3)],
           [(0.8, 0.0), (0.9, 0.0), (0.82, 0.25), (0.72, 0.25)]], fr_ws, 0.024, "glass", name="glint"))
# side cockpit windows, portholes and registration. A side frame with u = (0, sx, 0)
# faces outward on both flanks and reads left-to-right from outside.
for sx in (-1, 1):
    fr_side = L.frame_from((sx * (HW + 0.004), 0, 0), (0, sx, 0), (0, 0, 1))
    win = [(-2.35, 2.35), (-3.0, 2.35), (-3.25, 2.7), (-3.25, 2.98), (-2.35, 2.98)]
    P(L.prism([[(y * sx, z) for (y, z) in win]], fr_side, 0.02, "glass_dark", name="sidewin"))
    ys = (-1.95, -1.25) if sx < 0 else (-1.95, -1.25, -0.55, 0.15)
    P(L.prism([L.circle2d(y * sx, 2.62, 0.2, 12) for y in ys], fr_side, 0.02, "dark_metal", name="porthole_rim"))
    P(L.prism([L.circle2d(y * sx, 2.62, 0.14, 12) for y in ys], fr_side, 0.03, "glass_dark", name="porthole"))
    P(L.text_mesh("TP-07", 0.34, L.frame_from((sx * (HW + 0.004), -2.75, 1.42), (0, sx, 0), (0, 0, 1)), 0.012,
                  "dark_metal", name="reg"))

# ---------------------------------------------------------------- nose details
for sx in (-1, 1):
    P(L.cyl(0.15, 0.06, (sx * 0.85, -4.8, 1.62), "dark_metal", verts=12, rot=(90, 0, 0), bevel=0.012, seg=1))
    P(L.cyl(0.11, 0.04, (sx * 0.85, -4.84, 1.62), "cream_glow", verts=12, rot=(90, 0, 0), bevel=0.0))
    # RCS blocks on the roof corners
    P(L.box((0.22, 0.3, 0.16), (sx * 1.2, -3.0, ROOF + 0.05), "dark_metal", bevel=0.04))
    for k in range(2):
        P(L.cyl(0.045, 0.06, (sx * (1.2 + 0.12 * sx), -3.07 + k * 0.14, ROOF + 0.06), "rubber", verts=8,
                rot=(0, 90, 0), bevel=0.0))
P(L.box((2.2, 0.24, 0.22), (0, -4.62, 1.15), "dark_metal", bevel=0.06))     # chin bumper
P(L.box((1.2, 0.1, 0.1), (0, -4.82, 1.95), "dark_metal", bevel=0.03))        # wiper bar under glass

# ---------------------------------------------------------------- roof
P(L.box((1.7, 3.2, 0.36), (0, 0.9, ROOF + 0.16), "cream", bevel=0.14, seg=3))
P(L.box((1.72, 3.22, 0.07), (0, 0.9, ROOF + 0.08), "rust", bevel=0.03))
for k in range(5):
    P(L.box((1.2, 0.08, 0.05), (0, 0.0 + k * 0.22, ROOF + 0.36), "dark_metal", bevel=0.015))
# radar dish on a post
P(L.cyl(0.05, 0.35, (0.4, 2.0, ROOF + 0.5), "dark_metal", verts=8, bevel=0.0))
P(L.lathe([(0.0, 0.0), (0.12, 0.02), (0.3, 0.12), (0.32, 0.14), (0.0, 0.03)], (0.4, 2.0, ROOF + 0.62),
          "cream", verts=14, rot=(-35, 0, 20), sharp_angle=60))
# antenna mast with a beacon
P(L.tube([(-0.5, 1.9, ROOF + 0.3), (-0.5, 1.9, ROOF + 0.75)], 0.02, "dark_metal", sides=6))
P(L.sphere(0.07, (-0.5, 1.9, ROOF + 0.78), "neon_red_glow", seg=8, rings=5))
# tail fin: swept, chunky, rust with a cream tip and a nav light
fin = [(2.7, ROOF), (4.1, ROOF), (4.3, ROOF + 0.8), (3.85, ROOF + 0.8)]
P(L.prism([fin], L.frame_from((-0.09, 0, 0), (0, 1, 0), (0, 0, 1)), 0.18, "rust", bevel=0.06, seg=2))
P(L.prism([[(3.75, ROOF + 0.58), (4.24, ROOF + 0.58), (4.3, ROOF + 0.8), (3.85, ROOF + 0.8)]],
          L.frame_from((-0.095, 0, 0), (0, 1, 0), (0, 0, 1)), 0.19, "cream"))
P(L.sphere(0.06, (0, 4.28, ROOF + 0.82), "neon_red_glow", seg=8, rings=5))

# ---------------------------------------------------------------- rear
for sx in (-1, 1):
    P(L.box((0.3, 0.06, 0.18), (sx * 1.05, 4.36, 2.55), "neon_red_glow", bevel=0.02))
P(L.box((2.4, 0.22, 0.24), (0, 4.3, 1.2), "dark_metal", bevel=0.06))           # rear bumper
P(L.box((1.4, 0.05, 1.0), (0, 4.37, 1.95), "dark_metal", bevel=0.02))          # rear hatch
P(L.box((1.3, 0.06, 0.9), (0, 4.38, 1.95), "cream", bevel=0.02))
P(L.box((0.3, 0.08, 0.06), (0.4, 4.42, 1.75), "steel", bevel=0.015))

# ---------------------------------------------------------------- engine pods
EX, EZ = 2.32, 2.15
EY0, EY1 = 0.6, 4.4
for sx in (-1, 1):
    x = sx * EX
    L_len = EY1 - EY0
    prof = [(0.48, 0.0), (0.64, 0.06), (0.68, 0.3), (0.68, L_len - 0.7), (0.6, L_len - 0.35), (0.52, L_len - 0.3)]
    pod = L.lathe(prof, (x, EY0, EZ), "cream", verts=18, rot=(-90, 0, 0), sharp_angle=40, cap=False)
    L.paint_faces(pod, "rust", lambda c, n: c.y < EY0 + 0.35)
    L.paint_faces(pod, "dark_metal", lambda c, n: c.y > EY1 - 0.72)
    P(pod)
    # orange band and rust on the pod
    P(L.cyl(0.695, 0.3, (x, EY0 + 1.3, EZ), "rust", verts=18, rot=(90, 0, 0), bevel=0.0, caps=False))
    # intake: dark cone spinner inside
    P(L.lathe([(0.5, 0.0), (0.5, 0.25), (0.0, 0.4)], (x, EY0 + 0.05, EZ), "dark_metal", verts=12,
              rot=(-90, 0, 0)))
    P(L.lathe([(0.2, 0.0), (0.0, -0.22)], (x, EY0 + 0.25, EZ), "steel", verts=10, rot=(-90, 0, 0)))
    # nozzle with a warm glow inside
    P(L.lathe([(0.5, 0.0), (0.56, 0.25), (0.48, 0.3), (0.4, 0.1)], (x, EY1 - 0.3, EZ), "dark_metal", verts=16,
              rot=(-90, 0, 0), cap=False))
    P(L.cyl(0.42, 0.05, (x, EY1 - 0.2, EZ), "exhaust_glow", verts=16, rot=(90, 0, 0), bevel=0.0))
    # pylon to the hull
    P(L.box((EX - HW + 0.2, 2.2, 0.32), (sx * (HW + (EX - HW) / 2), EY0 + 1.9, EZ), "dark_metal",
            bevel=0.06, taper=(1.0, 0.8)))
    # stub wing above the pod for a chunky silhouette
    P(L.box((0.9, 1.6, 0.16), (sx * (EX - 0.1), EY0 + 2.1, EZ + 0.72), "cream", bevel=0.06, rot=(0, -sx * 8, 0)))
    P(L.box((0.3, 1.62, 0.17), (sx * (EX + 0.22), EY0 + 2.1, EZ + 0.72 - 0.045), "rust", bevel=0.06,
            rot=(0, -sx * 8, 0)))
    # rust bloom on top of each pod
    P(L.cyl(0.698, 0.22, (x, EY1 - 1.05, EZ), "rust_stain", verts=18, rot=(90, 0, 0), bevel=0.0, caps=False))

# ---------------------------------------------------------------- belly lift nozzles and skids
for sx in (-1, 1):
    for yy in (-3.2, 2.9):
        P(L.cyl(0.26, 0.14, (sx * 0.75, yy, BELLY - 0.04), "dark_metal", verts=12, bevel=0.03, seg=1))
        P(L.cyl(0.18, 0.02, (sx * 0.75, yy, BELLY - 0.115), "exhaust_glow", verts=12, bevel=0.0))
SX = 1.25
for sx in (-1, 1):
    x = sx * SX
    skid = [(x, -3.75, 0.38), (x, -3.55, 0.17), (x, -3.2, 0.09)]
    skid += [(x, y, 0.09) for y in (-2.0, 0.0, 2.0)]
    skid += [(x, 2.75, 0.09), (x, 3.05, 0.19)]
    P(L.tube(skid, 0.085, "dark_metal", sides=10, sharp_angle=60))
    for yy in (-2.3, 1.9):
        P(L.tube([(x, yy, 0.1), (x * 0.82, yy + 0.15, BELLY - 0.02)], 0.07, "dark_metal", sides=8))
        P(L.tube([(x, yy + 0.1, 0.12), (x * 0.86, yy + 0.4, 0.62)], 0.045, "steel", sides=8))
        P(L.box((0.24, 0.3, 0.06), (x, yy, 0.1), "hazard_yellow", bevel=0.02))
    # skid foot pads
    P(L.box((0.3, 0.5, 0.05), (x, -2.3, 0.025), "rubber", bevel=0.015))
    P(L.box((0.3, 0.5, 0.05), (x, 1.9, 0.025), "rubber", bevel=0.015))

# ---------------------------------------------------------------- cargo bay interior and door frame
P(L.box((1.1, DOOR_Y1 - DOOR_Y0 - 0.1, 0.04), (-HW + 0.6, DOOR_C, SILL + 0.02), "steel", bevel=0.0))
P(L.box((0.9, DOOR_Y1 - DOOR_Y0 - 0.2, 0.04), (-HW + 0.75, DOOR_C, LINTEL - 0.04), "cream_glow", bevel=0.0))
# crates
P(L.box((0.62, 0.62, 0.6), (-0.75, 0.05, SILL + 0.33), "cargo_crate", bevel=0.04))
P(L.box((0.64, 0.05, 0.62), (-0.75, 0.05, SILL + 0.33), "rust", bevel=0.01))
P(L.box((0.5, 0.5, 0.45), (-0.8, 0.1, SILL + 0.88), "teal", bevel=0.04, rot=(0, 0, 12)))
P(L.box((0.62, 0.62, 0.6), (-0.75, 1.05, SILL + 0.33), "cargo_crate", bevel=0.04, rot=(0, 0, -6)))
P(L.cyl(0.24, 0.7, (-0.62, 1.35, SILL + 1.0), "hazard_yellow", verts=12, bevel=0.03, seg=1))
# hazard frame around the opening
for (cy, cz, w, hgt) in ((DOOR_Y0 - 0.07, (SILL + LINTEL) / 2 + 0.04, 0.14, LINTEL - SILL + 0.1),
                         (DOOR_Y1 + 0.07, (SILL + LINTEL) / 2 + 0.04, 0.14, LINTEL - SILL + 0.1)):
    fr = L.frame_from((-HW - 0.012, cy, cz), (0, 0, 1), (0, 1, 0))
    parts += L.hazard_band(fr, hgt, w, stripe=0.12, depth=0.01, name="doorframe")
P(L.box((0.06, DOOR_Y1 - DOOR_Y0 + 0.28, 0.12), (-HW - 0.0, DOOR_C, LINTEL + 0.06), "dark_metal", bevel=0.02))

# ---------------------------------------------------------------- fuel port (right side)
FUEL = Vector((HW, 0.95, 1.42))
P(L.cyl(0.19, 0.04, (FUEL.x + 0.0, FUEL.y, FUEL.z), "hazard_yellow", verts=14, rot=(0, 90, 0), bevel=0.012, seg=1))
P(L.cyl(0.12, 0.06, (FUEL.x + 0.02, FUEL.y, FUEL.z), "dark_metal", verts=12, rot=(0, 90, 0), bevel=0.015, seg=1))
P(L.box((0.03, 0.16, 0.03), (FUEL.x + 0.055, FUEL.y, FUEL.z), "neon_red", bevel=0.008))
P(L.text_mesh("FUEL", 0.14, L.frame_from((HW + 0.004, FUEL.y, FUEL.z + 0.3), (0, 1, 0), (0, 0, 1)), 0.008,
              "dark_metal", name="fueltxt"))

# ---------------------------------------------------------------- port logo on both flanks
for sx in (-1, 1):
    ly = 2.65
    fr = L.frame_from((sx * (HW + 0.004), ly, 2.68), (0, sx, 0), (0, 0, 1))
    parts += L.planet_logo(fr, 0.2, "rust", "rust", depth=0.006, tilt=-14, gap_mat="cream", name="logo")

# ---------------------------------------------------------------- roll-up cargo door, open
# The door is rolled up into a drum housing above the opening; its bottom bar
# and handle hang just below the drum.
P(L.cyl(0.17, DOOR_Y1 - DOOR_Y0 + 0.3, (-HW - 0.1, DOOR_C, LINTEL + 0.2), "cream", verts=14, rot=(90, 0, 0),
        bevel=0.04, seg=2))
P(L.cyl(0.175, 0.12, (-HW - 0.1, DOOR_C, LINTEL + 0.2), "rust", verts=14, rot=(90, 0, 0), bevel=0.0, caps=False))
for sy in (-1, 1):
    P(L.cyl(0.19, 0.06, (-HW - 0.1, DOOR_C + sy * (DOOR_Y1 - DOOR_Y0 + 0.3) / 2, LINTEL + 0.2), "dark_metal",
            verts=14, rot=(90, 0, 0), bevel=0.015, seg=1))
P(L.box((0.08, DOOR_Y1 - DOOR_Y0 - 0.02, 0.1), (-HW - 0.06, DOOR_C, LINTEL - 0.0), "dark_metal", bevel=0.02))
P(L.box((0.05, 0.36, 0.05), (-HW - 0.12, DOOR_C, LINTEL - 0.03), "steel", bevel=0.015))

body = L.join(parts, ID)


def dents(co):
    for (cx, cy, cz, r, d) in ((-HW, -1.7, 1.35, 0.35, 0.05), (HW, 3.4, 2.5, 0.3, 0.04), (0.6, 4.3, 2.6, 0.3, 0.04)):
        dist = (Vector((co.x, co.y, co.z)) - Vector((cx, cy, cz))).length
        if dist < r:
            k = d * (1 - dist / r) ** 2
            if abs(cx) >= HW:
                co.x -= math.copysign(k, cx)
            else:
                co.y -= k
    return co


L.deform(body, dents)

# ---------------------------------------------------------------- ramp (separate, hinged at the sill)
HINGE = Vector((-HW + 0.05, DOOR_C, SILL))
RL = 2.2       # ramp length along the deck; the angle is solved below so the foot rests on the ground
RW = DOOR_Y1 - DOOR_Y0 - 0.12
rparts = []
R = rparts.append
# build in ramp space: u along the ramp from hinge (0) to foot (RL), v across (Y), w up from deck
R(L.box((RL, RW, 0.07), (RL / 2, 0, -0.035), "dark_metal", bevel=0.02))
R(L.box((RL - 0.1, RW - 0.24, 0.02), (RL / 2, 0, 0.005), "steel", bevel=0.0))
for k in range(8):
    R(L.box((0.05, RW - 0.3, 0.03), (0.22 + k * (RL - 0.4) / 7, 0, 0.02), "rubber", bevel=0.01, seg=1))
for sv in (-1, 1):
    R(L.box((RL, 0.1, 0.12), (RL / 2, sv * (RW / 2 - 0.05), 0.03), "hazard_yellow", bevel=0.025))
    for k in range(int(RL / 0.3)):
        R(L.box((0.12, 0.104, 0.124), (0.15 + k * 0.3, sv * (RW / 2 - 0.05), 0.03), "rubber", bevel=0.0,
                rot=(0, 0, 0)))
R(L.box((0.12, RW, 0.05), (RL - 0.02, 0, -0.06), "dark_metal", bevel=0.02))
ramp = L.join(rparts, ID + "_ramp")
# Rotate down about the hinge: Ry(+ang) tips +X down toward -Z, and the 180 degree
# turn about Z sends it out toward -X. The angle is solved so the lowest point of
# the ramp just touches the ground. The origin stays on the hinge.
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

# ---------------------------------------------------------------- sockets
L.socket("ramp", (round(FOOT_X, 2), DOOR_C, 0.0), face=(-1, 0))   # down the ramp, away from the hull
L.socket("fuel", (FUEL.x + 0.08, FUEL.y, FUEL.z), 90)

print("TRIS", L.tri_count())
L.setup_preview(figure=(-4.6, -1.4, 0), az=-38, el=35, lens=45)
L.render_preview(ID)
L.save("ships", ID)
