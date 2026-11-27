# Bootstrap generator for assets/blend/props/pest_nest.blend.
# WARNING: re-running this script OVERWRITES pest_nest.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/mess_pest_nest.py
#
# A scuttler nest, 1 x 1 tile, about 0.6 m tall: a lumpy mound of chewed
# wrappers and cardboard with crushed cans, cable scraps and green slime
# stuck in it, a dark entrance hole at the front (-Y) with two glowing eyes
# peeping out, and a straw flagpole with a wrapper flag on top.

import math
import os
import random
import sys

from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "pest_nest"
L.new_scene()

L.M("cardboard", "#B08A5A", 0.9, 0.0)
L.M("trash_dark", "#4D4034", 0.95, 0.0)
L.M("slime", "#8FD14F", 0.12, 0.0)
L.M("slime_dark", "#5E9E36", 0.15, 0.0)
L.M("hole", "#120F0D", 0.95, 0.0)
L.M("eye_glow", "#F2FF7A", 0.3, 0.0, 4.0)
L.M("pupil", "#141210", 0.2, 0.0)
L.M("wrap_pink", "#F28DB2", 0.5, 0.0)

rnd = random.Random(11)
parts = []
P = parts.append

C = Vector((0.0, 0.05, 0.0))
R = Vector((0.37, 0.34, 0.38))


def bump(v):
    """Lumpy surface offset at a unit direction v."""
    return (0.06 * math.sin(5.1 * v.x + 1.3) * math.cos(4.3 * v.y + 0.4) + 0.04 * math.sin(7.7 * v.z + 2.0 * v.x)
            + 0.03 * math.cos(9.0 * v.y - 3.0 * v.z))


def surf(d, out=0.0):
    """Point on the mound surface in direction d (from C), plus its normal."""
    d = Vector(d).normalized()
    s = 1.0 + bump(d)
    p = C + Vector((d.x * R.x, d.y * R.y, d.z * R.z)) * s
    n = Vector((d.x / R.x, d.y / R.y, d.z / R.z)).normalized()
    return p + n * out, n


# ---------------------------------------------------------------- the mound
mound = L.sphere(1.0, (0, 0, 0), "grime", seg=22, rings=12)


def shape(co):
    d = co.normalized()
    if d.z < 0:
        d.z = 0.0
        d = d.normalized() if d.length > 0 else Vector((1, 0, 0))
    s = 1.0 + bump(d)
    p = C + Vector((d.x * R.x, d.y * R.y, max(d.z, 0.0) * R.z)) * s
    if co.z < 0:
        p.z = 0.0
    p.z = max(p.z, 0.0)
    return p


L.deform(mound, shape)
# smooth lumps: drop the sphere's sharp edges (set before the deform)
mound.data.attributes.remove(mound.data.attributes["sharp_edge"])
mound.data.set_sharp_from_angle(angle=math.radians(85))
# darker muck where it meets the floor
L.paint_faces(mound, "trash_dark", lambda c, n: c.z < 0.07)
P(mound)

# ---------------------------------------------------------------- entrance hole with eyes
hole_d = Vector((0.0, -1.0, 0.32))
hp, hn = surf(hole_d, 0.004)
fr_h = L.frame_from(tuple(hp), (1, 0, 0), tuple(Vector((0, 0, 1)) - hn * hn.z))
P(L.prism([L.circle2d(0, 0, 0.12, 16, ry=0.095)], fr_h, 0.012, "hole"))
# lumpy rim of chewed cardboard around it
rim = []
for i in range(17):
    a = 2 * math.pi * i / 16
    rim.append(hp + fr_h[1] * (0.13 * math.cos(a)) + fr_h[2] * (0.105 * math.sin(a)) - hn * 0.004)
P(L.tube(rim[:-1], 0.032, "cardboard", sides=6, closed=True))
# eyes peeping out of the dark
for sx in (-1, 1):
    ec = hp + fr_h[1] * (sx * 0.038) + fr_h[2] * 0.005 - hn * 0.004
    ec = hp + fr_h[1] * (sx * 0.045) + fr_h[2] * 0.008 - hn * 0.004
    P(L.sphere(0.032, tuple(ec), "eye_glow", seg=10, rings=6, scale=(1.0, 0.8, 1.15)))
    P(L.sphere(0.015, tuple(ec - hn * 0.022 + fr_h[1] * (sx * -0.006) + fr_h[2] * -0.004), "pupil", seg=8, rings=5,
               scale=(1.0, 0.6, 1.3)))

# ---------------------------------------------------------------- chewed cardboard flaps
for i, d in enumerate(((0.9, -0.1, 0.35), (-0.6, -0.3, 0.7), (0.3, 0.3, 0.9), (-0.4, 0.8, 0.5), (0.6, 0.7, 0.4),
                       (-0.9, 0.1, 0.3), (0.35, -0.5, 0.85), (-0.15, -0.4, 0.95))):
    p, n = surf(d, 0.003)
    P(ML.wrapper(tuple(p), (0.17, 0.14), "cardboard", rot_z=rnd.uniform(0, 360), crumple=0.03, seed=40 + i,
                 mat2="trash_dark" if i % 3 == 0 else None, normal=n))

# ---------------------------------------------------------------- crushed cans stuck in it
for (d, body, rz, tilt) in (((0.75, -0.4, 0.4), "neon_red", 20, 65), ((-0.7, -0.2, 0.55), "teal", -40, 50),
                            ((0.2, 0.5, 0.85), "hazard_yellow", 70, 30), ((-0.35, 0.7, 0.3), "neon_red", 140, 75)):
    p, n = surf(d, -0.03)
    q = n.to_track_quat("Z", "Y").to_euler()
    rot = (math.degrees(q.x) + rnd.uniform(-20, 20), math.degrees(q.y) + rnd.uniform(-20, 20), math.degrees(q.z))
    P(ML.can(tuple(p), rot, body=body, crush=0.5, flat=0.8, lean=0.25, verts=8))

for (d, body, rz) in (((0.5, -0.75, 0.15), "teal", 0), ((-0.85, 0.3, 0.2), "hazard_yellow", 0)):
    p, n = surf(d, -0.01)
    P(ML.can(tuple(p + Vector((0, 0, 0.01))), (90, 0, math.degrees(math.atan2(n.y, n.x)) + 90), body=body, crush=0.6,
             flat=0.7, verts=8))
# ---------------------------------------------------------------- wrappers plastered on
for (d, size, mat, mat2) in (((0.45, -0.75, 0.6), (0.14, 0.11), "hazard_yellow", "neon_red"),
                             ((-0.5, -0.55, 0.65), (0.12, 0.1), "teal", "cream"),
                             ((0.1, -0.2, 1.0), (0.16, 0.12), "cream", "neon_red"),
                             ((0.8, 0.3, 0.45), (0.13, 0.1), "wrap_pink", "cream"),
                             ((-0.75, 0.45, 0.5), (0.12, 0.12), "hazard_yellow", "teal"),
                             ((0.0, 0.85, 0.5), (0.14, 0.1), "cream", "rust")):
    p, n = surf(d, 0.004)
    P(ML.wrapper(tuple(p), size, mat, rot_z=rnd.uniform(0, 360), crumple=0.015, seed=rnd.randint(0, 99), mat2=mat2,
                 normal=n))

# ---------------------------------------------------------------- cable scraps poking out
for (d, mat, curl) in (((0.6, 0.1, 0.75), "rubber", 1), ((-0.55, -0.6, 0.35), "rust", -1),
                       ((-0.2, 0.4, 0.9), "teal", 1)):
    p, n = surf(d, -0.02)
    side = n.cross(Vector((0, 0, 1)))
    side = side.normalized() if side.length > 1e-3 else Vector((1, 0, 0))
    pts = [p, p + n * 0.06, p + n * 0.1 + side * 0.03 * curl, p + n * 0.11 + side * 0.07 * curl + Vector((0, 0, -0.02)),
           p + n * 0.08 + side * 0.09 * curl + Vector((0, 0, -0.04))]
    P(L.tube(pts, 0.009, mat, sides=5))
    P(L.cyl(0.011, 0.02, tuple(pts[-1]), "steel", verts=6, bevel=0.0))

# ---------------------------------------------------------------- slime
for (d, r) in (((0.3, -0.9, 0.55), 0.05), ((-0.25, -0.85, 0.25), 0.04), ((0.55, 0.55, 0.7), 0.045),
               ((-0.1, 0.1, 1.0), 0.05)):
    p, n = surf(d, 0.0)
    P(L.sphere(r, tuple(p), "slime", seg=10, rings=6, scale=(1.2, 1.2, 0.55)))
    # a drip running down
    P(L.sphere(r * 0.45, tuple(p + Vector((0, 0, -r * 1.3)) + n * 0.012), "slime", seg=6, rings=4, scale=(0.8, 0.8, 1.6)))
# puddle oozing out of the entrance
P(ML.splat((0.02, -0.36, 0.0), 0.085, "slime", seed=4, rot_z=10, depth=0.006, lobes=3, n=14))
P(ML.splat((-0.19, -0.3, 0.0), 0.045, "slime_dark", seed=7, depth=0.004, lobes=2))

# ---------------------------------------------------------------- straw flagpole with a wrapper flag
top, tn = surf((0.08, 0.15, 1.0), -0.06)
st_top = top + Vector((0.02, 0.0, 0.28))
P(L.tube([top, st_top], 0.009, "neon_red", sides=6))
P(L.tube([st_top, st_top + Vector((0.03, 0.0, 0.02))], 0.009, "neon_red", sides=6))
fr_fl = L.frame_from(tuple(st_top + Vector((0.0, 0.0, -0.11))), (0.95, -0.3, 0), (0, 0, 1))
P(L.prism([[(0.0, 0.0), (0.13, 0.03), (0.11, 0.065), (0.15, 0.1), (0.0, 0.1)]], fr_fl, 0.003, "hazard_yellow"))
P(L.prism([[(0.02, 0.035), (0.09, 0.045), (0.08, 0.065), (0.02, 0.06)]],
          L.frame_from(tuple(st_top + Vector((0.0, -0.004, -0.11))), (0.95, -0.3, 0), (0, 0, 1)), 0.003, "neon_red"))

# ---------------------------------------------------------------- crumbs, a bottle cap and a fish bone around the base
for i in range(7):
    a = rnd.uniform(0, 2 * math.pi)
    rr = rnd.uniform(0.38, 0.45)
    P(L.box((0.03, 0.025, 0.018), (rr * math.cos(a), 0.05 + rr * math.sin(a), 0.009),
            rnd.choice(["cardboard", "trash_dark", "cream"]), bevel=0.0, rot=(0, 0, rnd.uniform(0, 90))))
P(L.cyl(0.025, 0.012, (0.3, -0.33, 0.006), "neon_red", verts=10, bevel=0.0))
fx, fy = -0.32, -0.3
P(L.tube([(fx - 0.08, fy, 0.008), (fx + 0.06, fy + 0.02, 0.008)], 0.005, "cream", sides=4))
for i in range(4):
    x = fx - 0.05 + i * 0.03
    P(L.tube([(x, fy - 0.03, 0.006), (x + 0.004, fy + 0.005, 0.009), (x, fy + 0.04, 0.006)], 0.003, "cream", sides=3))
P(L.prism([[(fx + 0.05, fy + 0.02), (fx + 0.1, fy + 0.05), (fx + 0.1, fy - 0.01)]],
          L.frame_from((0, 0, 0.004), (1, 0, 0), (0, 1, 0)), 0.006, "cream"))

body = L.join(parts, ID)
# nothing below the floor: flatten whatever dips under it (hidden undersides)
L.deform(body, lambda co: Vector((co.x, co.y, max(co.z, 0.0))))
print("TRIS", L.tri_count())
L.setup_preview(figure=(-0.9, 1.3, 0), az=25, el=30)
L.render_preview(ID)
ML.tile_grid()
ML.game_view(ID, target=(0, 0, 0.2))
ML.aim_camera((0, -0.1, 0.2), 0, 14, 2.6)
ML.render_to(os.path.join(ML.TMP, "pest_nest_front.png"))
ML.aim_camera((0, 0, 0.2), 160, 40, 3.0)
ML.render_to(os.path.join(ML.TMP, "pest_nest_back.png"))
ML.remove_refs()
L.save("props", ID)
