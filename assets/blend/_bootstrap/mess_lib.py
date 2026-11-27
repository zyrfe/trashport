# Helpers for the "mess" batch generators (mess_*.py in this folder): stairs,
# lockers, pest traps and nests, litter, carts, mop buckets, the scuttler,
# the research bench and the neon sign.
#
# Wraps props_lib.py (palette, beveled primitives, sockets, save) without
# changing it, and adds what this batch needs on top: a game-distance camera,
# appending reference models from other .blend files for scale, and a scatter
# preview for litter.
#
# The generators that use this are one-time bootstrap scripts kept for
# reference. Re-running one OVERWRITES its .blend and any manual edits in it.

import math
import os
import random
import sys

import bpy
from mathutils import Matrix, Vector

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import props_lib as L  # noqa: E402

BLEND_ROOT = L.BLEND_ROOT
PREVIEW_DIR = L.PREVIEW_DIR
# scratch renders (extra angles) go here, never into the repo
TMP = os.environ.get("MESS_TMP", "/tmp/trashport_mess")
os.makedirs(TMP, exist_ok=True)


def append_object(category, asset_id, obj_name=None, col=None):
    """Append one mesh object from another asset's .blend into Preview.

    Only for scale references; remove it with remove_refs() before saving so
    the saved file stays clean (save() purges the orphaned data).
    """
    path = os.path.join(BLEND_ROOT, category, asset_id + ".blend")
    obj_name = obj_name or asset_id
    with bpy.data.libraries.load(path, link=False) as (src, dst):
        dst.objects = [n for n in src.objects if n == obj_name]
    ob = dst.objects[0]
    ob.name = "ref_" + asset_id
    (col or L.preview_col()).objects.link(ob)
    return ob


def ref_copy(ob, loc, rot_z=0.0):
    """Linked duplicate of a reference object, in Preview."""
    c = bpy.data.objects.new(ob.name + "_c", ob.data)
    c.location = loc
    c.rotation_euler = (0, 0, math.radians(rot_z))
    L.preview_col().objects.link(c)
    return c


def remove_refs():
    for ob in list(L.preview_col().objects):
        if ob.name.startswith("ref_") or ob.name.startswith("fig_") or "_pv" in ob.name:
            bpy.data.objects.remove(ob)
    for lib in list(bpy.data.libraries):
        bpy.data.libraries.remove(lib)


def aim_camera(target, az, el, dist, lens=50.0, res=None):
    sc = bpy.context.scene
    cam = sc.camera
    t = Vector(target)
    a, e = math.radians(az), math.radians(el)
    d = Vector((math.sin(a) * math.cos(e), -math.cos(a) * math.cos(e), math.sin(e)))
    cam.location = t + d * dist
    cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
    cam.data.lens = lens
    cam.data.clip_start = 0.05
    cam.data.clip_end = 300
    if res:
        sc.render.resolution_x, sc.render.resolution_y = res
    return cam


def render_to(path):
    sc = bpy.context.scene
    sc.render.filepath = path
    bpy.ops.render.render(write_still=True)
    return path


def game_view(asset_id, target=(0, 0, 0.3), az=40.0, el=40.0, dist=14.0, lens=50.0,
              res=(720, 480), suffix="_game"):
    """Render from the game camera's distance: ~40 degrees down, ~14 m away,
    the same framing the character previews use for <id>_game.png."""
    aim_camera(target, az, el, dist, lens, res)
    return render_to(os.path.join(PREVIEW_DIR, asset_id + suffix + ".png"))


def tile_grid(n=7, z=0.0005, col=None):
    """Faint 1 m tile lines on the preview ground (Preview only) so size reads."""
    import bmesh
    pc = col or L.preview_col()
    m = L.M("preview_tile_line", "#A8724C", 0.95, 0.0)
    bm = bmesh.new()
    half = n / 2
    w = 0.012
    for i in range(n + 1):
        c = -half + i
        for (x0, y0, x1, y1) in ((c - w, -half, c + w, half), (-half, c - w, half, c + w)):
            vs = [bm.verts.new((x0, y0, z)), bm.verts.new((x1, y0, z)),
                  bm.verts.new((x1, y1, z)), bm.verts.new((x0, y1, z))]
            bm.faces.new(vs)
    return L._obj_from_bm(bm, "preview_tiles", m, pc)


def flat(polys, frame, mat, name="flat", col=None):
    """Single-sided polygons (list of lists of (x, y)) in a drawing frame,
    facing the frame normal. A cheap decal: 1 face per polygon, no sides."""
    import bmesh
    o, u, v = frame
    bm = bmesh.new()
    for poly in polys:
        area = 0.0
        for i in range(len(poly)):
            x1, y1 = poly[i]
            x2, y2 = poly[(i + 1) % len(poly)]
            area += x1 * y2 - x2 * y1
        if area < 0:
            poly = list(reversed(poly))
        bm.faces.new([bm.verts.new(o + u * x + v * y) for (x, y) in poly])
    ob = L._obj_from_bm(bm, name, mat, col)
    return L.finish(ob)


def mop(foot, top, flop=True, n=11, spread=0.13, bounds=None, handle="dark_metal", grip="teal",
        strand=("mop_strand", "mop_dirty"), floor_z=0.0, sides=5, r=0.02):
    """A mop: handle from `foot` (the clamp) to `top`, and a head of strands.

    flop=True: the head lies on the floor in a clump, fanned away from the
    lean. flop=False: the strands hang straight down from the clamp (a mop
    standing in a bucket). bounds=(x0, x1, y0, y1) keeps strands inside.
    """
    foot, top = Vector(foot), Vector(top)
    for name, hexv in (("mop_strand", "#CFC6AC"), ("mop_dirty", "#8A8068")):
        L.M(name, hexv, 0.9, 0.0)
    out = []
    axis = (top - foot).normalized()
    out.append(L.tube([foot + axis * 0.02, top], 0.016, handle, sides=6))
    out.append(L.tube([top - axis * 0.2, top + axis * 0.02], 0.021, grip, sides=6))
    out.append(L.cyl(0.034, 0.06, tuple(foot + axis * 0.01), "steel", verts=8, bevel=0.0,
                     rot=tuple(math.degrees(a) for a in axis.to_track_quat("Z", "Y").to_euler())))
    lean = Vector((axis.x, axis.y, 0))
    lean = lean.normalized() if lean.length > 1e-4 else Vector((0, 1, 0))
    rnd = random.Random(3)

    def inside(p):
        if bounds is None:
            return True
        return bounds[0] + r <= p.x <= bounds[1] - r and bounds[2] + r <= p.y <= bounds[3] - r

    for i in range(n):
        a = 2 * math.pi * i / n + rnd.uniform(-0.15, 0.15)
        d = Vector((math.cos(a), math.sin(a), 0))
        mat = strand[1] if i % 3 == 0 else strand[0]
        if flop:
            ln = spread * (0.7 + 0.45 * max(0.0, -d.dot(lean))) * rnd.uniform(0.85, 1.1)
            while True:
                pts = [foot + Vector((0, 0, -0.01)), foot + d * 0.05 + Vector((0, 0, -0.03)),
                       Vector((foot.x, foot.y, floor_z + r)) + d * (ln * 0.75),
                       Vector((foot.x, foot.y, floor_z + r * 0.9)) + d * ln]
                if all(inside(p) for p in pts) or ln < 0.05:
                    break
                ln *= 0.9
        else:
            hang = 0.16 * rnd.uniform(0.85, 1.1)
            pts = [foot + d * 0.015, foot + d * 0.04 + Vector((0, 0, -0.05)),
                   foot + d * 0.05 + Vector((0, 0, -hang))]
        out.append(L.tube(pts, r, mat, sides=sides))
    if flop:
        c = Vector((foot.x, foot.y, floor_z + spread * 0.55 * 0.75 + 0.002)) - lean * 0.02
        out.append(L.sphere(spread * 0.55, tuple(c), strand[0], seg=10, rings=6, scale=(1.2, 1.2, 0.75)))
    return out


def can(loc, rot=(0, 0, 0), body="neon_red", band="cream", r=0.033, h=0.12, crush=0.55, flat=1.0,
        verts=8, name="can", lean=0.0):
    """A crushed drink can: a pinched lathe with a cream band round the waist
    and steel ends, in the drink cabinet's colours. Local Z is the can's axis,
    the base at local z = 0; `flat` < 1 squashes it sideways (stepped on),
    `lean` bends the top half over. Low poly: about 8 * 6 * 2 + 12 tris."""
    import bmesh
    prof = [(0.0, 0.0), (r * 0.92, 0.0), (r, h * 0.08), (r, h * 0.33), (r * crush, h * 0.5), (r, h * 0.67),
            (r, h * 0.92), (r * 0.85, h), (0.0, h)]
    mats = [L.M(body), L.M(band), L.M("steel")]
    bm = bmesh.new()
    rings = []
    for (rr, zz) in prof:
        if rr <= 1e-6:
            rings.append([bm.verts.new((0, 0, zz))])
        else:
            rings.append([bm.verts.new((rr * math.cos(2 * math.pi * i / verts),
                                        rr * math.sin(2 * math.pi * i / verts), zz)) for i in range(verts)])
    for k, (ra, rb) in enumerate(zip(rings[:-1], rings[1:])):
        zc = (prof[k][1] + prof[k + 1][1]) / 2
        mi = 2 if (zc < h * 0.04 or zc > h * 0.96) else (1 if h * 0.3 < zc < h * 0.7 else 0)
        for i in range(verts):
            j = (i + 1) % verts
            if len(ra) == 1:
                f = bm.faces.new((ra[0], rb[i], rb[j]))
            elif len(rb) == 1:
                f = bm.faces.new((ra[i], ra[j], rb[0]))
            else:
                f = bm.faces.new((ra[i], ra[j], rb[j], rb[i]))
            f.material_index = mi
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    for v in bm.verts:
        v.co.x *= flat
        if lean and v.co.z > h * 0.5:
            v.co.x += lean * (v.co.z - h * 0.5)
    bm.transform(L._mat_tf(loc, rot))
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    for m in mats:
        me.materials.append(m)
    ob = bpy.data.objects.new(name, me)
    L._link(ob)
    return L.finish(ob, sharp_angle=50)


def wrapper(loc, size, mat, rot_z=0.0, crumple=0.012, seed=0, nx=3, ny=3, mat2=None, name="wrapper",
            normal=None):
    """A crumpled flat wrapper: an nx x ny grid with jittered heights, a cheap
    single-sided sheet. mat2 colours a stripe across the middle row. normal
    tilts the sheet to lie on a sloped surface."""
    import bmesh
    rnd = random.Random(seed)
    sx, sy = size
    bm = bmesh.new()
    grid = []
    for j in range(ny + 1):
        row = []
        for i in range(nx + 1):
            x = (i / nx - 0.5) * sx + rnd.uniform(-0.12, 0.12) * sx / nx
            y = (j / ny - 0.5) * sy + rnd.uniform(-0.12, 0.12) * sy / ny
            edge = i in (0, nx) or j in (0, ny)
            z = rnd.uniform(0.2, 1.0) * crumple * (0.5 if edge else 1.0)
            row.append(bm.verts.new((x, y, z)))
        grid.append(row)
    for j in range(ny):
        for i in range(nx):
            f = bm.faces.new((grid[j][i], grid[j][i + 1], grid[j + 1][i + 1], grid[j + 1][i]))
            f.material_index = 1 if (mat2 and j == ny // 2) else 0
    rotm = Matrix.Rotation(math.radians(rot_z), 4, "Z")
    if normal is not None:
        rotm = Vector((0, 0, 1)).rotation_difference(Vector(normal).normalized()).to_matrix().to_4x4() @ rotm
    bm.transform(Matrix.Translation(Vector(loc)) @ rotm)
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    me.materials.append(L.M(mat))
    if mat2:
        me.materials.append(L.M(mat2))
    ob = bpy.data.objects.new(name, me)
    L._link(ob)
    return L.finish(ob, sharp_angle=80)


def splat(loc, r, mat, n=12, seed=0, rot_z=0.0, depth=0.003, lobes=5, name="splat"):
    """A flat splat or puddle: a wobbly blob outline with a few droplets."""
    rnd = random.Random(seed)
    pts = []
    ph = rnd.uniform(0, 6.28)
    for i in range(n):
        a = 2 * math.pi * i / n
        rr = r * (0.8 + 0.25 * math.sin(lobes * a + ph) + rnd.uniform(-0.08, 0.08))
        pts.append((rr * math.cos(a), rr * math.sin(a)))
    polys = [pts]
    for k in range(3):
        a = rnd.uniform(0, 6.28)
        d = r * rnd.uniform(1.2, 1.5)
        polys.append(L.circle2d(d * math.cos(a), d * math.sin(a), r * rnd.uniform(0.1, 0.18), 5))
    fr = L.frame_from(loc, (math.cos(math.radians(rot_z)), math.sin(math.radians(rot_z)), 0),
                      (-math.sin(math.radians(rot_z)), math.cos(math.radians(rot_z)), 0))
    return L.prism(polys, fr, depth, mat, name=name)


def scatter_copies(ob, n, radius, seed=1, min_gap=0.0):
    """Linked duplicates of `ob` in Preview at random spots and rotations."""
    rnd = random.Random(seed)
    out = []
    pts = []
    tries = 0
    while len(out) < n and tries < 2000:
        tries += 1
        p = (rnd.uniform(-radius, radius), rnd.uniform(-radius, radius))
        if any((p[0] - q[0]) ** 2 + (p[1] - q[1]) ** 2 < min_gap ** 2 for q in pts):
            continue
        pts.append(p)
        c = bpy.data.objects.new(ob.name + "_pv%d" % len(out), ob.data)
        c.location = (p[0], p[1], 0)
        c.rotation_euler = (0, 0, rnd.uniform(0, 2 * math.pi))
        L.preview_col().objects.link(c)
        out.append(c)
    return out
