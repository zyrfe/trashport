# Bootstrap generator for assets/blend/props/trash_bin.blend.
# WARNING: re-running this script OVERWRITES trash_bin.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/props_trash_bin.py
#
# Two meshes: `trash_bin` (body) and `trash_bin_flap` (the swing flap), the flap
# parented to the body with its origin on the hinge axis so it can be rotated
# about local X to swing open.

import math
import os
import sys

import bmesh

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "trash_bin"
L.new_scene()

parts = []
P = parts.append

BW, BD = 0.54, 0.46
z0, z1 = 0.05, 0.66
# base skirt and feet
P(L.box((BW - 0.02, BD - 0.02, 0.06), (0, 0, 0.03), "dark_metal", bevel=0.015))
# tapered body, with a knock in its lower front-right corner
shell = L.box((BW, BD, z1 - z0), (0, 0, (z0 + z1) / 2), "teal", bevel=0.045, seg=3, taper=(1.07, 1.07))


def dent(co):
    d = ((co.x - 0.17) ** 2 + (co.z - 0.2) ** 2) ** 0.5
    if co.y < -0.15 and d < 0.13:
        co.y += 0.06 * (1 - d / 0.13) ** 2
    return co


P(L.deform(shell, dent))
# ribs
for zz in (0.2, 0.5):
    s = 1.0 + 0.07 * (zz - z0) / (z1 - z0)
    P(L.box((BW * s + 0.02, BD * s + 0.02, 0.035), (0, 0, zz), "dark_metal", bevel=0.012))
# rim
P(L.box((BW * 1.07 + 0.04, BD * 1.07 + 0.04, 0.05), (0, 0, z1 + 0.01), "dark_metal", bevel=0.018))

# dome hood: half cylinder along X
R = BD * 1.07 / 2 + 0.01
zc = z1 + 0.035
hw = BW * 1.07 / 2 + 0.01


def half_cyl(r, x0, x1, a0, a1, n, mat, name):
    bm = bmesh.new()
    rings = []
    for x in (x0, x1):
        ring = [bm.verts.new((x, r * math.cos(math.radians(a0 + (a1 - a0) * i / n)),
                              zc + r * math.sin(math.radians(a0 + (a1 - a0) * i / n)))) for i in range(n + 1)]
        rings.append(ring)
    for i in range(n):
        bm.faces.new((rings[0][i], rings[0][i + 1], rings[1][i + 1], rings[1][i]))
    if a0 == 0 and a1 == 180:
        c0 = bm.verts.new((x0, 0, zc))
        c1 = bm.verts.new((x1, 0, zc))
        for i in range(n):
            bm.faces.new((c0, rings[0][i + 1], rings[0][i]))
            bm.faces.new((c1, rings[1][i], rings[1][i + 1]))
    else:
        # give the flap thickness
        inner = []
        for x in (x0, x1):
            inner.append([bm.verts.new((x, (r - 0.025) * math.cos(math.radians(a0 + (a1 - a0) * i / n)),
                                        zc + (r - 0.025) * math.sin(math.radians(a0 + (a1 - a0) * i / n))))
                          for i in range(n + 1)])
        for i in range(n):
            bm.faces.new((inner[0][i + 1], inner[0][i], inner[1][i], inner[1][i + 1]))
            bm.faces.new((rings[0][i], rings[0][i + 1], inner[0][i + 1], inner[0][i]))
            bm.faces.new((rings[1][i + 1], rings[1][i], inner[1][i], inner[1][i + 1]))
        bm.faces.new((rings[0][0], inner[0][0], inner[1][0], rings[1][0]))
        bm.faces.new((rings[0][n], rings[1][n], inner[1][n], inner[0][n]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    ob = L._obj_from_bm(bm, name, mat)
    return L.finish(ob, bevel=0.012, seg=2, angle=40)


P(half_cyl(R, -hw, hw, 0, 180, 14, "cream", "hood"))
# dark slot behind the flap so the opening reads
P(half_cyl(R + 0.004, -0.19, 0.19, 98, 172, 6, "rubber", "slot"))
# handles on the sides
for sx in (-1, 1):
    P(L.tube([(sx * (BW * 1.03 / 2), -0.1, 0.56), (sx * (BW * 1.03 / 2 + 0.05), -0.08, 0.56),
              (sx * (BW * 1.03 / 2 + 0.05), 0.08, 0.56), (sx * (BW * 1.03 / 2), 0.1, 0.56)],
             0.016, "dark_metal", sides=6))

# label: cream plate with "TRASH" and a little planet
yf = -BD / 2 - 0.006
fr = L.frame_from((0, yf, 0.36), (1, 0, 0), (0, 0, 1))
P(L.prism([[(-0.19, -0.07), (0.19, -0.07), (0.19, 0.07), (-0.19, 0.07)]], fr, 0.006, "cream", bevel=0.003))
P(L.text_mesh("TRASH", 0.09, L.frame_from((0, yf - 0.006, 0.36), (1, 0, 0), (0, 0, 1)), 0.004,
              "dark_metal", name="trash_txt"))
# rust and grime
# frames follow the body's taper so the decals sit on the surface
fr_f = L.frame_from((0, -BD / 2 + 0.0012 - 0.004, 0), (1, 0, 0), (0, -0.024, 1))
P(L.prism([[(-0.22, 0.08), (-0.1, 0.08), (-0.13, 0.12), (-0.18, 0.15), (-0.22, 0.14)],
           [(0.13, 0.08), (0.21, 0.08), (0.21, 0.14), (0.18, 0.11)],
           [(-0.06, 0.6), (0.04, 0.6), (0.01, 0.57), (-0.03, 0.55)]], fr_f, 0.004, "rust_stain"))
fr_r = L.frame_from((BW / 2 - 0.0016 + 0.004, 0, 0), (0, 1, 0), (0.031, 0, 1))
P(L.prism([[(-0.08, 0.6), (0.05, 0.6), (0.0, 0.56), (-0.06, 0.53)],
           [(-0.02, 0.08), (0.17, 0.08), (0.12, 0.14)]], fr_r, 0.004, "rust_stain"))

# silly bits: a banana peel draped over the hood, a squashed can by the foot
bx, by, bz = 0.12, 0.05, zc + R - 0.005
P(L.sphere(0.035, (bx, by, bz + 0.01), "hazard_yellow", seg=8, rings=5, scale=(1.6, 1.0, 0.6)))
for ang in (-50, 40, 160):
    a = math.radians(ang)
    P(L.tube([(bx, by, bz + 0.01), (bx + 0.07 * math.cos(a), by + 0.07 * math.sin(a), bz - 0.0),
              (bx + 0.1 * math.cos(a), by + 0.1 * math.sin(a), bz - 0.05)], 0.016, "hazard_yellow", sides=5))
P(L.cyl(0.035, 0.05, (0.38, -0.3, 0.036), "neon_red", verts=8, rot=(90, 0, 25), bevel=0.0))
P(L.cyl(0.036, 0.012, (0.38 + 0.01, -0.3 - 0.022, 0.037), "steel", verts=8, rot=(90, 0, 25), bevel=0.0))

body = L.join(parts, ID)

# swing flap (separate object, origin on the hinge axis)
flap = half_cyl(R + 0.008, -0.17, 0.17, 102, 168, 6, "rust", "flap")
flap = L.join([flap], ID + "_flap")
me = flap.data
for v in me.vertices:
    v.co.z -= zc
flap.location = (0, 0, zc)
flap.parent = body

L.socket("use", (0, -0.7, 0), face=(0, 1))   # -Y faces the bin
print("TRIS", L.tri_count())
L.setup_preview(figure=(-0.85, 0.35, 0))
L.render_preview(ID)
L.save("props", ID)
