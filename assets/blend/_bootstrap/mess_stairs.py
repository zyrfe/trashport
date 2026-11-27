# Bootstrap generator for assets/blend/structures/stairs.blend.
# WARNING: re-running this script OVERWRITES stairs.blend and any manual edits
# made to it in Blender. The .blend is the source of truth; this script is kept
# for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/mess_stairs.py
#
# A straight flight, exactly 1.0 m wide (x = -0.5..0.5, stringers included) and
# exactly 4.0 m long (y = -2..2), rising 3.0 m from front (-Y) to back (+Y).
# 12 risers of 0.25 m and 13 treads of 4/13 m: tread 0 is a floor-level
# threshold plate starting at the front edge (y = -2), tread 12 is the top
# tread, its surface at z = 3.0, ending at the back edge (y = 2). The nosing
# line runs from (y -2, z 0) to (y 1.69, z 3.0). Closed underneath with patched
# side skirts and a back panel.

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "stairs"
L.new_scene()

N = 12                  # risers
RISE = 3.0
RUN = 4.0
H = RISE / N            # 0.25
G = RUN / (N + 1)       # 0.3077, the going of each tread
SLOPE = H / G           # nosing line slope
XS = 0.492              # outer face of the stringers; bolts and rails reach 0.5
ST = 0.055              # stringer thickness
IW = XS - ST            # inner half width (tread ends)
XK = 0.484              # outer face of the skirt panels
Y0, Y1 = -RUN / 2, RUN / 2
T_UP, T_DN = 0.2, 0.34  # stringer depth above / below the nosing line
Y_LAND = Y0 + N * G     # front edge of the top tread
TT = 0.07               # tread plate thickness

parts = []
P = parts.append


def nose_z(y):
    return min(RISE, max(0.0, SLOPE * (y - Y0)))


# ---------------------------------------------------------------- threshold (tread 0)
P(L.box((2 * IW, G, 0.03), (0, Y0 + G / 2, 0.015), "dark_metal", bevel=0.008, seg=1))
fr_thr = L.frame_from((0, Y0 + 0.09, 0.03), (1, 0, 0), (0, 1, 0))
parts += L.hazard_band(fr_thr, 2 * IW - 0.06, 0.12, stripe=0.055, depth=0.003)

# ---------------------------------------------------------------- treads, nosings, risers
WORN = {3, 7, 10}
for k in range(1, N + 1):
    ya = Y0 + k * G
    yb = ya + G
    z = k * H
    # chunky tread plate behind the nosing; the top one keeps a square back edge
    # so its surface is exactly z = 3.0 right up to y = 2.0
    P(L.box((2 * IW, yb - ya - 0.07, TT), (0, (ya + 0.07 + yb) / 2, z - TT / 2), "dark_metal",
            bevel=0.0 if k == N else 0.012, seg=1))
    # two raised grip ribs across the tread
    for f in (0.42, 0.72):
        yy = ya + 0.07 + (yb - ya - 0.07) * f
        if k == N and f > 0.5:
            continue
        P(L.box((2 * IW - 0.1, 0.03, 0.012), (0, yy, z + 0.002), "steel", bevel=0.0))
    # hazard-yellow nosing, a hair proud of the riser
    nm = "hazard_yellow_worn" if k in WORN else "hazard_yellow"
    P(L.box((2 * IW, 0.085, TT + 0.012), (0, ya + 0.0275, z - (TT + 0.012) / 2), nm, bevel=0.016, seg=1))
    # closed riser, recessed
    P(L.box((2 * IW - 0.004, 0.02, H - TT + 0.01), (0, ya + 0.04, z - TT - (H - TT) / 2 + 0.005), "rubber",
            bevel=0.0))
# rust bloom on two treads
fr_t5 = L.frame_from((0, 0, 5 * H + 0.001), (1, 0, 0), (0, 1, 0))
P(L.prism([[(0.24, Y0 + 5 * G + 0.12), (0.4, Y0 + 5 * G + 0.1), (0.42, Y0 + 5 * G + 0.25), (0.3, Y0 + 5 * G + 0.27)]],
          fr_t5, 0.002, "rust_stain"))
fr_t9 = L.frame_from((0, 0, 9 * H + 0.001), (1, 0, 0), (0, 1, 0))
P(L.prism([[(-0.42, Y0 + 9 * G + 0.1), (-0.3, Y0 + 9 * G + 0.11), (-0.33, Y0 + 9 * G + 0.2), (-0.42, Y0 + 9 * G + 0.24)]],
          fr_t9, 0.002, "rust_stain"))

# ---------------------------------------------------------------- stringers
YA = Y0 + T_DN / SLOPE   # where the stringer's underside meets the floor
string_poly = [(Y0, 0.0), (YA, 0.0), (Y_LAND, RISE - T_DN), (Y1, RISE - T_DN), (Y1, RISE + T_UP),
               (Y_LAND, RISE + T_UP), (Y0, T_UP)]
for sx in (-1, 1):
    x0 = -XS if sx < 0 else IW
    fr = L.frame_from((x0, 0, 0), (0, 1, 0), (0, 0, 1))
    P(L.prism([string_poly], fr, ST, "teal", bevel=0.014, seg=2))
    # bolt heads along the outside, on every other tread
    for k in range(1, N + 1, 2):
        yb_ = Y0 + k * G + G * 0.5
        zb = k * H - 0.05
        P(L.cyl(0.016, 0.008, (sx * (XS + 0.004), yb_, zb), "steel", verts=6, rot=(0, 90, 0), bevel=0.0))


def side_frame(sx, x):
    """Drawing frame on a side face, 2D (y, z), extruding outward."""
    if sx > 0:
        return L.frame_from((x, 0, 0), (0, 1, 0), (0, 0, 1)), 1
    return L.frame_from((-x, 0, 0), (0, -1, 0), (0, 0, 1)), -1


# ---------------------------------------------------------------- skirts (patched side panels)
skirt_poly = [(YA + 0.02, 0.0), (Y1 - 0.005, 0.0), (Y1 - 0.005, RISE - T_DN + 0.04), (Y_LAND, RISE - T_DN + 0.04)]
for sx in (-1, 1):
    x0 = -XK if sx < 0 else XK - 0.04
    fr = L.frame_from((x0, 0, 0), (0, 1, 0), (0, 0, 1))
    P(L.prism([skirt_poly], fr, 0.04, "sand_panel", bevel=0.0))
    # kick strip along the floor
    P(L.box((0.012, Y1 - YA - 0.02, 0.1), (sx * (XK + 0.006), (YA + Y1) / 2, 0.05), "dark_metal", bevel=0.004,
            seg=1))
    # vertical battens between sheets
    for yb_ in (-0.55, 0.75):
        ztop = nose_z(yb_) - T_DN
        P(L.box((0.014, 0.05, ztop - 0.1), (sx * (XK + 0.007), yb_, 0.1 + (ztop - 0.1) / 2), "dark_metal",
                bevel=0.005, seg=1))
    # dust/grime along the bottom of the skirt
    fr_o, f = side_frame(sx, XK + 0.0005)
    P(L.prism([[(f * (YA + 0.15), 0.1), (f * 1.95, 0.1), (f * 1.95, 0.2), (f * 1.2, 0.17),
                (f * 0.3, 0.22), (f * (YA + 0.4), 0.16)]], fr_o, 0.002, "grime"))

# mismatched patch plates with rivets: rust-orange on the right, cream on the left
for sx, mat, (pc_y, pc_z, pw, ph) in ((1, "rust", (1.2, 1.3, 0.62, 0.78)), (1, "teal", (-0.1, 0.42, 0.5, 0.4)),
                                      (-1, "cream", (0.15, 0.55, 0.42, 0.45)), (-1, "rust", (1.45, 1.1, 0.4, 0.5))):
    P(L.box((0.01, pw, ph), (sx * (XK + 0.005), pc_y, pc_z), mat, bevel=0.004, seg=1, rot=(sx * 3, 0, 0)))
    for dy in (-1, 1):
        for dz in (-1, 1):
            P(L.cyl(0.012, 0.006, (sx * (XK + 0.013), pc_y + dy * (pw / 2 - 0.04), pc_z + dz * (ph / 2 - 0.04)),
                    "steel", verts=6, rot=(0, 90, 0), bevel=0.0))
# rust drips running down from the stringer bolts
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
P(L.prism([[(-0.3, 2.2), (-0.1, 2.25), (-0.12, 1.6), (-0.2, 1.4), (-0.25, 1.8)]], fr_b, 0.002, "rust_stain"))

# ---------------------------------------------------------------- handrails
RAIL_H = 0.9
XR = 0.5 - 0.03         # rail centre line; the tube's outside touches x = 0.5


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
    pts = [(sx * XR, y, z) for (y, z) in fillet(rail2d, r=0.12, n=5)]
    P(L.tube(pts, 0.03, "hazard_yellow", sides=8))
    # end caps where the rail bends into the stringer
    for yy, zz in ((yb_post, z_post_b), (yt_post, RISE + T_UP)):
        P(L.cyl(0.03, 0.03, (sx * XR, yy, zz + 0.01), "dark_metal", verts=8, bevel=0.0))
    # intermediate posts
    for yy in (-0.55, 0.75):
        zb = nose_z(yy) + T_UP
        P(L.cyl(0.02, rail_z(yy) - zb, (sx * XR, yy, (zb + rail_z(yy)) / 2), "dark_metal", verts=8, bevel=0.0))
        P(L.cyl(0.03, 0.025, (sx * XR, yy, zb + 0.008), "dark_metal", verts=8, bevel=0.0))
    # thinner mid rail
    mid = [(sx * XR, y, z) for (y, z) in fillet(mid2d, r=0.1, n=3)]
    P(L.tube(mid, 0.016, "dark_metal", sides=6))

body = L.join(parts, ID)


def dent(co):
    # a knock in the left stringer and skirt, low down near the front
    d = ((co.y + 1.0) ** 2 + (co.z - 0.55) ** 2) ** 0.5
    if co.x < -0.42 and d < 0.22:
        co.x += 0.025 * (1 - d / 0.22) ** 2
    return co


L.deform(body, dent)

# sockets: both face up the stairs (+Y), the direction of travel going up
L.socket("bottom", (0, Y0 - 0.5, 0.0), face=(0, 1))
L.socket("top", (0, Y1 + 0.5, RISE), face=(0, 1))

print("TRIS", L.tri_count())

# ---------------------------------------------------------------- preview with references
wall = ML.append_object("structures", "wall_panel")
wall.location = (-0.62, -1.5, 0)
wall.rotation_euler = (0, 0, math.radians(90))
refs = [wall] + [ML.ref_copy(wall, (-0.62, y, 0), 90) for y in (-0.5, 0.5, 1.5)]
tile = ML.append_object("structures", "floor_tile")
tile.location = (0, 2.5, RISE)
refs += [tile] + [ML.ref_copy(tile, (x, y, RISE), 0) for x in (-1, 0, 1) for y in (2.5, 3.5) if (x, y) != (0, 2.5)]
L.setup_preview(objs=[body] + refs, figure=(1.15, 1.0, 0), az=38, el=30)
L.render_preview(ID)
# scratch views (side profile, back) outside the repo
ML.aim_camera((0, 0, 1.6), 90, 2, 16, lens=50)
ML.render_to(os.path.join(ML.TMP, "stairs_side.png"))
ML.aim_camera((0, 0.5, 1.6), 200, 32, 13, lens=50)
ML.render_to(os.path.join(ML.TMP, "stairs_back.png"))
ML.aim_camera((0, 0, 1.0), 40, 40, 16, lens=50, res=(720, 480))
ML.render_to(os.path.join(ML.TMP, "stairs_game.png"))
ML.remove_refs()
L.save("structures", ID)
