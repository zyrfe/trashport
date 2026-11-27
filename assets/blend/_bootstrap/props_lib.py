# Shared helpers for the Trashport prop, structure and ship bootstrap generators
# (props_*.py, structures_*.py, ships_*.py in this folder).
#
# These generators are one-time bootstrap scripts kept for reference. The .blend
# files they write are the source of truth and get edited by hand afterwards.
# Re-running a generator OVERWRITES its .blend and any manual edits in it.
#
# Conventions (see CLAUDE.md "Asset contract"): 1 unit = 1 m, Z up, front faces -Y,
# origin at floor level at the centre of the footprint, only the `Export`
# collection is exported, sockets are empties named `socket.<name>` in `Export`.

import math
import os

import bmesh
import bpy
from mathutils import Matrix, Vector

HERE = os.path.dirname(os.path.abspath(__file__))
BLEND_ROOT = os.path.dirname(HERE)  # assets/blend
PREVIEW_DIR = os.path.join(BLEND_ROOT, "_previews")


# --------------------------------------------------------------------------
# Palette and materials
# --------------------------------------------------------------------------

def _srgb_to_lin(c):
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def hexcol(h, a=1.0):
    h = h.lstrip("#")
    r, g, b = (int(h[i:i + 2], 16) / 255.0 for i in (0, 2, 4))
    return (_srgb_to_lin(r), _srgb_to_lin(g), _srgb_to_lin(b), a)


# name: (hex, roughness, metallic, emission strength, alpha)
# The first ten are the shared Trashport palette; the rest are support shades.
MATS = {
    "sand_panel": ("#D8C39A", 0.65, 0.1, 0.0, 1.0),
    "cream": ("#EFE3C2", 0.55, 0.05, 0.0, 1.0),
    "rust": ("#C8552B", 0.6, 0.1, 0.0, 1.0),
    "teal": ("#2FA39A", 0.5, 0.1, 0.0, 1.0),
    "neon_red": ("#FF4B3E", 0.45, 0.05, 0.0, 1.0),
    "dark_metal": ("#4A4E57", 0.45, 0.55, 0.0, 1.0),
    "concrete": ("#9A938A", 0.92, 0.0, 0.0, 1.0),
    "hazard_yellow": ("#E8B22A", 0.55, 0.05, 0.0, 1.0),
    "glass": ("#9AD4E8", 0.1, 0.0, 0.0, 0.18),
    "amber_light": ("#FFB347", 0.3, 0.0, 2.0, 1.0),
    # support shades
    "rust_stain": ("#8A3F22", 0.85, 0.2, 0.0, 1.0),
    "grime": ("#6B5A45", 0.95, 0.0, 0.0, 1.0),
    "rubber": ("#2A2B30", 0.85, 0.0, 0.0, 1.0),
    "steel": ("#AEB2B8", 0.35, 0.8, 0.0, 1.0),
    "concrete_dark": ("#7E776E", 0.95, 0.0, 0.0, 1.0),
    "concrete_light": ("#ABA59C", 0.92, 0.0, 0.0, 1.0),
    "hazard_yellow_worn": ("#C9A75A", 0.8, 0.0, 0.0, 1.0),
    "glass_dark": ("#3E6D7E", 0.1, 0.2, 0.0, 1.0),
    "neon_red_glow": ("#FF4B3E", 0.4, 0.0, 5.0, 1.0),
    "cream_glow": ("#FFF4DA", 0.4, 0.0, 3.0, 1.0),
    "teal_glow": ("#4FE3D6", 0.4, 0.0, 4.0, 1.0),
    "interior_glow": ("#DDF3FA", 0.5, 0.0, 1.6, 1.0),
}


def M(name, hexv=None, rough=0.6, metal=0.0, emit=0.0, alpha=1.0):
    """Get or create a Principled BSDF material. Palette names need no colour."""
    if isinstance(name, bpy.types.Material):
        return name
    mat = bpy.data.materials.get(name)
    if mat is not None:
        return mat
    if hexv is None:
        hexv, rough, metal, emit, alpha = MATS[name]
    mat = bpy.data.materials.new(name)
    nt = mat.node_tree
    bsdf = nt.nodes.get("Principled BSDF")
    col = hexcol(hexv)
    bsdf.inputs["Base Color"].default_value = col
    bsdf.inputs["Roughness"].default_value = rough
    bsdf.inputs["Metallic"].default_value = metal
    if emit > 0:
        bsdf.inputs["Emission Color"].default_value = col
        bsdf.inputs["Emission Strength"].default_value = emit
    if alpha < 1.0:
        bsdf.inputs["Alpha"].default_value = alpha
        mat.surface_render_method = "BLENDED"
        mat.use_transparent_shadow = True
    mat.diffuse_color = (col[0], col[1], col[2], alpha)
    mat.roughness = rough
    mat.metallic = metal
    return mat


# --------------------------------------------------------------------------
# Scene setup
# --------------------------------------------------------------------------

def new_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    sc = bpy.context.scene
    sc.unit_settings.system = "METRIC"
    sc.unit_settings.scale_length = 1.0
    exp = bpy.data.collections.new("Export")
    prev = bpy.data.collections.new("Preview")
    sc.collection.children.link(exp)
    sc.collection.children.link(prev)
    return exp, prev


def export_col():
    return bpy.data.collections["Export"]


def preview_col():
    return bpy.data.collections["Preview"]


def _link(ob, col=None):
    (col or export_col()).objects.link(ob)
    return ob


# --------------------------------------------------------------------------
# Mesh building
# --------------------------------------------------------------------------

def _obj_from_bm(bm, name, mat, col=None):
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    ob = bpy.data.objects.new(name, me)
    if mat is not None:
        me.materials.append(M(mat) if isinstance(mat, str) else mat)
    _link(ob, col)
    return ob


def _mat_tf(loc=(0, 0, 0), rot=(0, 0, 0)):
    """Matrix from location and XYZ Euler rotation in degrees."""
    from mathutils import Euler
    r = Euler([math.radians(a) for a in rot], "XYZ").to_matrix().to_4x4()
    return Matrix.Translation(Vector(loc)) @ r


def finish(ob, bevel=0.0, seg=2, angle=30.0, weighted=False, sharp_angle=35.0):
    """Shade smooth and (optionally) bevel the object, applying the modifier.

    bevel > 0 uses an angle-limited bevel with hardened normals, so flat faces
    stay flat and the rounded edges catch the light. weighted=True limits the
    bevel to edges that carry a bevel weight.
    """
    me = ob.data
    me.shade_smooth()
    if bevel > 0:
        mod = ob.modifiers.new("Bevel", "BEVEL")
        mod.width = bevel
        mod.segments = seg
        mod.limit_method = "WEIGHT" if weighted else "ANGLE"
        mod.angle_limit = math.radians(angle)
        mod.harden_normals = True
        mod.use_clamp_overlap = True
        mod.miter_outer = "MITER_ARC"
        apply_modifiers(ob)
    else:
        me.set_sharp_from_angle(angle=math.radians(sharp_angle))
    return ob


def apply_modifiers(ob):
    if not ob.modifiers:
        return ob
    dg = bpy.context.evaluated_depsgraph_get()
    ev = ob.evaluated_get(dg)
    me = bpy.data.meshes.new_from_object(ev, preserve_all_data_layers=True, depsgraph=dg)
    old = ob.data
    ob.modifiers.clear()
    ob.data = me
    me.name = old.name
    bpy.data.meshes.remove(old)
    return ob


def box(size, loc=(0, 0, 0), mat="cream", bevel=0.02, seg=2, rot=(0, 0, 0),
        name="box", taper=None, bevel_axes=None, col=None):
    """Box of `size` centred at `loc`. taper=(sx, sy) scales the top face.

    bevel_axes: a string like "X" or "XZ" to bevel only edges parallel to those
    axes (for pieces that must tile seamlessly at their ends).
    """
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    for v in bm.verts:
        v.co.x *= size[0]
        v.co.y *= size[1]
        v.co.z *= size[2]
        if taper and v.co.z > 0:
            v.co.x *= taper[0]
            v.co.y *= taper[1]
    weighted = False
    if bevel_axes and bevel > 0:
        weighted = True
        lay = bm.edges.layers.float.new("bevel_weight_edge")
        axes = {"X": Vector((1, 0, 0)), "Y": Vector((0, 1, 0)), "Z": Vector((0, 0, 1))}
        for e in bm.edges:
            d = (e.verts[1].co - e.verts[0].co).normalized()
            if any(abs(d.dot(axes[a])) > 0.99 for a in bevel_axes):
                e[lay] = 1.0
    bm.transform(_mat_tf(loc, rot))
    ob = _obj_from_bm(bm, name, mat, col)
    return finish(ob, bevel=bevel, seg=seg, weighted=weighted)


def cyl(r, h, loc=(0, 0, 0), mat="dark_metal", verts=16, rot=(0, 0, 0), r2=None,
        bevel=0.01, seg=2, name="cyl", caps=True, col=None):
    """Cylinder (or cone with r2) along local Z, centred at loc, then rotated."""
    bm = bmesh.new()
    bmesh.ops.create_cone(bm, cap_ends=caps, cap_tris=False, segments=verts,
                          radius1=r, radius2=r if r2 is None else r2, depth=h)
    bm.transform(_mat_tf(loc, rot))
    ob = _obj_from_bm(bm, name, mat, col)
    ang = max(30.0, 360.0 / verts + 12.0)
    return finish(ob, bevel=bevel, seg=seg, angle=ang, sharp_angle=ang)


def sphere(r, loc=(0, 0, 0), mat="cream", seg=12, rings=8, scale=(1, 1, 1),
           rot=(0, 0, 0), name="sphere", col=None):
    bm = bmesh.new()
    bmesh.ops.create_uvsphere(bm, u_segments=seg, v_segments=rings, radius=r)
    for v in bm.verts:
        v.co.x *= scale[0]
        v.co.y *= scale[1]
        v.co.z *= scale[2]
    bm.transform(_mat_tf(loc, rot))
    ob = _obj_from_bm(bm, name, mat, col)
    return finish(ob, sharp_angle=60)


def pane(w, h, loc=(0, 0, 0), mat="glass", rot=(0, 0, 0), name="pane", col=None):
    """Single-sided quad (w along X, h along Z) facing -Y, then rotated.

    Used for glass so a pane is one blended layer, not two.
    """
    bm = bmesh.new()
    vs = [bm.verts.new((x, 0, z)) for (x, z) in
          ((-w / 2, -h / 2), (w / 2, -h / 2), (w / 2, h / 2), (-w / 2, h / 2))]
    bm.faces.new(vs)
    bm.transform(_mat_tf(loc, rot))
    ob = _obj_from_bm(bm, name, mat, col)
    return finish(ob)


def ngon(points, mat="glass", name="ngon", col=None):
    """Single face through 3D points (for glass panes of any outline)."""
    bm = bmesh.new()
    bm.faces.new([bm.verts.new(p) for p in points])
    ob = _obj_from_bm(bm, name, mat, col)
    return finish(ob)


def lathe(profile, loc=(0, 0, 0), mat="dark_metal", verts=16, rot=(0, 0, 0),
          name="lathe", sharp_angle=40.0, bevel=0.0, seg=2, col=None, cap=True):
    """Revolve a (radius, z) profile around local Z. Ends with r>0 are capped."""
    bm = bmesh.new()
    rings = []
    for (rr, zz) in profile:
        ring = []
        if rr <= 1e-6:
            ring = [bm.verts.new((0, 0, zz))]
        else:
            for i in range(verts):
                a = 2 * math.pi * i / verts
                ring.append(bm.verts.new((rr * math.cos(a), rr * math.sin(a), zz)))
        rings.append(ring)
    for ra, rb in zip(rings[:-1], rings[1:]):
        if len(ra) == 1 and len(rb) == 1:
            continue
        for i in range(verts):
            j = (i + 1) % verts
            if len(ra) == 1:
                bm.faces.new((ra[0], rb[i], rb[j]))
            elif len(rb) == 1:
                bm.faces.new((ra[i], ra[j], rb[0]))
            else:
                bm.faces.new((ra[i], ra[j], rb[j], rb[i]))
    if cap:
        if len(rings[0]) > 1:
            bm.faces.new(list(reversed(rings[0])))
        if len(rings[-1]) > 1:
            bm.faces.new(rings[-1])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bm.transform(_mat_tf(loc, rot))
    ob = _obj_from_bm(bm, name, mat, col)
    return finish(ob, bevel=bevel, seg=seg, angle=sharp_angle, sharp_angle=sharp_angle)


def tube(points, r, mat="rubber", sides=8, closed=False, caps=True, name="tube",
         sharp_angle=50.0, col=None):
    """Sweep a circle of radius r along a polyline (list of xyz)."""
    pts = [Vector(p) for p in points]
    n = len(pts)
    bm = bmesh.new()
    # tangents
    tans = []
    for i in range(n):
        if closed:
            t = (pts[(i + 1) % n] - pts[i - 1])
        elif i == 0:
            t = pts[1] - pts[0]
        elif i == n - 1:
            t = pts[-1] - pts[-2]
        else:
            t = (pts[i + 1] - pts[i - 1])
        tans.append(t.normalized())
    # parallel transport frame
    up = Vector((0, 0, 1)) if abs(tans[0].z) < 0.9 else Vector((1, 0, 0))
    nrm = tans[0].cross(up).normalized()
    rings = []
    for i in range(n):
        if i > 0:
            axis = tans[i - 1].cross(tans[i])
            if axis.length > 1e-6:
                ang = tans[i - 1].angle(tans[i])
                nrm = (Matrix.Rotation(ang, 3, axis.normalized()) @ nrm)
        bin_ = tans[i].cross(nrm).normalized()
        ring = []
        for s in range(sides):
            a = 2 * math.pi * s / sides
            off = (nrm * math.cos(a) + bin_ * math.sin(a)) * r
            ring.append(bm.verts.new(pts[i] + off))
        rings.append(ring)
    segs = n if closed else n - 1
    for i in range(segs):
        ra, rb = rings[i], rings[(i + 1) % n]
        for s in range(sides):
            t = (s + 1) % sides
            bm.faces.new((ra[s], ra[t], rb[t], rb[s]))
    if caps and not closed:
        bm.faces.new(list(reversed(rings[0])))
        bm.faces.new(rings[-1])
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    ob = _obj_from_bm(bm, name, mat, col)
    return finish(ob, sharp_angle=sharp_angle)


def torus(R, r, loc=(0, 0, 0), rot=(0, 0, 0), mat="rubber", seg=24, sides=8,
          name="torus", arc=360.0, col=None):
    pts = []
    full = abs(arc - 360.0) < 1e-3
    count = seg if full else seg + 1
    for i in range(count):
        a = math.radians(arc) * i / seg
        p = _mat_tf(loc, rot) @ Vector((R * math.cos(a), R * math.sin(a), 0))
        pts.append(p)
    return tube(pts, r, mat=mat, sides=sides, closed=full, name=name)


def frame_from(origin, u, v):
    """A 2D drawing frame: point (x, y) maps to origin + x*u + y*v."""
    return (Vector(origin), Vector(u).normalized(), Vector(v).normalized())


def prism(polys, frame, depth, mat, name="prism", z0=0.0, bevel=0.0, seg=1,
          col=None, sharp_angle=30.0):
    """Extrude 2D polygons (list of lists of (x, y)) along the frame normal.

    The shape spans z0..z0+depth along the normal (u x v).
    """
    o, u, v = frame
    nrm = u.cross(v).normalized()
    bm = bmesh.new()
    for poly in polys:
        if len(poly) < 3:
            continue
        # ensure CCW
        area = 0.0
        for i in range(len(poly)):
            x1, y1 = poly[i]
            x2, y2 = poly[(i + 1) % len(poly)]
            area += x1 * y2 - x2 * y1
        if area < 0:
            poly = list(reversed(poly))
        bot = [bm.verts.new(o + u * x + v * y + nrm * z0) for (x, y) in poly]
        top = [bm.verts.new(o + u * x + v * y + nrm * (z0 + depth)) for (x, y) in poly]
        bm.faces.new(top)
        bm.faces.new(list(reversed(bot)))
        k = len(poly)
        for i in range(k):
            j = (i + 1) % k
            bm.faces.new((bot[i], bot[j], top[j], top[i]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    ob = _obj_from_bm(bm, name, mat, col)
    return finish(ob, bevel=bevel, seg=seg, sharp_angle=sharp_angle)


def circle2d(cx, cy, r, n=24, ry=None, rot=0.0):
    ry = r if ry is None else ry
    c, s = math.cos(math.radians(rot)), math.sin(math.radians(rot))
    out = []
    for i in range(n):
        a = 2 * math.pi * i / n
        x, y = r * math.cos(a), ry * math.sin(a)
        out.append((cx + x * c - y * s, cy + x * s + y * c))
    return out


def arc_quads(cx, cy, a_out, b_out, a_in, b_in, t0, t1, n, rot=0.0):
    """Quads of an elliptical annulus between angles t0..t1 (degrees)."""
    c, s = math.cos(math.radians(rot)), math.sin(math.radians(rot))

    def P(a, b, t):
        x, y = a * math.cos(t), b * math.sin(t)
        return (cx + x * c - y * s, cy + x * s + y * c)
    quads = []
    for i in range(n):
        ta = math.radians(t0 + (t1 - t0) * i / n)
        tb = math.radians(t0 + (t1 - t0) * (i + 1) / n)
        quads.append([P(a_out, b_out, ta), P(a_out, b_out, tb), P(a_in, b_in, tb), P(a_in, b_in, ta)])
    return quads


def clip_rect(poly, x0, y0, x1, y1):
    """Clip a convex 2D polygon to an axis-aligned rectangle."""
    def clip(pts, inside, inter):
        out = []
        for i in range(len(pts)):
            a, b = pts[i - 1], pts[i]
            ia, ib = inside(a), inside(b)
            if ib:
                if not ia:
                    out.append(inter(a, b))
                out.append(b)
            elif ia:
                out.append(inter(a, b))
        return out

    def ix(xc):
        return lambda a, b: (xc, a[1] + (b[1] - a[1]) * (xc - a[0]) / (b[0] - a[0]))

    def iy(yc):
        return lambda a, b: (a[0] + (b[0] - a[0]) * (yc - a[1]) / (b[1] - a[1]), yc)
    pts = list(poly)
    for inside, inter in ((lambda p: p[0] >= x0, ix(x0)), (lambda p: p[0] <= x1, ix(x1)),
                          (lambda p: p[1] >= y0, iy(y0)), (lambda p: p[1] <= y1, iy(y1))):
        if not pts:
            break
        pts = clip(pts, inside, inter)
    return pts


def hazard_band(frame, w, h, stripe=0.07, depth=0.004, a="hazard_yellow", b="rubber",
                name="hazard", x_off=0.0):
    """Diagonal hazard stripes filling a w x h rectangle centred on the frame origin."""
    x0, x1, y0, y1 = -w / 2, w / 2, -h / 2, h / 2
    darks = []
    k = -int((w + h) / stripe) - 2
    while True:
        xs = x0 + x_off + k * stripe * 2
        if xs > x1 + h:
            break
        par = [(xs, y0), (xs + stripe, y0), (xs + stripe + h, y1), (xs + h, y1)]
        c = clip_rect(par, x0, y0, x1, y1)
        if len(c) >= 3:
            darks.append(c)
        k += 1
    return [prism([[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]], frame, depth, a, name=name + "_a"),
            prism(darks, frame, depth * 1.6, b, name=name + "_b")]


def planet_logo(frame, R, planet_mat, ring_mat, depth=0.004, tilt=-18.0, n=28,
                name="logo", ring_scale=1.0, gap_mat=None):
    """The port's ringed-planet logo as a flat decal in `frame` (centre at origin).

    Back half of the ring sits under the planet disc, the front half on top.
    gap_mat (usually the background colour) draws a thin outline around the
    front half of the ring so it reads as passing in front of the planet.
    """
    a_o, b_o = 1.85 * R * ring_scale, 0.62 * R * ring_scale
    a_i, b_i = 1.50 * R * ring_scale, 0.40 * R * ring_scale
    back = arc_quads(0, 0, a_o, b_o, a_i, b_i, 0, 180, n // 2, rot=tilt)
    front = arc_quads(0, 0, a_o, b_o, a_i, b_i, 180, 360, n // 2, rot=tilt)
    parts = [
        prism(back, frame, depth, ring_mat, name=name + "_ringb"),
        prism([circle2d(0, 0, R, n)], frame, depth * 2, planet_mat, name=name + "_planet"),
        prism(front, frame, depth * 3, ring_mat, name=name + "_ringf"),
    ]
    if gap_mat is not None:
        g = 0.12 * R
        gap = arc_quads(0, 0, a_o + g, b_o + g, a_i - g, max(b_i - g, 0.01 * R), 186, 354,
                        n // 2, rot=tilt)
        parts.append(prism(gap, frame, depth * 2.5, gap_mat, name=name + "_gap"))
    return parts


def text_mesh(body, size, frame, depth, mat, name="text", align="CENTER",
              bold_offset=0.0):
    """Flat text decal using Blender's built-in font, laid out in `frame`."""
    cu = bpy.data.curves.new(name, "FONT")
    cu.body = body
    cu.size = size
    cu.extrude = 0.0
    cu.offset = bold_offset
    cu.align_x = align
    cu.align_y = "CENTER"
    cu.resolution_u = 3
    tmp = bpy.data.objects.new(name + "_tmp", cu)
    export_col().objects.link(tmp)
    dg = bpy.context.evaluated_depsgraph_get()
    me = bpy.data.meshes.new_from_object(tmp.evaluated_get(dg), depsgraph=dg)
    bpy.data.objects.remove(tmp)
    bpy.data.curves.remove(cu)
    # Extrude the flat letter faces into the frame.
    o, u, v = frame
    nrm = u.cross(v).normalized()
    bm = bmesh.new()
    bm.from_mesh(me)
    bpy.data.meshes.remove(me)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
    res = bmesh.ops.extrude_face_region(bm, geom=bm.faces[:])
    top = [g for g in res["geom"] if isinstance(g, bmesh.types.BMVert)]
    for vv in top:
        vv.co.z += depth
    for vv in bm.verts:
        x, y, z = vv.co
        vv.co = o + u * x + v * y + nrm * z
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    ob = _obj_from_bm(bm, name, mat)
    return finish(ob, sharp_angle=30)


def join(objs, name):
    objs = [o for o in objs if o is not None]
    if os.environ.get("TP_DEBUG"):
        counts = sorted(((tri_count([o]), o.name) for o in objs), reverse=True)
        print("TOP PARTS", counts[:15])
    if len(objs) == 1:
        ob = objs[0]
        ob.name = name
        ob.data.name = name
        return ob
    with bpy.context.temp_override(active_object=objs[0], object=objs[0],
                                   selected_objects=objs, selected_editable_objects=objs):
        bpy.ops.object.join()
    ob = objs[0]
    ob.name = name
    ob.data.name = name
    # merge duplicate material slots
    return ob


def dedupe_material_slots(ob):
    """Merge material slots that point at the same material."""
    me = ob.data
    mats = [s.material for s in ob.material_slots]
    uniq = []
    remap = {}
    for i, m in enumerate(mats):
        if m not in uniq:
            uniq.append(m)
        remap[i] = uniq.index(m)
    if len(uniq) == len(mats):
        return ob
    idx = [0] * len(me.polygons)
    me.polygons.foreach_get("material_index", idx)
    idx = [remap[i] for i in idx]
    me.materials.clear()
    for m in uniq:
        me.materials.append(m)
    me.polygons.foreach_set("material_index", idx)
    me.update()
    return ob


def socket(name, loc, rot_z=0.0, size=0.3, face=None):
    """Socket empty in Export.

    Contract (CLAUDE.md): a socket's front is its own -Y axis, like a model's,
    and a character standing on it faces that front. So a socket.use in front
    of a cabinet has its -Y pointing at the cabinet (rot_z = 180 when the
    socket is on the -Y side).

    face=(dx, dy): world direction the socket's -Y should point; overrides
    rot_z (degrees about Z) when given.
    """
    if face is not None:
        rot_z = math.degrees(math.atan2(face[0], -face[1]))
    e = bpy.data.objects.new("socket." + name, None)
    e.empty_display_type = "ARROWS"
    e.empty_display_size = size
    e.location = loc
    e.rotation_euler = (0, 0, math.radians(rot_z))
    _link(e)
    return e


def clear_custom_normals(me):
    attr = me.attributes.get("custom_normal")
    if attr is not None:
        me.attributes.remove(attr)


def boolean_cut(ob, cutter, mat=None):
    """Exact boolean difference; faces created by the cutter get the cutter's material."""
    if mat is not None:
        cutter.data.materials.clear()
        cutter.data.materials.append(M(mat))
    mod = ob.modifiers.new("Cut", "BOOLEAN")
    mod.operation = "DIFFERENCE"
    mod.object = cutter
    mod.solver = "EXACT"
    mod.material_mode = "TRANSFER"
    apply_modifiers(ob)
    bpy.data.objects.remove(cutter)
    return ob


def shell(src, planes, offset, mat, name="shell", reject=None, sharp_angle=40.0):
    """A skin copied from `src`, clipped by planes and pushed out along normals.

    planes: list of (point, normal); the part on the normal's side is kept.
    reject(center, normal) -> True drops a face. Used for painted bands and
    patches on curved hulls (stripes, rust, replacement plates).
    """
    bm = bmesh.new()
    bm.from_mesh(src.data)
    for co, no in planes:
        geom = bm.verts[:] + bm.edges[:] + bm.faces[:]
        bmesh.ops.bisect_plane(bm, geom=geom, plane_co=Vector(co), plane_no=Vector(no),
                               clear_inner=True, dist=1e-5)
    if reject is not None:
        bm.normal_update()
        dead = [f for f in bm.faces if reject(f.calc_center_median(), f.normal)]
        bmesh.ops.delete(bm, geom=dead, context="FACES")
    loose = [v for v in bm.verts if not v.link_faces]
    bmesh.ops.delete(bm, geom=loose, context="VERTS")
    bm.normal_update()
    for v in bm.verts:
        v.co += v.normal * offset
    for f in bm.faces:
        f.material_index = 0
    me = bpy.data.meshes.new(name)
    bm.to_mesh(me)
    bm.free()
    # drop custom normals copied from the source; plain smooth + sharp edges instead
    clear_custom_normals(me)
    ob = bpy.data.objects.new(name, me)
    me.materials.clear()
    me.materials.append(M(mat))
    _link(ob)
    return finish(ob, sharp_angle=sharp_angle)


def paint_faces(ob, mat, pred):
    """Assign `mat` to faces whose centre/normal satisfy pred(center, normal).

    Used for colour-blocked wear (rust patches, stripes) on curved surfaces.
    """
    me = ob.data
    m = M(mat) if isinstance(mat, str) else mat
    if m.name not in [s.name for s in me.materials if s]:
        me.materials.append(m)
    idx = [s.name if s else None for s in me.materials].index(m.name)
    n = 0
    for p in me.polygons:
        if pred(p.center.copy(), p.normal.copy()):
            p.material_index = idx
            n += 1
    me.update()
    return n


def deform(ob, fn):
    """Apply fn(Vector) -> Vector to every vertex (for dents, bends)."""
    me = ob.data
    for v in me.vertices:
        v.co = fn(v.co.copy())
    me.update()
    return ob


# --------------------------------------------------------------------------
# Preview
# --------------------------------------------------------------------------

def _bounds(objs):
    lo = Vector((1e9, 1e9, 1e9))
    hi = Vector((-1e9, -1e9, -1e9))
    for ob in objs:
        if ob.type != "MESH":
            continue
        for c in ob.bound_box:
            w = ob.matrix_world @ Vector(c)
            lo = Vector(map(min, lo, w))
            hi = Vector(map(max, hi, w))
    return lo, hi


def scale_figure(loc):
    """A 1.75 m grey stand-in person for judging scale (Preview only)."""
    pc = preview_col()
    M("fig", "#8E9AAF", 0.7, 0.0)
    parts = [
        cyl(0.17, 0.95, (loc[0], loc[1], 0.475 + 0.02), "fig", verts=12, bevel=0.06, col=pc, name="fig_body"),
        cyl(0.2, 0.55, (loc[0], loc[1], 1.25), "fig", verts=12, bevel=0.08, col=pc, name="fig_torso"),
        sphere(0.14, (loc[0], loc[1], 1.64), "fig", col=pc, name="fig_head"),
    ]
    M("fig", "#8E9AAF", 0.7, 0.0)
    return parts


def setup_preview(objs=None, az=35.0, el=38.0, lens=50.0, res=(768, 768),
                  ground="#C4865A", figure=None, margin=1.08, target=None,
                  ground_size=80.0, sun_rot=(48.0, 0.0, -38.0), sun_strength=3.0,
                  world_strength=0.8):
    """Ground plane, sun, sky and a three-quarter camera in `Preview`."""
    sc = bpy.context.scene
    pc = preview_col()
    if objs is None:
        objs = [o for o in export_col().all_objects]
    if figure is not None:
        scale_figure(figure)
    lo, hi = _bounds(objs)
    centre = (lo + hi) / 2 if target is None else Vector(target)

    # ground
    gm = M("preview_ground", ground, 0.95, 0.0)
    bm = bmesh.new()
    bmesh.ops.create_grid(bm, x_segments=1, y_segments=1, size=ground_size / 2)
    for v in bm.verts:
        v.co.z = -0.002
    _obj_from_bm(bm, "preview_ground", gm, pc)

    # sun
    ld = bpy.data.lights.new("preview_sun", "SUN")
    ld.energy = sun_strength
    ld.angle = math.radians(4.0)
    ld.color = (1.0, 0.95, 0.86)
    sun = bpy.data.objects.new("preview_sun", ld)
    sr = list(sun_rot)
    if az < 0:
        sr[2] = -sr[2]  # keep the light over the camera's shoulder so shadows show
    sun.rotation_euler = [math.radians(a) for a in sr]
    pc.objects.link(sun)

    # sky
    world = bpy.data.worlds.new("preview_world")
    sc.world = world
    bg = world.node_tree.nodes.get("Background")
    bg.inputs["Color"].default_value = hexcol("#B9D3EA")
    bg.inputs["Strength"].default_value = world_strength

    # camera
    cd = bpy.data.cameras.new("preview_cam")
    cd.lens = lens
    cam = bpy.data.objects.new("preview_cam", cd)
    pc.objects.link(cam)
    sc.camera = cam
    a, e = math.radians(az), math.radians(el)
    d = Vector((math.sin(a) * math.cos(e), -math.cos(a) * math.cos(e), math.sin(e)))
    corners = [Vector((x, y, z)) for x in (lo.x, hi.x) for y in (lo.y, hi.y) for z in (lo.z, hi.z)]
    rad = max((c - centre).length for c in corners)
    fov = 2 * math.atan(18.0 / lens)
    dist = rad / math.sin(fov / 2) * 0.8
    sc.render.resolution_x, sc.render.resolution_y = res
    from bpy_extras.object_utils import world_to_camera_view
    for _ in range(6):
        cam.location = centre + d * dist
        cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
        bpy.context.view_layer.update()
        pts = [world_to_camera_view(sc, cam, c) for c in corners]
        ext = max(max(abs(p.x - 0.5), abs(p.y - 0.5)) for p in pts) * 2
        dist *= (ext * margin) ** 0.9 if ext > 0 else 1.0
        # recentre on projected bounds
        mx = (max(p.x for p in pts) + min(p.x for p in pts)) / 2 - 0.5
        my = (max(p.y for p in pts) + min(p.y for p in pts)) / 2 - 0.5
        mw = cam.matrix_world.to_3x3()
        span = 2 * dist * math.tan(fov / 2)
        centre = centre + mw @ Vector((mx * span, my * span, 0))

    # render settings
    sc.render.engine = "BLENDER_EEVEE"
    sc.eevee.taa_render_samples = 48
    sc.render.film_transparent = False
    sc.view_settings.view_transform = "Standard"
    sc.view_settings.exposure = -0.35
    sc.render.image_settings.file_format = "PNG"
    return cam


def preview_copies(ob, offsets, rot_z=None):
    """Linked duplicates of `ob` in Preview, e.g. to show a tile repeating.

    Remove them with remove_preview_copies() after rendering so the saved file
    stays clean.
    """
    out = []
    for i, off in enumerate(offsets):
        c = bpy.data.objects.new(ob.name + "_pv%d" % i, ob.data)
        c.location = off
        if rot_z is not None:
            c.rotation_euler = (0, 0, math.radians(rot_z[i]))
        preview_col().objects.link(c)
        out.append(c)
    return out


def remove_preview_copies():
    for ob in list(preview_col().objects):
        if "_pv" in ob.name:
            bpy.data.objects.remove(ob)


def render_preview(asset_id):
    sc = bpy.context.scene
    os.makedirs(PREVIEW_DIR, exist_ok=True)
    sc.render.filepath = os.path.join(PREVIEW_DIR, asset_id + ".png")
    bpy.ops.render.render(write_still=True)
    return sc.render.filepath


def render_extra(path, az, el, objs=None, margin=1.08):
    """Re-aim the preview camera and render to an arbitrary path (scratch views)."""
    sc = bpy.context.scene
    cam = sc.camera
    if objs is None:
        objs = [o for o in export_col().all_objects]
    lo, hi = _bounds(objs)
    centre = (lo + hi) / 2
    a, e = math.radians(az), math.radians(el)
    d = Vector((math.sin(a) * math.cos(e), -math.cos(a) * math.cos(e), math.sin(e)))
    corners = [Vector((x, y, z)) for x in (lo.x, hi.x) for y in (lo.y, hi.y) for z in (lo.z, hi.z)]
    rad = max((c - centre).length for c in corners)
    fov = 2 * math.atan(18.0 / cam.data.lens)
    dist = rad / math.sin(fov / 2) * 0.8
    from bpy_extras.object_utils import world_to_camera_view
    for _ in range(6):
        cam.location = centre + d * dist
        cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
        bpy.context.view_layer.update()
        pts = [world_to_camera_view(sc, cam, c) for c in corners]
        ext = max(max(abs(p.x - 0.5), abs(p.y - 0.5)) for p in pts) * 2
        dist *= (ext * margin) ** 0.9
        mx = (max(p.x for p in pts) + min(p.x for p in pts)) / 2 - 0.5
        my = (max(p.y for p in pts) + min(p.y for p in pts)) / 2 - 0.5
        mw = cam.matrix_world.to_3x3()
        span = 2 * dist * math.tan(fov / 2)
        centre = centre + mw @ Vector((mx * span, my * span, 0))
    sc.render.filepath = path
    bpy.ops.render.render(write_still=True)


# --------------------------------------------------------------------------
# Save
# --------------------------------------------------------------------------

def tri_count(objs=None):
    if objs is None:
        objs = export_col().all_objects
    n = 0
    for ob in objs:
        if ob.type == "MESH":
            ob.data.calc_loop_triangles()
            n += len(ob.data.loop_triangles)
    return n


def save(category, asset_id):
    for ob in export_col().all_objects:
        if ob.type == "MESH":
            dedupe_material_slots(ob)
    # Make sure nothing outside Export/Preview remains (e.g. stray temp objects).
    for ob in list(bpy.context.scene.collection.objects):
        bpy.data.objects.remove(ob)
    for im in list(bpy.data.images):
        if im.type == "RENDER_RESULT":
            bpy.data.images.remove(im)
    bpy.data.orphans_purge(do_local_ids=True, do_linked_ids=True, do_recursive=True)
    bpy.context.scene.render.filepath = "//../_previews/" + asset_id + ".png"
    path = os.path.join(BLEND_ROOT, category, asset_id + ".blend")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    bpy.context.preferences.filepaths.save_version = 0   # no .blend1 backups
    bpy.ops.wm.save_as_mainfile(filepath=path, relative_remap=True, compress=True)
    print("SAVED", path, "tris", tri_count())
    return path
