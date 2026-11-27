# Bootstrap generator for assets/blend/ships/star_bus.blend.
# WARNING: re-running this script OVERWRITES star_bus.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/pass3_star_bus.py
#
# The first passenger ship: a long-distance space coach. A long double-deck
# hull in mustard with a cream window band and a red beltline, two rows of
# round passenger portholes a side (warm-lit, a few with heads in them), a
# destination board over the raked windscreen, luggage strapped to a roof
# rack, chunky engine pods on pylons, big wheels in arches as landing gear,
# and a wide folding door on the left with a broad railed ramp for crowds.
# Tired: rust, dents, mismatched panels, a taped porthole, a missing hubcap.
# Nose toward -Y, origin on the ground under the hull centre. Fits 9 x 11 m.
#
# Objects in Export:
#   star_bus           hull and everything fixed (one mesh)
#   star_bus_ramp      ramp, origin on its hinge, rotate about local Y to raise
#   socket.ramp        on the ground at the foot of the ramp, where
#                      shuttle_small's is, so it lands on landing_pad's
#   socket.fuel        at the fuel port on the right side
#
# Emission only on the passenger windows and the engine glow.

import math
import os
import sys

import bmesh
import bpy
from mathutils import Matrix, Vector

HERE = os.path.dirname(os.path.abspath(__file__))
os.environ.setdefault("MESS_TMP", "/tmp/trashport_pass3")
sys.path.insert(0, HERE)
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "star_bus"
L.new_scene()


def flat_text(body, size, frame, mat, lift=0.004, res=2, name="text"):
    """Lettering as a single-sided decal a few mm off the surface: the letter
    faces only, no extruded sides, so it costs a third of text_mesh."""
    cu = bpy.data.curves.new(name, "FONT")
    cu.body = body
    cu.size = size
    cu.align_x = "CENTER"
    cu.align_y = "CENTER"
    cu.resolution_u = res
    tmp = bpy.data.objects.new(name + "_tmp", cu)
    L.export_col().objects.link(tmp)
    dg = bpy.context.evaluated_depsgraph_get()
    me = bpy.data.meshes.new_from_object(tmp.evaluated_get(dg), depsgraph=dg)
    bpy.data.objects.remove(tmp)
    bpy.data.curves.remove(cu)
    o, u, v = frame
    nrm = u.cross(v).normalized()
    bm = bmesh.new()
    bm.from_mesh(me)
    bpy.data.meshes.remove(me)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
    for vv in bm.verts:
        x, y, _z = vv.co
        vv.co = o + u * x + v * y + nrm * lift
    bm.normal_update()
    for f in bm.faces:
        if f.normal.dot(nrm) < 0:
            f.normal_flip()
    ob = L._obj_from_bm(bm, name, mat)
    return L.finish(ob, sharp_angle=30)


def disc(centre, r, normal, mat, n=12, name="disc"):
    """A flat single-sided disc facing `normal` (glow faces, lenses)."""
    nrm = Vector(normal).normalized()
    u = nrm.cross(Vector((0, 0, 1)) if abs(nrm.z) < 0.9 else Vector((1, 0, 0))).normalized()
    v = nrm.cross(u).normalized()
    u = v.cross(nrm)
    return ML.flat([L.circle2d(0, 0, r, n)], L.frame_from(centre, u, v), mat, name=name)

# livery and support colours (name, hex, roughness, metallic, emission)
for name, hexv, rough, metal, emit in (
        ("bus_mustard", "#D39B2C", 0.55, 0.1, 0.0),
        ("bus_red", "#B8322A", 0.5, 0.05, 0.0),
        ("bus_grime", "#A58C5E", 0.92, 0.0, 0.0),
        ("bus_primer", "#8E8B84", 0.85, 0.05, 0.0),
        ("bus_interior", "#E6D9BA", 0.7, 0.0, 0.0),
        ("bus_seat", "#9E3B32", 0.8, 0.0, 0.0),
        ("window_glow", "#FFD98A", 0.4, 0.0, 1.6),
        ("engine_glow", "#8FDBFF", 0.4, 0.0, 3.0),
        ("silhouette", "#2A2630", 0.85, 0.0, 0.0),
        ("lug_brown", "#7A4E32", 0.75, 0.0, 0.0),
        ("lug_purple", "#7B5AA6", 0.7, 0.0, 0.0),
        ("lug_green", "#6F8F3A", 0.7, 0.0, 0.0),
        ("lug_red", "#C24A3A", 0.7, 0.0, 0.0),
        ("tarp", "#B8A27A", 0.95, 0.0, 0.0),
        ("tape", "#9EA3A8", 0.6, 0.1, 0.0),
        ("egg", "#E9E2C8", 0.5, 0.0, 0.0),
        ("egg_spot", "#7FA36A", 0.6, 0.0, 0.0)):
    L.M(name, hexv, rough, metal, emit)

HW = 1.75          # hull half width
BELLY = 0.75
ROOF = 4.0
parts = []
P = parts.append

# ---------------------------------------------------------------- hull
profile = [(-4.6, BELLY), (-5.05, 1.08), (-5.2, 1.55), (-5.2, 2.15), (-4.78, 3.35), (-4.72, 3.45),
           (-4.62, 3.9), (-4.45, ROOF), (4.35, ROOF), (4.8, 3.65), (4.95, 1.25), (4.65, BELLY)]
hull = L.prism([profile], L.frame_from((-HW, 0, 0), (0, 1, 0), (0, 0, 1)), 2 * HW, "bus_mustard", name="hull")


def taper(co):
    if co.y < -4.3:
        co.x *= 1.0 - 0.06 * min(1.0, (-4.3 - co.y) / 0.9)
    return co


def split_taper(ob):
    """Cut the mesh where the taper starts, then taper it. The taper is linear
    in y, so each side of the cut stays planar and big n-gons (the flanks)
    triangulate cleanly instead of warping."""
    bm = bmesh.new()
    bm.from_mesh(ob.data)
    bmesh.ops.bisect_plane(bm, geom=bm.verts[:] + bm.edges[:] + bm.faces[:], plane_co=(0, -4.3, 0),
                           plane_no=(0, 1, 0))
    bm.to_mesh(ob.data)
    bm.free()
    return L.deform(ob, taper)


split_taper(hull)
L.finish(hull, bevel=0.32, seg=4, angle=25)

# wide door on the left, centred where the other ships' doors are (y 0.6)
DOOR_Y0, DOOR_Y1 = -0.65, 1.85
SILL, LINTEL = 1.0, 3.1
DOOR_C = (DOOR_Y0 + DOOR_Y1) / 2
cutter = L.box((1.6, DOOR_Y1 - DOOR_Y0, LINTEL - SILL), (-HW - 0.1 + 0.8, DOOR_C, (SILL + LINTEL) / 2),
               "bus_interior", bevel=0.0, name="cutter")
L.boolean_cut(hull, cutter, "bus_interior")
# wheel arches: one transverse cut per axle (reads as arches from outside)
AXLES = (-3.25, 2.65, 3.8)
WR, WZ = 0.5, 0.5          # wheel radius, axle height
for ay in AXLES:
    c = L.cyl(WR + 0.12, 2 * HW + 0.4, (0, ay, WZ), "dark_metal", verts=20, rot=(0, 90, 0), bevel=0.0,
              name="arch_cut")
    L.boolean_cut(hull, c, "dark_metal")
P(hull)


def in_door(c):
    return -HW + 0.02 < c.x < 0.0 and DOOR_Y0 - 0.05 < c.y < DOOR_Y1 + 0.05 and SILL - 0.05 < c.z < LINTEL + 0.05


def in_arch(c):
    return any((c.y - ay) ** 2 + (c.z - WZ) ** 2 < (WR + 0.125) ** 2 for ay in AXLES) and c.z < 1.2


def skip(c, n):
    """Paint stays off the door recess and the wheel wells. A flank n-gon can
    have its centre inside the door box, so only faces that do not face
    outward are dropped."""
    return (in_door(c) and n.x > -0.7) or (in_arch(c) and abs(n.x) < 0.7)


# ---------------------------------------------------------------- paint: livery bands
P(L.shell(hull, [((0, 0, 1.78), (0, 0, 1)), ((0, 0, 3.72), (0, 0, -1))], 0.012, "cream", name="band",
          reject=skip))
P(L.shell(hull, [((0, 0, 1.64), (0, 0, 1)), ((0, 0, 1.78), (0, 0, -1))], 0.014, "bus_red", name="belt",
          reject=skip))
P(L.shell(hull, [((0, 0, 2.73), (0, 0, 1)), ((0, 0, 2.8), (0, 0, -1)), ((0, -4.5, 0), (0, 1, 0))], 0.02,
          "bus_red", name="pin", reject=skip))
P(L.shell(hull, [((0, 0, BELLY + 0.1), (0, 0, -1))], 0.008, "dark_metal", name="belly", reject=skip))
P(L.shell(hull, [((0, 0, BELLY + 0.09), (0, 0, 1)), ((0, 0, 1.22), (0, 0, -1))], 0.011, "bus_grime", name="grime",
          reject=skip))
# mismatched replacement panels and rust
patches = [
    ("bus_primer", [((HW - 0.05, 0, 0), (1, 0, 0)), ((0, -0.9, 0), (0, 1, 0)), ((0, 0.1, 0), (0, -1, 0)),
                    ((0, 0, 0.95), (0, 0, 1)), ((0, 0, 1.6), (0, 0, -1))]),
    ("teal", [((-HW + 0.05, 0, 0), (-1, 0, 0)), ((0, 2.05, 0), (0, 1, 0)), ((0, 2.75, 0), (0, -1, 0)),
              ((0, 0, 2.9), (0, 0, 1)), ((0, 0, 3.66), (0, 0, -1))]),
    ("bus_mustard", [((HW - 0.05, 0, 0), (1, 0, 0)), ((0, 3.05, 0), (0, 1, 0)), ((0, 4.3, 0), (0, -1, 0)),
                     ((0, 0, 2.85), (0, 0, 1)), ((0, 0, 3.66), (0, 0, -1))]),
    ("rust_stain", [((0, -4.45, 0), (0, -1, 0)), ((0, -4.9, 1.5), (0, -0.4, -1)), ((0.3, 0, 0), (1, 0, 0))]),
    ("rust_stain", [((0, 4.5, 0), (0, 1, 0)), ((0, 4.8, 1.55), (0, 0.5, -1)), ((-0.6, 0, 0), (-1, 0, 0))]),
    ("rust_stain", [((-HW + 0.05, 0, 0), (-1, 0, 0)), ((0, -2.55, 0), (0, 1, 0)), ((0, -2.0, 0), (0, -1, 0)),
                    ((0, 0, 0.9), (0, 0, 1)), ((0, -2.3, 1.42), (0, 0.6, -1)), ((0, -2.1, 1.3), (0, -0.9, -1))]),
    ("rust_stain", [((HW - 0.05, 0, 0), (1, 0, 0)), ((0, 0.4, 0), (0, 1, 0)), ((0, 1.2, 0), (0, -1, 0)),
                    ((0, 0, 3.75), (0, 0, 1)), ((0, 0.8, 3.95), (0, 0.4, -1))]),
    ("rust_stain", [((0, 0, ROOF - 0.03), (0, 0, 1)), ((0, -4.2, 0), (0, 1, 0)), ((0, -3.6, 0), (0, -1, 0)),
                    ((0.4, 0, 0), (1, 0, 0)), ((1.4, -3.9, 0), (-1, -0.6, 0))]),
]
for i, (m, planes) in enumerate(patches):
    P(L.shell(hull, planes, 0.016 + 0.001 * i, m, name="patch%d" % i, reject=skip))
# rust streaks running down from the window band
for i, (y0, sx) in enumerate(((-2.3, -1), (-0.2, 1), (2.5, 1), (-3.6, 1), (3.4, -1), (1.55, 1))):
    P(L.shell(hull, [((sx * (HW - 0.05), 0, 0), (sx, 0, 0)), ((0, y0, 0), (0, 1, 0)), ((0, y0 + 0.1, 0), (0, -1, 0)),
                     ((0, 0, 1.0), (0, 0, 1)), ((0, y0, 1.85), (0, 0.3 * sx, -1))], 0.019, "rust_stain",
              name="streak%d" % i, reject=skip))
# panel seams
for i, ys in enumerate((-3.9, -1.0, 2.05, 4.3)):
    P(L.shell(hull, [((0, ys, 0), (0, 1, 0)), ((0, ys + 0.035, 0), (0, -1, 0))], 0.022, "dark_metal",
              name="seam%d" % i, reject=skip))

# ---------------------------------------------------------------- windscreen, side cockpit windows
ws0 = Vector((0, -5.2, 2.15))
ws1 = Vector((0, -4.78, 3.35))
v_ws = (ws1 - ws0).normalized()
fr_ws = L.frame_from((ws0 + ws1) / 2 + Vector((0, -0.008, 0.003)), (1, 0, 0), v_ws)
ln = (ws1 - ws0).length
P(L.prism([[(-1.38, -ln / 2 + 0.16), (-0.07, -ln / 2 + 0.16), (-0.07, ln / 2 - 0.18), (-1.3, ln / 2 - 0.18)],
           [(1.38, -ln / 2 + 0.16), (0.07, -ln / 2 + 0.16), (0.07, ln / 2 - 0.18), (1.3, ln / 2 - 0.18)]],
          fr_ws, 0.02, "glass_dark", name="windscreen"))
P(L.prism([[(-0.75, -0.2), (-0.58, -0.2), (-0.72, 0.3), (-0.89, 0.3)],
           [(0.62, -0.25), (0.72, -0.25), (0.6, 0.15), (0.5, 0.15)]], fr_ws, 0.024, "glass", name="glint"))
# wipers parked at the bottom of the screen
for sx in (-1, 1):
    P(L.box((0.9, 0.04, 0.03), (sx * 0.62, -5.21, 2.33), "rubber", bevel=0.01, rot=(-20, 0, sx * 6)))
for sx in (-1, 1):
    fr_side = L.frame_from((sx * (HW + 0.004), 0, 0), (0, sx, 0), (0, 0, 1))
    win = [(-3.95, 2.3), (-4.6, 2.3), (-4.88, 2.8), (-4.88, 3.25), (-3.95, 3.25)]
    sw = L.prism([[(y * sx, z) for (y, z) in win]], fr_side, 0.02, "glass_dark", name="sidewin")
    P(split_taper(sw))
    P(flat_text("SB-12", 0.3, L.frame_from((sx * (HW + 0.004), -4.2, 1.35), (0, sx, 0), (0, 0, 1)), "dark_metal",
                name="reg"))

# ---------------------------------------------------------------- destination board over the cockpit
tilt = math.degrees(math.atan2(0.1, 0.47))
fr_up = Vector((0, math.sin(math.radians(tilt)), math.cos(math.radians(tilt))))
board_c = Vector((0, -4.69, 3.67))
P(L.box((2.6, 0.1, 0.42), tuple(board_c), "dark_metal", bevel=0.03, rot=(-tilt, 0, 0)))
P(L.box((2.44, 0.1, 0.3), tuple(board_c + Vector((0, -0.012, 0))), "rubber", bevel=0.0, rot=(-tilt, 0, 0)))
fr_board = L.frame_from(board_c + Vector((0, -0.064, 0.0)) + fr_up * 0.0, (1, 0, 0), fr_up)
P(flat_text("TRASHPORT", 0.22, fr_board, "hazard_yellow", lift=0.002, name="dest"))
P(flat_text("7", 0.2, L.frame_from(board_c + Vector((-1.05, -0.064, 0.0)), (1, 0, 0), fr_up), "hazard_yellow",
            lift=0.002, name="route"))

# ---------------------------------------------------------------- nose: lights, grille, bumper, badge
for sx in (-1, 1):
    for k, dx in enumerate((1.12, 0.78)):
        P(L.cyl(0.15, 0.07, (sx * dx, -5.2, 1.82), "steel", verts=12, rot=(90, 0, 0), bevel=0.0))
        P(disc((sx * dx, -5.2365, 1.82), 0.11, (0, -1, 0), "cream"))
    P(L.box((0.26, 0.05, 0.1), (sx * 1.25, -5.19, 2.05), "hazard_yellow", bevel=0.015))
P(L.box((0.9, 0.06, 0.4), (0, -5.21, 1.7), "dark_metal", bevel=0.03))
for k in range(4):
    P(L.box((0.84, 0.06, 0.035), (0, -5.24, 1.55 + k * 0.1), "steel", bevel=0.0))
P(L.box((3.3, 0.32, 0.3), (0, -5.12, 1.15), "dark_metal", bevel=0.08))
for k in range(6):
    P(L.box((0.18, 0.33, 0.31), (-1.25 + k * 0.5, -5.12, 1.15), "hazard_yellow", bevel=0.0))
badge = L.frame_from((0, -5.245, 2.02), (1, 0, 0), (0, 0, 1))
P(L.prism([L.circle2d(0, 0, 0.13, 16)], badge, 0.012, "bus_red", name="badge"))
star = []
for i in range(10):
    a = math.radians(90 + 36 * i)
    r = 0.1 if i % 2 == 0 else 0.042
    star.append((r * math.cos(a), r * math.sin(a)))
P(L.prism([star], L.frame_from((0, -5.257, 2.02), (1, 0, 0), (0, 0, 1)), 0.008, "cream", name="star"))

# ---------------------------------------------------------------- passenger portholes, two decks
ROW_Z = (2.1, 3.35)
WIN_R = (0.27, 0.25)
SLOTS = [-3.5 + 0.92 * i for i in range(9)]
HEADS = {(1, 0, 2): "round", (1, 1, 4): "antennae", (-1, 0, 1): "horns", (-1, 1, 3): "tall",
         (1, 1, 7): "ears", (-1, 1, 6): "round", (1, 0, 6): "spiky"}
TAPED = (1, 0, 4)


def head_outline(kind, R):
    """Silhouette polygons inside a window of radius R: shoulders, a head and
    whatever the passenger has on top of it."""
    sh = [(0.95 * R * math.cos(math.radians(a)), 0.95 * R * math.sin(math.radians(a))) for a in range(205, 340, 15)]
    sh += [(0.5 * R, -0.42 * R), (0.28 * R, -0.3 * R), (-0.28 * R, -0.3 * R), (-0.5 * R, -0.42 * R)]
    polys = [sh]
    hz, hr = 0.02 * R, 0.33 * R
    if kind == "tall":
        hz, hr = 0.05 * R, 0.28 * R
    polys.append(L.circle2d(0, hz, hr, 12, ry=hr * 1.12))
    if kind == "antennae":
        for s in (-1, 1):
            polys.append([(s * 0.1 * R, hz + 0.25 * R), (s * 0.16 * R, hz + 0.26 * R), (s * 0.4 * R, hz + 0.66 * R),
                          (s * 0.34 * R, hz + 0.68 * R)])
            polys.append(L.circle2d(s * 0.38 * R, hz + 0.7 * R, 0.08 * R, 6))
    elif kind == "horns":
        for s in (-1, 1):
            polys.append([(s * 0.18 * R, hz + 0.22 * R), (s * 0.32 * R, hz + 0.14 * R), (s * 0.5 * R, hz + 0.62 * R)])
    elif kind == "tall":
        polys.append([(-0.22 * R, hz + 0.22 * R), (0.22 * R, hz + 0.22 * R), (0.06 * R, hz + 0.8 * R),
                      (-0.06 * R, hz + 0.8 * R)])
    elif kind == "ears":
        for s in (-1, 1):
            polys.append(L.circle2d(s * 0.36 * R, hz + 0.22 * R, 0.14 * R, 8, ry=0.22 * R, rot=s * -25))
    elif kind == "spiky":
        for k in range(5):
            a = math.radians(40 + 25 * k)
            b = math.radians(40 + 25 * k + 9)
            polys.append([(hr * 0.9 * math.cos(a - 0.15), hz + hr * 0.9 * math.sin(a - 0.15)),
                          (hr * 1.75 * math.cos(b), hz + hr * 1.75 * math.sin(b)),
                          (hr * 0.9 * math.cos(a + 0.2), hz + hr * 0.9 * math.sin(a + 0.2))])
    return polys


for sx in (-1, 1):
    fr_side = L.frame_from((sx * (HW + 0.004), 0, 0), (0, sx, 0), (0, 0, 1))
    rims, glass = [], []
    for row, (z, R) in enumerate(zip(ROW_Z, WIN_R)):
        for i, y in enumerate(SLOTS):
            if sx < 0 and row == 0 and DOOR_Y0 - R - 0.12 < y < DOOR_Y1 + R + 0.12:
                continue
            rims.append(L.circle2d(y * sx, z, R, 12))
            glass.append(L.circle2d(y * sx, z, R * 0.76, 12))
            kind = HEADS.get((sx, row, i))
            if kind:
                fr_h = L.frame_from((sx * (HW + 0.004 + 0.026), 0, 0), (0, sx, 0), (0, 0, 1))
                polys = [[(y * sx + px, z + pz) for (px, pz) in poly] for poly in head_outline(kind, R * 0.76)]
                P(ML.flat(polys, fr_h, "silhouette", name="head"))
            if (sx, row, i) == TAPED:
                for a in (35, -35):
                    ca, sa = math.cos(math.radians(a)), math.sin(math.radians(a))
                    fr_t = L.frame_from((sx * (HW + 0.04), y, z), (0, sx * ca, sa), (0, -sx * sa, ca))
                    P(L.prism([[(-R * 0.95, -0.035), (R * 0.95, -0.035), (R * 0.95, 0.035), (-R * 0.95, 0.035)]],
                              fr_t, 0.004, "tape", name="tape"))
    P(L.prism(rims, fr_side, 0.022, "dark_metal", name="rim"))
    P(ML.flat(glass, L.frame_from((sx * (HW + 0.004 + 0.024), 0, 0), (0, sx, 0), (0, 0, 1)), "window_glow",
              name="porthole"))
# rear upper-deck window
fr_back = L.frame_from((0, 4.79 + 0.04, 3.2), (-1, 0, 0), (0, -0.12, 0.99))
P(L.prism([[(-1.0, -0.22), (1.0, -0.22), (0.95, 0.22), (-0.95, 0.22)]], fr_back, 0.02, "dark_metal", name="rwrim"))
fr_back2 = L.frame_from(Vector((0, 4.79 + 0.04, 3.2)) + Vector((0, 0.024 * 0.99, 0.024 * 0.12)), (-1, 0, 0),
                        (0, -0.12, 0.99))
P(ML.flat([[(-0.92, -0.16), (0.92, -0.16), (0.88, 0.16), (-0.88, 0.16)]], fr_back2, "window_glow", name="rwin"))

# ---------------------------------------------------------------- company lettering
for sx in (-1, 1):
    P(flat_text("STAR BUS", 0.3, L.frame_from((sx * (HW + 0.004), -1.75, 1.3), (0, sx, 0), (0, 0, 1)), "bus_red",
                name="name"))

# ---------------------------------------------------------------- door frame, folding doors, interior
for cy in (DOOR_Y0 - 0.07, DOOR_Y1 + 0.07):
    fr = L.frame_from((-HW - 0.012, cy, (SILL + LINTEL) / 2 + 0.04), (0, 0, 1), (0, 1, 0))
    parts += L.hazard_band(fr, LINTEL - SILL + 0.1, 0.14, stripe=0.12, depth=0.01, name="doorframe")
P(L.box((0.08, DOOR_Y1 - DOOR_Y0 + 0.28, 0.14), (-HW - 0.01, DOOR_C, LINTEL + 0.07), "dark_metal", bevel=0.02))
# two folded leaves at each end of the opening, mustard with glass tops
for (yy, s) in ((DOOR_Y0 + 0.05, 1), (DOOR_Y1 - 0.05, -1)):
    for k, ang in enumerate((-55, 55)):
        cyy = yy + s * (0.08 + 0.16 * k)
        cx = -HW + 0.18 - 0.06 * k
        P(L.box((0.035, 0.32, LINTEL - SILL - 0.08), (cx, cyy, (SILL + LINTEL) / 2), "bus_mustard", bevel=0.01,
                rot=(0, 0, s * ang)))
        P(L.box((0.04, 0.22, 0.7), (cx, cyy, LINTEL - 0.5), "glass_dark", bevel=0.0, rot=(0, 0, s * ang)))
# floor, steps up to the deck, a grab pole and the first seats
P(L.box((1.5, DOOR_Y1 - DOOR_Y0 - 0.05, 0.05), (-HW + 0.75, DOOR_C, SILL + 0.025), "steel", bevel=0.0))
P(L.box((0.35, 1.1, 0.2), (-0.35, DOOR_C + 0.55, SILL + 0.1), "dark_metal", bevel=0.02))
P(L.box((0.03, 1.1, 0.04), (-0.53, DOOR_C + 0.55, SILL + 0.2), "hazard_yellow", bevel=0.0))
P(L.cyl(0.03, LINTEL - SILL, (-HW + 0.5, DOOR_C - 0.15, (SILL + LINTEL) / 2), "steel", verts=8, bevel=0.0))
for k, yy in enumerate((DOOR_Y0 + 0.35, DOOR_C - 0.45)):
    P(L.box((0.7, 0.14, 0.6), (-0.6, yy, SILL + 0.75), "bus_seat", bevel=0.05, seg=1))
    P(L.box((0.7, 0.45, 0.12), (-0.6, yy + 0.25, SILL + 0.45), "bus_seat", bevel=0.04, seg=1))
P(L.box((0.05, DOOR_Y1 - DOOR_Y0 - 0.2, 0.5), (-0.3, DOOR_C, LINTEL - 0.35), "cream", bevel=0.0))   # luggage shelf

# ---------------------------------------------------------------- fuel port (right side)
FUEL = Vector((HW, 1.2, 1.42))
P(L.cyl(0.2, 0.04, (FUEL.x, FUEL.y, FUEL.z), "hazard_yellow", verts=14, rot=(0, 90, 0), bevel=0.012, seg=1))
P(L.cyl(0.13, 0.06, (FUEL.x + 0.02, FUEL.y, FUEL.z), "dark_metal", verts=12, rot=(0, 90, 0), bevel=0.015, seg=1))
P(L.box((0.03, 0.17, 0.03), (FUEL.x + 0.055, FUEL.y, FUEL.z), "neon_red", bevel=0.008))
P(flat_text("FUEL", 0.14, L.frame_from((HW + 0.004, FUEL.y, FUEL.z + 0.32), (0, 1, 0), (0, 0, 1)), "dark_metal",
            name="fueltxt"))

# ---------------------------------------------------------------- wheels as landing gear
for i, ay in enumerate(AXLES):
    for sx in (-1, 1):
        x = sx * (HW - 0.22)
        tire = [(0.33, -0.17), (0.45, -0.18), (WR, -0.09), (WR, 0.09), (0.45, 0.18), (0.33, 0.17)]
        P(L.lathe(tire, (x, ay, WZ), "rubber", verts=14, rot=(0, 90, 0), cap=False, sharp_angle=55))
        P(L.cyl(0.34, 0.3, (x, ay, WZ), "bus_mustard", verts=14, rot=(0, 90, 0), bevel=0.0))
        if (i, sx) != (1, 1):        # one hubcap lost somewhere along the way
            P(L.cyl(0.24, 0.04, (x + sx * 0.16, ay, WZ), "steel", verts=12, rot=(0, 90, 0), bevel=0.0))
            P(disc((x + sx * 0.181, ay, WZ), 0.07, (sx, 0, 0), "bus_red", n=8))
        else:
            for k in range(5):
                a = 2 * math.pi * k / 5
                P(L.cyl(0.025, 0.06, (x + sx * 0.16, ay + 0.17 * math.cos(a), WZ + 0.17 * math.sin(a)),
                        "steel", verts=6, rot=(0, 90, 0), bevel=0.0))
        # strut and shock into the arch
        P(L.tube([(x, ay, WZ), (x * 0.8, ay, WZ + 0.65)], 0.07, "dark_metal", sides=8))
        P(L.tube([(x * 0.9, ay + 0.15, WZ + 0.1), (x * 0.75, ay + 0.2, WZ + 0.62)], 0.045, "hazard_yellow", sides=6))
# mud flaps behind the rear wheels
for sx in (-1, 1):
    P(L.box((0.04, 0.03, 0.42), (sx * (HW - 0.12), AXLES[2] + 0.66, 0.42), "rubber", bevel=0.01))
# belly lift nozzles
for sx in (-1, 1):
    for yy in (-1.8, 1.0):
        P(L.cyl(0.28, 0.14, (sx * 0.8, yy, BELLY - 0.04), "dark_metal", verts=12, bevel=0.03, seg=1))
        P(disc((sx * 0.8, yy, BELLY - 0.111), 0.2, (0, 0, -1), "engine_glow"))

# ---------------------------------------------------------------- engine pods
EX, EZ = 2.85, 2.75
EY0, EY1 = 2.25, 5.3
for sx in (-1, 1):
    x = sx * EX
    Ln = EY1 - EY0
    prof = [(0.5, 0.0), (0.72, 0.08), (0.82, 0.38), (0.82, Ln - 0.75), (0.72, Ln - 0.38), (0.62, Ln - 0.3)]
    pod = L.lathe(prof, (x, EY0, EZ), "cream", verts=18, rot=(-90, 0, 0), sharp_angle=40, cap=False)
    L.paint_faces(pod, "bus_mustard", lambda c, n: c.y < EY0 + 0.4)
    L.paint_faces(pod, "dark_metal", lambda c, n: c.y > EY1 - 0.78)
    P(pod)
    P(L.cyl(0.835, 0.34, (x, EY0 + 1.15, EZ), "bus_red", verts=18, rot=(90, 0, 0), bevel=0.0, caps=False))
    P(L.cyl(0.828, 0.26, (x, EY1 - 1.15, EZ), "rust_stain", verts=18, rot=(90, 0, 0), bevel=0.0, caps=False))
    P(L.lathe([(0.52, 0.0), (0.52, 0.25), (0.0, 0.42)], (x, EY0 + 0.05, EZ), "dark_metal", verts=12,
              rot=(-90, 0, 0)))
    P(L.lathe([(0.2, 0.0), (0.0, -0.24)], (x, EY0 + 0.26, EZ), "steel", verts=10, rot=(-90, 0, 0)))
    P(L.lathe([(0.6, 0.0), (0.66, 0.25), (0.56, 0.32), (0.46, 0.1)], (x, EY1 - 0.3, EZ), "dark_metal", verts=16,
              rot=(-90, 0, 0), cap=False))
    P(disc((x, EY1 - 0.2, EZ), 0.5, (0, 1, 0), "engine_glow", n=16))
    # pylon to the hull and a fin on top
    P(L.box((EX - HW + 0.2, 2.1, 0.38), (sx * (HW + (EX - HW) / 2), EY0 + 1.6, EZ - 0.02), "bus_mustard",
            bevel=0.08, taper=(1.0, 0.75)))
    P(L.box((EX - HW + 0.22, 0.16, 0.39), (sx * (HW + (EX - HW) / 2), EY0 + 1.05, EZ - 0.02), "bus_red", bevel=0.04))
    P(L.prism([[(EY0 + 1.3, EZ + 0.72), (EY1 - 0.5, EZ + 0.72), (EY1 - 0.2, EZ + 1.35), (EY1 - 0.75, EZ + 1.35)]],
              L.frame_from((x - 0.06, 0, 0), (0, 1, 0), (0, 0, 1)), 0.12, "bus_red", bevel=0.04, seg=2))
# main engine block and twin nozzles at the back, under the rear window
P(L.box((2.4, 0.5, 1.2), (0, 4.95, 1.75), "dark_metal", bevel=0.1))
for sx in (-1, 1):
    P(L.lathe([(0.36, 0.0), (0.4, 0.22), (0.32, 0.28), (0.26, 0.1)], (sx * 0.6, 5.15, 1.72), "steel", verts=14,
              rot=(-90, 0, 0), cap=False))
    P(disc((sx * 0.6, 5.3, 1.72), 0.29, (0, 1, 0), "engine_glow", n=14))

# ---------------------------------------------------------------- rear: lights, bumper, ladder, spare wheel


def rear_y(z):
    """The rear face (between the bevels) leans back toward the top."""
    return 4.8 + (3.65 - z) / 2.4 * 0.15


for sx in (-1, 1):
    P(L.box((0.28, 0.06, 0.5), (sx * 1.25, rear_y(2.55) + 0.012, 2.55), "neon_red", bevel=0.03))
    P(L.box((0.2, 0.06, 0.14), (sx * 1.25, rear_y(2.18) + 0.012, 2.18), "hazard_yellow", bevel=0.02))
P(L.box((3.3, 0.3, 0.28), (0, 4.95, 1.1), "dark_metal", bevel=0.08))
# ladder up the back to the roof rack (right of centre)
LX = 1.05
for sx in (-1, 1):
    P(L.tube([(LX + sx * 0.2, 4.93, 2.15), (LX + sx * 0.2, 4.84, 3.7), (LX + sx * 0.2, 4.45, 4.25)], 0.025,
             "steel", sides=6))
for k in range(6):
    z = 2.3 + k * 0.25
    P(L.cyl(0.018, 0.4, (LX, 4.93 - 0.06 * (z - 2.15) / 1.55, z), "steel", verts=6, rot=(0, 90, 0), bevel=0.0))
for z in (2.3, 3.45):
    P(L.box((0.5, rear_y(z) - 4.9 + 0.1, 0.05), (LX, (rear_y(z) + 4.93) / 2, z), "dark_metal", bevel=0.0))
# spare wheel hung on the back, left of the ladder
P(L.lathe([(0.24, -0.11), (0.33, -0.12), (0.38, -0.05), (0.38, 0.05), (0.33, 0.12), (0.24, 0.11)],
          (-1.0, 4.98, 3.05), "rubber", verts=14, rot=(90, 0, 0), cap=False, sharp_angle=55))
P(L.cyl(0.25, 0.2, (-1.0, 4.98, 3.05), "bus_mustard", verts=12, rot=(90, 0, 0), bevel=0.0))
P(L.box((0.12, 0.15, 0.12), (-1.0, 4.9, 3.05), "dark_metal", bevel=0.02))

# ---------------------------------------------------------------- roof: rack and luggage
RZ = ROOF + 0.04
P(L.box((1.1, 0.7, 0.28), (0.95, -3.95, RZ + 0.12), "cream", bevel=0.08))          # AC pod over the cab
for k in range(4):
    P(L.box((0.8, 0.06, 0.03), (0.95, -4.15 + k * 0.13, RZ + 0.27), "dark_metal", bevel=0.0))
P(L.tube([(-1.3, -3.9, RZ), (-1.3, -3.9, RZ + 0.75)], 0.02, "dark_metal", sides=6))  # antenna
P(L.sphere(0.06, (-1.3, -3.9, RZ + 0.78), "neon_red", seg=8, rings=5))
RX, RY0, RY1, RH = 1.5, -3.35, 3.9, 0.34
rail = [(-RX, RY0, RZ + RH), (RX, RY0, RZ + RH), (RX, RY1, RZ + RH), (-RX, RY1, RZ + RH)]
P(L.tube(rail + [rail[0]], 0.035, "dark_metal", sides=6))
for (px, py) in [(sx * RX, y) for sx in (-1, 1) for y in (RY0, -1.5, 0.4, 2.2, RY1)]:
    P(L.cyl(0.03, RH, (px, py, RZ + RH / 2), "dark_metal", verts=6, bevel=0.0))
for y in (-2.4, -0.5, 1.3, 3.0):
    P(L.box((2 * RX, 0.06, 0.04), (0, y, RZ + 0.04), "steel", bevel=0.0))
LZ = RZ + 0.08
bags = [
    # suitcases: (size, centre, colour, yaw)
    ((0.85, 0.6, 0.32), (-0.7, -2.85, LZ + 0.16), "teal", 4),
    ((0.7, 0.5, 0.28), (-0.65, -2.8, LZ + 0.46), "lug_red", -8),
    ((1.1, 0.7, 0.55), (0.6, -2.7, LZ + 0.275), "lug_brown", 2),
    ((0.75, 0.55, 0.3), (-0.8, -0.2, LZ + 0.15), "lug_purple", 12),
    ((0.6, 0.45, 0.42), (0.95, 2.95, LZ + 0.21), "cream", -6),
    ((0.95, 0.65, 0.36), (-0.55, 3.1, LZ + 0.18), "lug_green", 3),
    ((0.8, 0.55, 0.3), (-0.75, -1.5, LZ + 0.15), "lug_green", -5),
    ((0.5, 0.38, 0.26), (-0.72, -1.45, LZ + 0.43), "cream", 14),
]
for size, c, m, yaw in bags:
    P(L.box(size, c, m, bevel=0.05, seg=2, rot=(0, 0, yaw)))
    # a handle and two corner guards
    P(L.tube([(c[0] - 0.12, c[1], c[2] + size[2] / 2), (c[0] - 0.1, c[1], c[2] + size[2] / 2 + 0.06),
              (c[0] + 0.1, c[1], c[2] + size[2] / 2 + 0.06), (c[0] + 0.12, c[1], c[2] + size[2] / 2)], 0.018,
             "dark_metal", sides=5))
# trunk corners
for dx in (-0.52, 0.52):
    for dy in (-0.32, 0.32):
        P(L.box((0.1, 0.1, 0.57), (0.6 + dx, -2.7 + dy, LZ + 0.275), "steel", bevel=0.015, seg=1))
# a rolled-up rug with stripes
P(L.cyl(0.17, 1.25, (0.62, -1.6, LZ + 0.17), "lug_red", verts=10, rot=(0, 90, 0), bevel=0.0))
for dx in (-0.35, 0.0, 0.35):
    P(L.cyl(0.175, 0.08, (0.62 + dx, -1.6, LZ + 0.17), "cream", verts=10, rot=(0, 90, 0), bevel=0.0, caps=False))
# duffels, a sleeping roll, a hatbox
P(L.sphere(0.24, (0.6, -0.4, LZ + 0.2), "lug_red", seg=12, rings=8, scale=(1.9, 1.0, 0.8), rot=(0, 0, 80)))
P(L.sphere(0.22, (-0.2, 1.0, LZ + 0.18), "bus_mustard", seg=12, rings=8, scale=(2.0, 1.0, 0.8), rot=(0, 0, 10)))
P(L.cyl(0.2, 1.3, (0.85, 1.25, LZ + 0.2), "teal", verts=12, rot=(90, 0, 0), bevel=0.04, seg=2))
for dy in (-0.4, 0.4):
    P(L.cyl(0.205, 0.08, (0.85, 1.25 + dy, LZ + 0.2), "lug_brown", verts=12, rot=(90, 0, 0), bevel=0.0))
P(L.cyl(0.28, 0.3, (-0.2, 2.15, LZ + 0.15), "cream", verts=16, bevel=0.03, seg=1))
P(L.cyl(0.285, 0.08, (-0.2, 2.15, LZ + 0.22), "bus_red", verts=16, bevel=0.0))
# a crate with a big spotted alien egg in straw
P(L.box((0.7, 0.7, 0.32), (0.8, 0.25, LZ + 0.16), "lug_brown", bevel=0.03, rot=(0, 0, 8)))
P(L.sphere(0.3, (0.8, 0.25, LZ + 0.5), "egg", seg=12, rings=8, scale=(1.0, 1.0, 1.3)))
for (dx, dy, dz) in ((0.18, -0.1, 0.62), (-0.12, 0.15, 0.7), (0.05, -0.2, 0.42), (-0.2, -0.05, 0.5)):
    P(L.sphere(0.06, (0.8 + dx, 0.25 + dy, LZ + dz), "egg_spot", seg=6, rings=4, scale=(1, 1, 0.5)))
P(L.box((0.6, 0.6, 0.05), (0.8, 0.25, LZ + 0.33), "hazard_yellow_worn", bevel=0.0, rot=(0, 0, 8)))
# a tarp over a lumpy pile
tarp = L.box((1.0, 1.3, 0.45), (-0.6, 1.95, LZ + 0.22), "tarp", bevel=0.18, seg=3)
L.deform(tarp, lambda co: co + Vector((0, 0, 0.06 * math.sin(co.x * 7.0) * math.sin(co.y * 5.0)
                                         * max(0.0, (co.z - LZ) / 0.45))))
P(tarp)
# straps over the load, down to the rails
for y, m in ((-2.75, "hazard_yellow"), (-1.5, "bus_red"), (-0.3, "bus_red"), (1.2, "hazard_yellow"),
             (2.05, "bus_red"), (3.0, "hazard_yellow")):
    top = 0.68 if y < -2 else 0.52
    P(L.tube([(-RX, y, RZ + RH), (-0.9, y, LZ + top), (0.9, y, LZ + top), (RX, y, RZ + RH)], 0.022, m, sides=4,
             sharp_angle=30))

body = L.join(parts, ID)


def dents(co):
    for (cx, cy, cz, r, d) in ((-HW, -2.0, 1.45, 0.35, 0.05), (HW, 3.3, 1.5, 0.3, 0.045), (0.7, -5.2, 1.4, 0.3, 0.04),
                               (-HW, 3.6, 2.4, 0.28, 0.035)):
        dist = (Vector((co.x, co.y, co.z)) - Vector((cx, cy, cz))).length
        if dist < r:
            k = d * (1 - dist / r) ** 2
            if abs(cx) >= HW:
                co.x -= math.copysign(k, cx)
            else:
                co.y += k
    return co


L.deform(body, dents)

# ---------------------------------------------------------------- ramp (separate, hinged at the sill)
HINGE = Vector((-HW + 0.05, DOOR_C, SILL))
RW = DOOR_Y1 - DOOR_Y0 - 0.12
FOOT_TARGET = -3.48          # landing_pad socket.ramp, where shuttle_small's ramp lands


def build_ramp(RL):
    rparts = []
    R = rparts.append
    # in ramp space: u along the ramp from the hinge (0) to the foot (RL), v across, w up from the deck
    R(L.box((RL, RW, 0.08), (RL / 2, 0, -0.04), "dark_metal", bevel=0.02))
    R(L.box((RL - 0.1, RW - 0.26, 0.02), (RL / 2, 0, 0.005), "steel", bevel=0.0))
    for k in range(9):
        R(L.box((0.05, RW - 0.32, 0.03), (0.2 + k * (RL - 0.4) / 8, 0, 0.02), "rubber", bevel=0.01, seg=1))
    for sv in (-1, 1):
        R(L.box((RL, 0.1, 0.12), (RL / 2, sv * (RW / 2 - 0.05), 0.03), "hazard_yellow", bevel=0.025))
        for k in range(int(RL / 0.3)):
            R(L.box((0.12, 0.104, 0.124), (0.15 + k * 0.3, sv * (RW / 2 - 0.05), 0.03), "rubber", bevel=0.0))
    R(L.box((0.12, RW, 0.05), (RL - 0.02, 0, -0.06), "dark_metal", bevel=0.02))
    ob = L.join(rparts, ID + "_ramp")
    local = [v.co.copy() for v in ob.data.vertices]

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
    ob.data.transform(Matrix.Rotation(math.pi, 4, "Z") @ Matrix.Rotation(ang, 4, "Y"))
    foot = HINGE.x + min(v.co.x for v in ob.data.vertices)
    return ob, ang, foot


RL = 2.0
for _ in range(6):
    ramp, ang, FOOT_X = build_ramp(RL)
    err = FOOT_X - FOOT_TARGET
    if abs(err) < 0.002:
        break
    bpy.data.objects.remove(ramp)
    RL += err * 1.1
print("RAMP length %.3f angle %.1f deg, foot x %.3f" % (RL, math.degrees(ang), FOOT_X))
# crowd handrails: posts upright in the deployed pose, joined into the ramp
rot = Matrix.Rotation(math.pi, 3, "Z") @ Matrix.Rotation(ang, 3, "Y")
rails = []
for sv in (-1, 1):
    tops = []
    for t in (0.12, 0.5, 0.88):
        base = rot @ Vector((t * RL, sv * (RW / 2 - 0.05), 0.09))
        tops.append(base + Vector((0, 0, 0.85)))
        rails.append(L.cyl(0.025, 0.85, tuple(base + Vector((0, 0, 0.425))), "dark_metal", verts=8, bevel=0.0))
    rails.append(L.tube([tops[0] + Vector((0.05, 0, -0.08)), tops[0], tops[1], tops[2],
                         tops[2] + Vector((-0.05, 0, -0.08))], 0.03, "hazard_yellow", sides=8))
rail_ob = L.join(rails, "ramp_rails")
ramp = L.join([ramp, rail_ob], ID + "_ramp")
ramp.location = HINGE
ramp.parent = body

# ---------------------------------------------------------------- sockets
L.socket("ramp", (round(FOOT_X, 2), DOOR_C, 0.0), face=(-1, 0))   # down the ramp, away from the hull
L.socket("fuel", (FUEL.x + 0.08, FUEL.y, FUEL.z), 90)

print("TRIS", L.tri_count())

# ---------------------------------------------------------------- previews
L.setup_preview(figure=(-4.4, -1.9, 0), az=-38, el=35, lens=45)
L.render_preview(ID)
cam = bpy.context.scene.camera
keep = (cam.location.copy(), cam.rotation_euler.copy(), cam.data.lens)
for tag, target, az, el, dist in (("side", (0, 0, 2.2), -90, 4, 24), ("front", (0, 0, 2.2), 0, 8, 24),
                                  ("back", (0, 0, 2.2), 160, 22, 24), ("top", (0, 0, 2.0), 30, 70, 22)):
    ML.aim_camera(target, az, el, dist, lens=50)
    ML.render_to(os.path.join(ML.TMP, f"star_bus_{tag}.png"))
grid = ML.tile_grid(n=12)
ML.aim_camera((0, 0, 1.5), 40, 40, 30, lens=50, res=(720, 480))
ML.render_to(os.path.join(ML.TMP, "star_bus_game.png"))
bpy.data.objects.remove(grid)

# second preview: next to shuttle_small for scale (appended, removed before saving)
path = os.path.join(L.BLEND_ROOT, "ships", "shuttle_small.blend")
with bpy.data.libraries.load(path, link=False) as (src, dst):
    dst.objects = [n for n in src.objects if n in ("shuttle_small", "shuttle_small_ramp")]
for ob in dst.objects:
    ob.name = "ref_" + ob.name
    L.preview_col().objects.link(ob)
ref = bpy.data.objects["ref_shuttle_small"]
ref.location = (8.2, 0.0, 0.0)
bpy.context.view_layer.update()
sc = bpy.context.scene
sc.render.resolution_x, sc.render.resolution_y = (1100, 700)
ML.aim_camera((4.1, 0.0, 1.8), -32, 32, 25, lens=50)
ML.render_to(os.path.join(L.PREVIEW_DIR, "star_bus_vs_shuttle.png"))
sc.render.resolution_x, sc.render.resolution_y = (768, 768)
cam.location, cam.rotation_euler, cam.data.lens = keep
ML.remove_refs()
L.save("ships", ID)
