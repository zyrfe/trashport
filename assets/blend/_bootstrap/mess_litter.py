# Bootstrap generator for assets/blend/props/litter_a.blend, litter_b.blend and
# litter_c.blend.
# WARNING: re-running this script OVERWRITES all three .blend files and any
# manual edits made to them in Blender. The .blend files are the source of
# truth; this script is kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/mess_litter.py [-- a b c]
#
# Three small, flat clusters of rubbish, each well inside 1 x 1 and under 400
# triangles, meant to be scattered in large numbers at random rotations:
#   litter_a  two crushed cans in the drink cabinet's colours and a wrapper
#   litter_b  a tipped-over cup with a straw, its spilled drink, a wrapper
#   litter_c  a squashed food box, a splat of green sludge, a can, a bottle cap

import math
import os
import sys

import bpy

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402


def mats():
    L.M("sludge", "#86B84A", 0.2, 0.0)
    L.M("spill", "#7A4A2A", 0.15, 0.0)
    L.M("cup_white", "#F3ECDA", 0.5, 0.0)
    L.M("bun", "#C98A4B", 0.7, 0.0)


def lying_can(x, y, rz, body, r=0.033, h=0.12, flat=0.7, crush=0.55, lean=0.0):
    # axis along +X of the can's own frame, squashed vertically, resting on the floor
    return ML.can((x, y, r * flat), (0, 90, rz), body=body, r=r, h=h, crush=crush, flat=flat, verts=8, lean=lean)


def floor_flat(polys, mat, z=0.003, rot=0.0, at=(0, 0)):
    c, s = math.cos(math.radians(rot)), math.sin(math.radians(rot))
    fr = L.frame_from((at[0], at[1], z), (c, s, 0), (-s, c, 0))
    return ML.flat(polys, fr, mat)


def blob(r, n=12, seed=0, lobes=3, amp=0.22):
    import random
    rnd = random.Random(seed)
    ph = rnd.uniform(0, 6.28)
    pts = []
    for i in range(n):
        a = 2 * math.pi * i / n
        rr = r * (1.0 + amp * math.sin(lobes * a + ph) + rnd.uniform(-0.06, 0.06))
        pts.append((rr * math.cos(a), rr * math.sin(a)))
    return pts


def build_a():
    parts = []
    parts.append(lying_can(-0.12, 0.04, 25, "neon_red", lean=0.0))
    parts.append(lying_can(0.06, -0.1, -70, "teal", flat=0.55, crush=0.45))
    parts.append(ML.wrapper((0.12, 0.12, 0.004), (0.13, 0.1), "hazard_yellow", rot_z=20, crumple=0.02, seed=3,
                            mat2="neon_red"))
    parts.append(floor_flat([blob(0.07, seed=2)], "spill", at=(-0.05, -0.05), rot=10, z=0.002))
    parts.append(floor_flat([L.circle2d(0.2, -0.04, 0.02, 6), L.circle2d(-0.24, -0.1, 0.015, 5)], "spill", z=0.002))
    return parts


def build_b():
    parts = []
    # the cup: a tapered tube lying on its side, a lid, a bent straw
    cup = L.lathe([(0.0, 0.0), (0.034, 0.0), (0.046, 0.13), (0.0, 0.13)], (0, 0, 0), "cup_white", verts=8,
                  sharp_angle=50)
    band = L.lathe([(0.0405, 0.05), (0.0445, 0.1), (0.0, 0.1)], (0, 0, 0), "neon_red", verts=8, sharp_angle=50,
                   cap=False)
    lid = L.cyl(0.05, 0.014, (0, 0, 0.135), "cream", verts=8, bevel=0.0)
    straw = L.tube([(0.01, 0.0, 0.13), (0.015, 0.0, 0.2), (0.03, 0.0, 0.23)], 0.006, "neon_red", sides=4)
    c = L.join([cup, band, lid, straw], "cup")
    from mathutils import Matrix
    # lay it down: axis along +Y, resting on its side, tilted a touch
    c.data.transform(Matrix.Translation((-0.04, -0.12, 0.04)) @ Matrix.Rotation(math.radians(-60), 4, "Z") @
                     Matrix.Rotation(math.radians(-87), 4, "X"))
    parts.append(c)
    # spilled drink running out of the lid
    parts.append(floor_flat([blob(0.11, n=14, seed=5, lobes=2, amp=0.3)], "spill", at=(0.12, 0.04), rot=-20,
                            z=0.002))
    parts.append(floor_flat([L.circle2d(0.27, 0.12, 0.02, 6), L.circle2d(0.24, -0.08, 0.014, 5)], "spill", z=0.002))
    parts.append(ML.wrapper((-0.17, 0.12, 0.004), (0.12, 0.09), "teal", rot_z=-30, crumple=0.018, seed=8,
                            mat2="cream"))
    return parts


def build_c():
    parts = []
    # a squashed clamshell food box, lid flopped open
    parts.append(L.box((0.14, 0.12, 0.03), (-0.06, 0.02, 0.015), "teal", bevel=0.0, rot=(0, 0, 15)))
    from mathutils import Matrix
    # the lid flopped open past the hinge, lying on the floor, its cream inside up
    lid = L.box((0.14, 0.12, 0.012), (0, 0, 0.006), "teal", bevel=0.0)
    lid.data.transform(Matrix.Translation((-0.06, 0.02, 0.0)) @ Matrix.Rotation(math.radians(15), 4, "Z") @
                       Matrix.Translation((0, 0.125, 0.0)))
    parts.append(lid)
    rz = math.radians(15)
    lx, ly = -0.06 - 0.125 * math.sin(rz), 0.02 + 0.125 * math.cos(rz)
    parts.append(floor_flat([[(-0.06, -0.05), (0.06, -0.05), (0.06, 0.05), (-0.06, 0.05)]], "cream", z=0.0125,
                            rot=15, at=(lx, ly)))
    parts.append(floor_flat([[(-0.06, -0.05), (0.06, -0.05), (0.06, 0.05), (-0.06, 0.05)]], "cream", z=0.0305,
                            rot=15, at=(-0.06, 0.02)))
    # a half-eaten grub roll left in the box
    parts.append(L.sphere(0.045, (-0.065, 0.015, 0.045), "bun", seg=8, rings=5, scale=(1.3, 0.8, 0.55),
                          rot=(0, 0, 15)))
    parts.append(L.cyl(0.03, 0.06, (-0.065, 0.015, 0.042), "rust", verts=6, rot=(0, 90, 15), bevel=0.0))
    # green sludge splat
    parts.append(floor_flat([blob(0.09, n=14, seed=9, lobes=3, amp=0.25)], "sludge", at=(0.13, -0.08), z=0.002))
    parts.append(floor_flat([L.circle2d(0.27, -0.02, 0.02, 6), L.circle2d(0.05, -0.2, 0.016, 5),
                             L.circle2d(0.22, -0.2, 0.012, 5)], "sludge", z=0.002))
    # a can and a bottle cap
    parts.append(lying_can(0.06, 0.15, 160, "hazard_yellow", flat=0.65))
    parts.append(L.cyl(0.022, 0.01, (-0.2, -0.12, 0.005), "neon_red", verts=8, bevel=0.0))
    return parts


VARIANTS = {"a": build_a, "b": build_b, "c": build_c}
SCALE = 1.4


def make(key):
    aid = "litter_" + key
    L.new_scene()
    mats()
    body = L.join(VARIANTS[key](), aid)
    # drawn at real size, then blown up a bit so a littered tile reads from the
    # game camera (the same cartoon exaggeration as the trash bin's banana)
    from mathutils import Matrix
    body.data.transform(Matrix.Scale(SCALE, 4))
    print("TRIS", aid, L.tri_count())
    L.setup_preview(az=35, el=40, margin=1.6)
    L.render_preview(aid)
    # game view: a grey tiled floor and a handful of copies at random rotations
    tile = ML.append_object("structures", "floor_tile")
    tile.location = (0, 0, -0.032)
    for ix in range(-3, 4):
        for iy in range(-3, 4):
            if (ix, iy) != (0, 0):
                ML.ref_copy(tile, (ix, iy, -0.032))
    bpy.data.objects["preview_ground"].location.z = -0.06
    ML.scatter_copies(body, 6, 2.5, seed=ord(key), min_gap=0.8)
    L.scale_figure((-1.2, 1.4, 0))
    ML.game_view(aid, target=(0, 0, 0.1))
    ML.remove_refs()
    L.save("props", aid)


if __name__ == "__main__":
    keys = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else list(VARIANTS)
    for k in keys:
        make(k)
