# Bootstrap generator for assets/blend/props/janitor_cap.blend and
# assets/blend/props/tech_hardhat.blend.
# WARNING: re-running this script OVERWRITES both .blend files and any manual
# edits made to them in Blender. The .blend files are the source of truth; this
# script is kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/mess_hats.py [-- janitor_cap tech_hardhat]
#
# Small hats for the game to attach to a character's head bone. Origin at the
# centre of the hat's base opening, front facing -Y. Sized for an average head
# radius of 0.22 m (the six characters range from about 0.165 m, bruiser, to
# 0.33 m, toad): the opening is an ellipse 0.38 m across and 0.36 m deep, which
# is where a 0.22 m sphere is that wide, about 0.11 m below its top. The game
# scales a hat per species if needed.

import math
import os
import sys

import bpy
from mathutils import Matrix, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

RX, RY = 0.19, 0.18          # base opening half-width and half-depth
HEAD_R = 0.22


def squash(ob, sy=RY / RX):
    ob.data.transform(Matrix.Diagonal((1.0, sy, 1.0, 1.0)))
    return ob


def janitor_cap():
    L.M("cap_teal_dark", "#1F7A73", 0.7, 0.0)
    parts = []
    prof = [(0.0, 0.0), (RX, 0.0), (RX, 0.03), (0.178, 0.07), (0.145, 0.105), (0.085, 0.128), (0.0, 0.134)]
    crown = L.lathe(prof, (0, 0, 0), "teal", verts=24, sharp_angle=60)
    # cream front panel: paint the front faces of the crown
    L.paint_faces(crown, "cream", lambda c, n: c.y < -0.04 and c.z > 0.001)
    parts.append(squash(crown))
    # seams and button
    for a in (60, 120, 240, 300):
        r = math.radians(a)
        pts = []
        for t in range(0, 7):
            f = t / 6
            rr = RX * (1 - f ** 2.2) + 0.004
            pts.append((rr * math.cos(r), rr * math.sin(r) * RY / RX, 0.03 + 0.104 * f ** 0.8))
        parts.append(L.tube(pts, 0.004, "cap_teal_dark", sides=4))
    parts.append(L.sphere(0.018, (0, 0, 0.136), "cap_teal_dark", seg=8, rings=5, scale=(1, 1, 0.6)))
    # sweatband peeking out
    parts.append(squash(L.lathe([(RX + 0.004, 0.0), (RX + 0.004, 0.018), (RX - 0.01, 0.018), (RX - 0.01, 0.0)],
                                (0, 0, 0), "dark_metal", verts=24, cap=True, sharp_angle=40)))
    # brim: a curved peak out the front
    outer = []
    for i in range(13):
        a = math.radians(180 + 180 * i / 12)
        outer.append((0.2 * math.cos(a), 0.33 * math.sin(a) * 0.95))
    inner = []
    for i in range(12, -1, -1):
        a = math.radians(180 + 180 * i / 12)
        inner.append((0.17 * math.cos(a), 0.15 * math.sin(a)))
    brim = L.prism([outer + inner], L.frame_from((0, 0, 0.013), (1, 0, 0), (0, 1, 0)), 0.012, "cap_teal_dark",
                   bevel=0.004, seg=1)

    def curve(co):
        co.z -= 0.25 * co.x * co.x       # curl the sides down
        co.z -= 0.08 * max(0.0, -co.y - 0.16)   # dip at the front
        return co
    parts.append(L.deform(brim, curve))
    # port logo patch on the front panel
    parts.append(L.prism([L.circle2d(0, 0, 0.042, 14)], L.frame_from((0, -RY * 0.93 - 0.002, 0.075), (1, 0, 0),
                                                                        (0, 0.42, 1)), 0.003, "rust"))
    parts += L.planet_logo(L.frame_from((0, -RY * 0.93 - 0.006, 0.075), (1, 0, 0), (0, 0.42, 1)), 0.016, "cream",
                           "hazard_yellow", depth=0.002, n=16, name="logo")
    return parts


def tech_hardhat():
    parts = []
    prof = [(0.0, 0.0), (RX + 0.005, 0.0), (RX + 0.01, 0.03), (0.19, 0.085), (0.165, 0.135), (0.115, 0.172),
            (0.05, 0.19), (0.0, 0.193)]
    shell = squash(L.lathe(prof, (0, 0, 0), "hazard_yellow", verts=24, sharp_angle=60))
    parts.append(shell)
    # brim all round, longer at the front
    brim = L.lathe([(RX + 0.004, 0.016), (0.245, 0.016), (0.25, 0.028), (RX + 0.01, 0.042)], (0, 0, 0),
                   "hazard_yellow", verts=24, sharp_angle=40)

    def peak(co):
        if co.y < 0 and co.length > 0.2:
            f = -co.y / co.length
            k = 1 + 0.18 * f ** 2
            co.x *= k
            co.y *= k
            co.z -= 0.012 * f ** 2
        return co
    parts.append(squash(L.deform(brim, peak)))
    # three ridges over the top, front to back
    for x in (-0.055, 0.0, 0.055):
        pts = []
        for t in range(-5, 6):
            a = math.radians(14 * t)
            y = 0.19 * math.sin(a) * RY / RX
            zz = 0.193 * math.cos(a) * (1 - (x / 0.2) ** 2) ** 0.5 + 0.004
            pts.append((x * (0.85 + 0.15 * math.cos(a)), y, zz))
        parts.append(L.tube(pts, 0.012 if x == 0 else 0.008, "hazard_yellow", sides=6))
    # headlamp on the front
    fy = -RY - 0.02
    parts.append(L.box((0.07, 0.03, 0.05), (0, fy + 0.012, 0.085), "dark_metal", bevel=0.01, seg=1,
                       rot=(-20, 0, 0)))
    parts.append(L.cyl(0.032, 0.04, (0, fy - 0.012, 0.09), "dark_metal", verts=12, rot=(70, 0, 0), bevel=0.006))
    parts.append(L.cyl(0.026, 0.008, (0, fy - 0.033, 0.098), "cream_glow", verts=12, rot=(70, 0, 0), bevel=0.0))
    # headlamp strap round the shell
    parts.append(squash(L.lathe([(RX + 0.012, 0.055), (RX + 0.007, 0.08), (RX, 0.08), (RX + 0.004, 0.055)], (0, 0, 0),
                                "rubber", verts=24, sharp_angle=40)))
    # stickers: a teal "T" badge on the left, scuffs on the right
    a = math.radians(200)
    p = Vector((0.192 * math.cos(a), 0.18 * math.sin(a), 0.1))
    fr = L.frame_from(tuple(p + Vector((-0.004, 0, 0))), (math.sin(a), -math.cos(a), 0), (0, 0, 1))
    parts.append(L.prism([L.circle2d(0, 0, 0.03, 12)], fr, 0.003, "teal"))
    parts.append(L.prism([[(-0.018, 0.01), (0.018, 0.01), (0.018, 0.018), (-0.018, 0.018)],
                          [(-0.005, -0.02), (0.005, -0.02), (0.005, 0.01), (-0.005, 0.01)]],
                         L.frame_from(tuple(p + Vector((-0.007, 0, 0))), (math.sin(a), -math.cos(a), 0), (0, 0, 1)),
                         0.002, "cream"))
    b = math.radians(-20)
    q = Vector((0.196 * math.cos(b), 0.185 * math.sin(b), 0.07))
    parts.append(L.prism([[(-0.03, -0.01), (0.02, -0.015), (0.03, 0.01), (-0.01, 0.02)]],
                         L.frame_from(tuple(q), (-math.sin(b), math.cos(b), 0), (0, 0.2, 1)), 0.002, "grime"))
    return parts


HATS = {"janitor_cap": janitor_cap, "tech_hardhat": tech_hardhat}


def make(hid):
    L.new_scene()
    body = L.join(HATS[hid](), hid)
    print("TRIS", hid, L.tri_count())
    L.setup_preview(az=35, el=25, margin=1.25)
    L.render_preview(hid)
    # on a stand-in head of the assumed radius (scratch render)
    zc = -math.sqrt(HEAD_R ** 2 - RX ** 2)
    L.M("fig", "#8E9AAF", 0.7, 0.0)
    L.sphere(HEAD_R, (0, 0, zc), "fig", seg=24, rings=14, col=L.preview_col(), name="ref_head")
    L.sphere(0.03, (0.08, -0.205, zc + 0.03), "rubber", seg=8, rings=5, col=L.preview_col(), name="ref_eye_l")
    L.sphere(0.03, (-0.08, -0.205, zc + 0.03), "rubber", seg=8, rings=5, col=L.preview_col(), name="ref_eye_r")
    bpy.data.objects["preview_ground"].location.z = -0.6
    ML.aim_camera((0, 0, -0.05), 35, 18, 1.8)
    ML.render_to(os.path.join(ML.TMP, hid + "_on_head.png"))
    for n in ("ref_head", "ref_eye_l", "ref_eye_r"):
        bpy.data.objects.remove(bpy.data.objects[n])
    ML.remove_refs()
    L.save("props", hid)


if __name__ == "__main__":
    ids = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else list(HATS)
    for h in ids:
        make(h)
