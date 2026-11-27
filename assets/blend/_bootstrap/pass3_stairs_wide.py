# Bootstrap generator for assets/blend/structures/stairs_wide.blend.
# WARNING: re-running this script OVERWRITES stairs_wide.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/pass3_stairs_wide.py
#
# structures/stairs (mess_stairs.py) made two tiles wide: exactly 2.0 m wide
# (x = -1..1, stringers included) and exactly 4.0 m long (y = -2..2), rising
# 3.0 m from front (-Y) to back (+Y). Same flight: 12 risers of 0.25 m, 13
# treads of 4/13 m, tread 0 a floor-level threshold plate with a hazard band,
# tread 12 the top tread with its surface at z = 3.0 up to the back edge.
# Same materials, hazard-yellow nosings (a few worn), teal stringers, patched
# sand skirts and a back panel. Handrails on both sides plus one down the
# middle on posts bolted to the treads, which splits the flight into two
# lanes about 0.9 m wide (walkers use x = -0.5 and x = +0.5).

import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
os.environ.setdefault("MESS_TMP", "/tmp/trashport_pass3")
sys.path.insert(0, HERE)
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "stairs_wide"
L.new_scene()

N = 12                  # risers
RISE = 3.0
RUN = 4.0
H = RISE / N            # 0.25
G = RUN / (N + 1)       # 0.3077, the going of each tread
SLOPE = H / G
HALF = 1.0              # half width; stringers, bolts and rails reach x = +-1.0
XS = HALF - 0.008       # outer face of the stringers
ST = 0.055              # stringer thickness
IW = XS - ST            # inner half width (tread ends)
XK = HALF - 0.016       # outer face of the skirt panels
Y0, Y1 = -RUN / 2, RUN / 2
T_UP, T_DN = 0.2, 0.34  # stringer depth above / below the nosing line
Y_LAND = Y0 + N * G     # front edge of the top tread
TT = 0.07               # tread plate thickness

parts = []
P = parts.append


def nose_z(y):
    return min(RISE, max(0.0, SLOPE * (y - Y0)))


def tread_z(y):
    """Walking surface height at y (top of the tread under it)."""
    k = max(0, min(N, int(math.floor((y - Y0) / G))))
    return k * H if k > 0 else 0.03


# ---------------------------------------------------------------- threshold (tread 0)
P(L.box((2 * IW, G, 0.03), (0, Y0 + G / 2, 0.015), "dark_metal", bevel=0.008, seg=1))
fr_thr = L.frame_from((0, Y0 + 0.09, 0.03), (1, 0, 0), (0, 1, 0))
parts += L.hazard_band(fr_thr, 2 * IW - 0.06, 0.12, stripe=0.055, depth=0.003)

# ---------------------------------------------------------------- treads, nosings, risers
# Wear differs left and right: each nosing is two halves, so one lane can be
# scuffed down to the primer while the other is still bright.
WORN_L = {3, 7, 10}
WORN_R = {2, 7, 9, 11}
for k in range(1, N + 1):
    ya = Y0 + k * G
    yb = ya + G
    z = k * H
    P(L.box((2 * IW, yb - ya - 0.07, TT), (0, (ya + 0.07 + yb) / 2, z - TT / 2), "dark_metal",
            bevel=0.0 if k == N else 0.012, seg=1))
    for f in (0.42, 0.72):
        yy = ya + 0.07 + (yb - ya - 0.07) * f
        if k == N and f > 0.5:
            continue
        P(L.box((2 * IW - 0.1, 0.03, 0.012), (0, yy, z + 0.002), "steel", bevel=0.0))
    for sx, worn in ((-1, WORN_L), (1, WORN_R)):
        nm = "hazard_yellow_worn" if k in worn else "hazard_yellow"
        P(L.box((IW, 0.085, TT + 0.012), (sx * IW / 2, ya + 0.0275, z - (TT + 0.012) / 2), nm, bevel=0.016, seg=1,
                bevel_axes="X"))
    P(L.box((2 * IW - 0.004, 0.02, H - TT + 0.01), (0, ya + 0.04, z - TT - (H - TT) / 2 + 0.005), "rubber",
            bevel=0.0))
# rust blooms and a dusty footpath in each lane
for (k, pts) in ((5, [(0.74, 0.12), (0.9, 0.1), (0.92, 0.25), (0.8, 0.27)]),
                 (9, [(-0.92, 0.1), (-0.8, 0.11), (-0.83, 0.2), (-0.92, 0.24)]),
                 (3, [(-0.12, 0.14), (0.02, 0.12), (0.05, 0.22), (-0.08, 0.26)]),
                 (8, [(0.3, 0.16), (0.42, 0.13), (0.46, 0.24), (0.33, 0.25)])):
    fr = L.frame_from((0, 0, k * H + 0.001), (1, 0, 0), (0, 1, 0))
    P(L.prism([[(x, Y0 + k * G + y) for (x, y) in pts]], fr, 0.002, "rust_stain"))
for k in (2, 4, 6):
    fr = L.frame_from((0, 0, k * H + 0.0012), (1, 0, 0), (0, 1, 0))
    yb_ = Y0 + k * G
    P(L.prism([[(-0.68, yb_ + 0.1), (-0.32, yb_ + 0.09), (-0.3, yb_ + 0.2), (-0.66, yb_ + 0.21)],
               [(0.34, yb_ + 0.11), (0.66, yb_ + 0.1), (0.68, yb_ + 0.19), (0.32, yb_ + 0.2)]], fr, 0.0015,
              "grime"))

# ---------------------------------------------------------------- stringers
YA = Y0 + T_DN / SLOPE
string_poly = [(Y0, 0.0), (YA, 0.0), (Y_LAND, RISE - T_DN), (Y1, RISE - T_DN), (Y1, RISE + T_UP),
               (Y_LAND, RISE + T_UP), (Y0, T_UP)]
for sx in (-1, 1):
    x0 = -XS if sx < 0 else IW
    fr = L.frame_from((x0, 0, 0), (0, 1, 0), (0, 0, 1))
    P(L.prism([string_poly], fr, ST, "teal", bevel=0.014, seg=2))
    for k in range(1, N + 1, 2):
        yb_ = Y0 + k * G + G * 0.5
        zb = k * H - 0.05
        P(L.cyl(0.016, 0.008, (sx * (XS + 0.004), yb_, zb), "steel", verts=6, rot=(0, 90, 0), bevel=0.0))


def side_frame(sx, x):
    if sx > 0:
        return L.frame_from((x, 0, 0), (0, 1, 0), (0, 0, 1)), 1
    return L.frame_from((-x, 0, 0), (0, -1, 0), (0, 0, 1)), -1


# ---------------------------------------------------------------- skirts (patched side panels)
skirt_poly = [(YA + 0.02, 0.0), (Y1 - 0.005, 0.0), (Y1 - 0.005, RISE - T_DN + 0.04), (Y_LAND, RISE - T_DN + 0.04)]
for sx in (-1, 1):
    x0 = -XK if sx < 0 else XK - 0.04
    fr = L.frame_from((x0, 0, 0), (0, 1, 0), (0, 0, 1))
    P(L.prism([skirt_poly], fr, 0.04, "sand_panel", bevel=0.0))
    P(L.box((0.012, Y1 - YA - 0.02, 0.1), (sx * (XK + 0.006), (YA + Y1) / 2, 0.05), "dark_metal", bevel=0.004,
            seg=1))
    for yb_ in (-0.55, 0.75):
        ztop = nose_z(yb_) - T_DN
        P(L.box((0.014, 0.05, ztop - 0.1), (sx * (XK + 0.007), yb_, 0.1 + (ztop - 0.1) / 2), "dark_metal",
                bevel=0.005, seg=1))
    fr_o, f = side_frame(sx, XK + 0.0005)
    P(L.prism([[(f * (YA + 0.15), 0.1), (f * 1.95, 0.1), (f * 1.95, 0.2), (f * 1.2, 0.17),
                (f * 0.3, 0.22), (f * (YA + 0.4), 0.16)]], fr_o, 0.002, "grime"))

for sx, mat, (pc_y, pc_z, pw, ph) in ((1, "rust", (1.2, 1.3, 0.62, 0.78)), (1, "teal", (-0.1, 0.42, 0.5, 0.4)),
                                      (-1, "cream", (0.15, 0.55, 0.42, 0.45)), (-1, "rust", (1.45, 1.1, 0.4, 0.5))):
    P(L.box((0.01, pw, ph), (sx * (XK + 0.005), pc_y, pc_z), mat, bevel=0.004, seg=1, rot=(sx * 3, 0, 0)))
    for dy in (-1, 1):
        for dz in (-1, 1):
            P(L.cyl(0.012, 0.006, (sx * (XK + 0.013), pc_y + dy * (pw / 2 - 0.04), pc_z + dz * (ph / 2 - 0.04)),
                    "steel", verts=6, rot=(0, 90, 0), bevel=0.0))
for sx in (-1, 1):
    fr_o, f = side_frame(sx, XS + 0.0005)
    drips = []
    for k in ((3, 9) if sx > 0 else (5, 7, 11)):
        yb_ = f * (Y0 + k * G + G * 0.5)
        zb = k * H - 0.06
        drips.append([(yb_ - 0.012, zb), (yb_ + 0.012, zb), (yb_ + 0.007, zb - 0.22), (yb_, zb - 0.3),
                      (yb_ - 0.006, zb - 0.2)])
    P(L.prism(drips, fr_o, 0.002, "rust_stain"))

# back panel under the top tread (kept inside y <= 2.0)
P(L.box((2 * IW + 0.02, 0.04, RISE - TT - 0.01), (0, Y1 - 0.03, (RISE - TT - 0.01) / 2), "sand_panel", bevel=0.0))
P(L.box((2 * IW + 0.02, 0.01, 0.1), (0, Y1 - 0.005, 0.05), "dark_metal", bevel=0.003, seg=1))
fr_b = L.frame_from((0, Y1 - 0.0095, 0), (-1, 0, 0), (0, 0, 1))
P(L.prism([[(-0.3, 2.2), (-0.1, 2.25), (-0.12, 1.6), (-0.2, 1.4), (-0.25, 1.8)],
           [(0.55, 1.2), (0.7, 1.25), (0.68, 0.7), (0.6, 0.55)]], fr_b, 0.002, "rust_stain"))
# a mismatched patch on the back panel
P(L.box((0.5, 0.007, 0.42), (0.45, Y1 - 0.0065, 1.9), "teal", bevel=0.003, seg=1, rot=(0, 3, 0)))

# ---------------------------------------------------------------- handrails
RAIL_H = 0.9
XR = HALF - 0.03        # side rail centre line; the tube's outside touches x = +-1.0


def rail_z(y):
    return nose_z(y) + RAIL_H


def fillet(pts, r=0.08, n=4):
    """Round the interior corners of a polyline (y, z) with arcs."""
    from mathutils import Vector
    P2 = [Vector(p) for p in pts]
    out = [P2[0]]
    for i in range(1, len(P2) - 1):
        a, b, c = P2[i - 1], P2[i], P2[i + 1]
        d1 = (b - a).normalized()
        d2 = (c - b).normalized()
        rr = min(r, (b - a).length * 0.45, (c - b).length * 0.45)
        p0 = b - d1 * rr
        p1 = b + d2 * rr
        for s in range(n + 1):
            t = s / n
            q = (1 - t) ** 2 * p0 + 2 * (1 - t) * t * b + t * t * p1
            out.append(q)
    out.append(P2[-1])
    return [(p.x, p.y) for p in out]


yb_post, yt_post = Y0 + 0.17, Y1 - 0.045
z_post_b = nose_z(yb_post) + T_UP
rail2d = [(yb_post, z_post_b - 0.01), (yb_post, rail_z(yb_post)), (Y_LAND, RISE + RAIL_H),
          (yt_post, RISE + RAIL_H), (yt_post, RISE + T_UP - 0.01)]
mid2d = [(yb_post, z_post_b + 0.38), (Y_LAND, RISE + T_UP + 0.38 + 0.08), (yt_post, RISE + T_UP + 0.46)]
for sx in (-1, 1):
    pts = [(sx * XR, y, z) for (y, z) in fillet(rail2d, r=0.12, n=3)]
    P(L.tube(pts, 0.03, "hazard_yellow", sides=8))
    for yy, zz in ((yb_post, z_post_b), (yt_post, RISE + T_UP)):
        P(L.cyl(0.03, 0.03, (sx * XR, yy, zz + 0.01), "dark_metal", verts=8, bevel=0.0))
    for yy in (-0.55, 0.75):
        zb = nose_z(yy) + T_UP
        P(L.cyl(0.02, rail_z(yy) - zb, (sx * XR, yy, (zb + rail_z(yy)) / 2), "dark_metal", verts=8, bevel=0.0))
        P(L.cyl(0.03, 0.025, (sx * XR, yy, zb + 0.008), "dark_metal", verts=8, bevel=0.0))
    mid = [(sx * XR, y, z) for (y, z) in fillet(mid2d, r=0.1, n=3)]
    P(L.tube(mid, 0.016, "dark_metal", sides=6))

# centre rail: starts on tread 1 (the threshold stays clear), posts bolted to
# the treads, ends on the top tread
yc_b = Y0 + G + 0.15
yc_t = Y1 - 0.12
centre2d = [(yc_b, H), (yc_b, rail_z(yc_b)), (Y_LAND, RISE + RAIL_H), (yc_t, RISE + RAIL_H), (yc_t, RISE)]
P(L.tube([(0.0, y, z) for (y, z) in fillet(centre2d, r=0.12, n=3)], 0.03, "hazard_yellow", sides=8))
for yy in (yc_b, yc_t):
    P(L.cyl(0.045, 0.02, (0.0, yy, tread_z(yy) + 0.01), "dark_metal", verts=8, bevel=0.0))
for yy in (-0.55, 0.75):
    zb = tread_z(yy)
    P(L.cyl(0.02, rail_z(yy) - zb, (0.0, yy, (zb + rail_z(yy)) / 2), "dark_metal", verts=8, bevel=0.0))
    P(L.cyl(0.045, 0.02, (0.0, yy, zb + 0.01), "dark_metal", verts=8, bevel=0.0))
# a strip of hazard tape wound round the centre rail's first post, at eye height
P(L.cyl(0.033, 0.12, (0.0, yc_b, 0.95), "hazard_yellow_worn", verts=8, bevel=0.0))

body = L.join(parts, ID)


def dent(co):
    # a knock in the left stringer and skirt, low down near the front
    d = ((co.y + 1.0) ** 2 + (co.z - 0.55) ** 2) ** 0.5
    if co.x < -(HALF - 0.08) and d < 0.22:
        co.x += 0.025 * (1 - d / 0.22) ** 2
    return co


L.deform(body, dent)

# sockets: both face up the stairs (+Y), the direction of travel going up
L.socket("bottom", (0, Y0 - 0.5, 0.0), face=(0, 1))
L.socket("top", (0, Y1 + 0.5, RISE), face=(0, 1))

print("TRIS", L.tri_count())

# ---------------------------------------------------------------- preview with references
wall = ML.append_object("structures", "wall_panel")
wall.location = (-1.12, -1.5, 0)
wall.rotation_euler = (0, 0, math.radians(90))
refs = [wall] + [ML.ref_copy(wall, (-1.12, y, 0), 90) for y in (-0.5, 0.5, 1.5)]
tile = ML.append_object("structures", "floor_tile")
tile.location = (-0.5, 2.5, RISE)
refs += [tile] + [ML.ref_copy(tile, (x, y, RISE), 0) for x in (-1.5, -0.5, 0.5, 1.5) for y in (2.5, 3.5)
                  if (x, y) != (-0.5, 2.5)]
L.setup_preview(objs=[body] + refs, figure=(1.65, 1.0, 0), az=38, el=30)
L.render_preview(ID)
ML.aim_camera((0, 0, 1.6), 90, 2, 18, lens=50)
ML.render_to(os.path.join(ML.TMP, "stairs_wide_side.png"))
ML.aim_camera((0, 0.5, 1.6), 200, 32, 14, lens=50)
ML.render_to(os.path.join(ML.TMP, "stairs_wide_back.png"))
ML.aim_camera((0, 0, 1.0), 40, 40, 16, lens=50, res=(720, 480))
ML.render_to(os.path.join(ML.TMP, "stairs_wide_game.png"))
ML.remove_refs()
L.save("structures", ID)
