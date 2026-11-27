# Shared helpers for the character bootstrap generators (characters_*.py).
#
# These generators are ONE-TIME bootstrap scripts kept for reference. The .blend
# files in assets/blend/characters/ are the source of truth. Re-running a
# generator OVERWRITES its .blend and destroys any manual edits made in Blender.
#
# Conventions: 1 unit = 1 m, Z up, character faces -Y, origin on the floor
# between the feet. Character's left (.L) is +X.
#
# Rotation helpers take angles in degrees about WORLD axes at rest:
#   +X = pitch forward (top of the bone tips toward -Y, a hanging limb swings back)
#   +Y = roll toward the character's left (+X)
#   +Z = yaw toward the character's left
# and convert them to each bone's local Euler channels.

import math
import os
import re

import bpy
from mathutils import Euler, Matrix, Quaternion, Vector

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
CHAR_DIR = os.path.join(REPO, "assets", "blend", "characters")
PREVIEW_DIR = os.path.join(REPO, "assets", "blend", "_previews")

FPS = 24

# Shared clothing / gear palette (props artist uses the same one).
PALETTE = {
    "sand": "#D8C39A",
    "cream": "#EFE3C2",
    "rust": "#C8552B",
    "teal": "#2FA39A",
    "neon_red": "#FF4B3E",
    "metal": "#4A4E57",
    "hazard": "#E8B22A",
    "glass": "#9AD4E8",
}


# --------------------------------------------------------------------------
# colour / materials
# --------------------------------------------------------------------------

def _s2l(c):
    return c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4


def hex_linear(h):
    h = h.lstrip("#")
    r, g, b = (int(h[i:i + 2], 16) / 255.0 for i in (0, 2, 4))
    return (_s2l(r), _s2l(g), _s2l(b), 1.0)


def make_material(name, hexcol, rough=0.6, metal=0.0, emission=None, emission_strength=2.0, alpha=None):
    m = bpy.data.materials.new(name)
    try:
        m.use_nodes = True
    except Exception:
        pass
    nt = m.node_tree
    bsdf = None
    for n in nt.nodes:
        if n.type == "BSDF_PRINCIPLED":
            bsdf = n
    if bsdf is None:
        for n in list(nt.nodes):
            nt.nodes.remove(n)
        out = nt.nodes.new("ShaderNodeOutputMaterial")
        bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
        nt.links.new(bsdf.outputs[0], out.inputs[0])
    col = hex_linear(hexcol)
    bsdf.inputs["Base Color"].default_value = col
    bsdf.inputs["Roughness"].default_value = rough
    bsdf.inputs["Metallic"].default_value = metal
    if emission:
        bsdf.inputs["Emission Color"].default_value = hex_linear(emission)
        bsdf.inputs["Emission Strength"].default_value = emission_strength
    if alpha is not None:
        bsdf.inputs["Alpha"].default_value = alpha
        try:
            m.surface_render_method = "BLENDED"
        except Exception:
            pass
        try:
            m.blend_method = "BLEND"
        except Exception:
            pass
        m.use_backface_culling = False
    else:
        # every part is a closed, outward-facing shell, so opaque materials can be
        # single-sided (exported to glTF as doubleSided: false)
        m.use_backface_culling = True
    m.diffuse_color = col
    m.roughness = rough
    return m


# --------------------------------------------------------------------------
# geometry
# --------------------------------------------------------------------------

def sgnpow(c, e):
    return math.copysign(abs(c) ** e, c)


def to_mat3(rot):
    if rot is None:
        return Matrix.Identity(3)
    if isinstance(rot, Matrix):
        return rot.to_3x3()
    if isinstance(rot, Quaternion):
        return rot.to_matrix()
    return Euler([math.radians(a) for a in rot], "XYZ").to_matrix()


def aim(direction, base=(0, 0, 1)):
    """Rotation matrix taking `base` (default +Z) onto `direction`."""
    return Vector(base).rotation_difference(Vector(direction).normalized()).to_matrix()


class Geom:
    """A closed shell: vertex list, face list, and a per-vertex parameter t
    (0..1 along a tube or from bottom to top of an ellipsoid)."""

    def __init__(self, verts, faces, t=None):
        self.v = [Vector(v) for v in verts]
        self.f = [tuple(f) for f in faces]
        self.t = list(t) if t is not None else [0.0] * len(self.v)

    def copy(self):
        return Geom([v.copy() for v in self.v], list(self.f), list(self.t))

    def deform(self, fn):
        self.v = [Vector(fn(v.copy())) for v in self.v]
        return self

    def xform(self, loc=(0, 0, 0), rot=None, scale=None):
        m = to_mat3(rot)
        out = []
        for v in self.v:
            if scale is not None:
                s = scale if isinstance(scale, (tuple, list, Vector)) else (scale, scale, scale)
                v = Vector((v.x * s[0], v.y * s[1], v.z * s[2]))
            out.append(m @ v + Vector(loc))
        self.v = out
        return self

    def mirrored(self):
        g = Geom([Vector((-v.x, v.y, v.z)) for v in self.v], [tuple(reversed(f)) for f in self.f], self.t)
        return g

    def signed_volume(self):
        vol = 0.0
        for f in self.f:
            a = self.v[f[0]]
            for i in range(1, len(f) - 1):
                vol += a.dot(self.v[f[i]].cross(self.v[f[i + 1]]))
        return vol / 6.0

    def fix_orientation(self):
        if self.signed_volume() < 0:
            self.f = [tuple(reversed(f)) for f in self.f]
        return self

    def tris(self):
        return sum(len(f) - 2 for f in self.f)


def _grid_faces(start, nrings, nu, closed_u=True):
    faces = []
    for i in range(nrings - 1):
        for j in range(nu):
            j2 = (j + 1) % nu
            a = start + i * nu + j
            b = start + i * nu + j2
            c = b + nu
            d = a + nu
            faces.append((a, b, c, d))
    return faces


def ellipsoid(center=(0, 0, 0), radii=(1, 1, 1), seg=(16, 10), e=(1.0, 1.0), rot=None, deform=None):
    """Superellipsoid. e=(1,1) is an ellipsoid; smaller e is boxier.
    `deform` receives local metric coordinates (after radii) before rotation."""
    nu, nv = seg
    e1, e2 = e
    verts = [Vector((0, 0, -1))]
    for i in range(1, nv):
        phi = -math.pi / 2 + math.pi * i / nv
        cp, sp = math.cos(phi), math.sin(phi)
        for j in range(nu):
            th = 2 * math.pi * j / nu
            verts.append(Vector((sgnpow(cp, e1) * sgnpow(math.cos(th), e2),
                                 sgnpow(cp, e1) * sgnpow(math.sin(th), e2),
                                 sgnpow(sp, e1))))
    verts.append(Vector((0, 0, 1)))
    top = len(verts) - 1
    faces = [(0, 1 + (j + 1) % nu, 1 + j) for j in range(nu)]
    faces += _grid_faces(1, nv - 1, nu)
    base = 1 + (nv - 2) * nu
    faces += [(base + j, base + (j + 1) % nu, top) for j in range(nu)]
    t = [(v.z + 1) / 2 for v in verts]
    r = radii
    verts = [Vector((v.x * r[0], v.y * r[1], v.z * r[2])) for v in verts]
    g = Geom(verts, faces, t)
    if deform:
        g.deform(deform)
    g.xform(center, rot)
    return g


def catmull(points, samples_per_seg=4):
    """Catmull-Rom spline through points (returns a denser polyline)."""
    P = [Vector(p) for p in points]
    if len(P) < 3:
        return P
    out = []
    ext = [P[0] + (P[0] - P[1])] + P + [P[-1] + (P[-1] - P[-2])]
    for i in range(1, len(ext) - 2):
        p0, p1, p2, p3 = ext[i - 1], ext[i], ext[i + 1], ext[i + 2]
        for s in range(samples_per_seg):
            u = s / samples_per_seg
            u2, u3 = u * u, u * u * u
            out.append(0.5 * ((2 * p1) + (-p0 + p2) * u + (2 * p0 - 5 * p1 + 4 * p2 - p3) * u2
                              + (-p0 + 3 * p1 - 3 * p2 + p3) * u3))
    out.append(P[-1])
    return out


def tube(points, radii, seg=10, caps=("round", "round"), up=(0, 0, 1), cap_rings=2, smooth=0):
    """Loft a (possibly elliptical) cross-section along a polyline.
    radii: one value per point, or two values (start, end) interpolated by length.
    A radius may be a float or (r_normal, r_binormal); the normal follows `up`."""
    P = [Vector(p) for p in points]
    if smooth:
        P = catmull(P, smooth)
    n = len(P)
    L = [0.0]
    for i in range(1, n):
        L.append(L[-1] + (P[i] - P[i - 1]).length)
    tot = L[-1] or 1.0
    tt = [l / tot for l in L]

    def norm_r(r):
        return (r, r) if isinstance(r, (int, float)) else (r[0], r[1])

    if len(radii) == n:
        R = [norm_r(r) for r in radii]
    else:
        # interpolate piecewise-linearly over evenly spaced control radii
        ctrl = [norm_r(r) for r in radii]
        R = []
        for t in tt:
            x = t * (len(ctrl) - 1)
            i = min(int(x), len(ctrl) - 2)
            f = x - i
            R.append((ctrl[i][0] * (1 - f) + ctrl[i + 1][0] * f, ctrl[i][1] * (1 - f) + ctrl[i + 1][1] * f))
    T = []
    for i in range(n):
        a = P[max(i - 1, 0)]
        b = P[min(i + 1, n - 1)]
        T.append((b - a).normalized())
    upv = Vector(up)
    N = upv - upv.dot(T[0]) * T[0]
    if N.length < 1e-6:
        N = Vector((1, 0, 0)) - Vector((1, 0, 0)).dot(T[0]) * T[0]
    N.normalize()
    frames = []
    for i in range(n):
        N = N - N.dot(T[i]) * T[i]
        N.normalize()
        B = T[i].cross(N)
        frames.append((N.copy(), B))
    verts, tv = [], []
    rings = []  # list of (center, N, B, rx, ry, t)
    for i in range(n):
        rings.append((P[i], frames[i][0], frames[i][1], R[i][0], R[i][1], tt[i]))

    def cap_rings_for(idx, sign):
        c, Nn, Bb, rx, ry, t = rings[idx]
        Tt = T[idx] * sign
        rm = (rx + ry) / 2
        out = []
        for k in range(cap_rings, 0, -1):
            a = (math.pi / 2) * k / (cap_rings + 1)
            out.append((c + Tt * rm * math.sin(a), Nn, Bb, rx * math.cos(a), ry * math.cos(a), t))
        return out, c + Tt * rm

    all_rings = []
    start_pole = P[0]
    end_pole = P[-1]
    if caps[0] == "round":
        cr, start_pole = cap_rings_for(0, -1)
        all_rings += cr
    all_rings += rings
    if caps[1] == "round":
        cr, end_pole = cap_rings_for(n - 1, 1)
        all_rings += list(reversed(cr))
    verts.append(start_pole)
    tv.append(0.0)
    for (c, Nn, Bb, rx, ry, t) in all_rings:
        for j in range(seg):
            th = 2 * math.pi * j / seg
            verts.append(c + Nn * (rx * math.cos(th)) + Bb * (ry * math.sin(th)))
            tv.append(t)
    verts.append(end_pole)
    tv.append(1.0)
    nr = len(all_rings)
    faces = [(0, 1 + (j + 1) % seg, 1 + j) for j in range(seg)]
    faces += _grid_faces(1, nr, seg)
    base = 1 + (nr - 1) * seg
    top = len(verts) - 1
    faces += [(base + j, base + (j + 1) % seg, top) for j in range(seg)]
    return Geom(verts, faces, tv)


def torus(center=(0, 0, 0), R=1.0, r=0.1, seg=(24, 8), e=1.0, scale=(1, 1, 1), rot=None, rz=None):
    """Ring around local Z. `e` < 1 gives a squarer cross-section; `rz` sets the
    cross-section half-height (defaults to r)."""
    nu, nv = seg
    rz = r if rz is None else rz
    verts = []
    for i in range(nu):
        u = 2 * math.pi * i / nu
        for j in range(nv):
            v = 2 * math.pi * j / nv
            rad = R + r * sgnpow(math.cos(v), e)
            verts.append(Vector((rad * math.cos(u) * scale[0], rad * math.sin(u) * scale[1],
                                 rz * sgnpow(math.sin(v), e) * scale[2])))
    faces = []
    for i in range(nu):
        i2 = (i + 1) % nu
        for j in range(nv):
            j2 = (j + 1) % nv
            faces.append((i * nv + j, i2 * nv + j, i2 * nv + j2, i * nv + j2))
    g = Geom(verts, faces, [i / nu for i in range(nu) for _ in range(nv)])
    g.xform(center, rot)
    return g


def cut_faces(g, pred):
    """Remove faces whose centroid satisfies pred(centroid) (makes an open shell)."""
    keep = []
    for f in g.f:
        cen = sum((g.v[i] for i in f), Vector()) / len(f)
        if not pred(cen):
            keep.append(f)
    g.f = keep
    return g


def ellipsoid_patch(radii, phi0, phi1, theta_span, nu=24, nv=8, deform=None, scale=1.0):
    """Open patch of an ellipsoid surface. phi is latitude (-pi/2..pi/2); theta is
    measured around Z from the FRONT (-Y) through +X. theta_span(phi) -> (t0, t1)
    with t0 < t1 (may exceed 2*pi to wrap through the back). Faces point outward."""
    rx, ry, rz = (r * scale for r in radii)
    verts, t = [], []
    for i in range(nv + 1):
        phi = phi0 + (phi1 - phi0) * i / nv
        t0, t1 = theta_span(phi)
        for j in range(nu + 1):
            th = t0 + (t1 - t0) * j / nu
            v = Vector((rx * math.cos(phi) * math.sin(th), -ry * math.cos(phi) * math.cos(th), rz * math.sin(phi)))
            if deform:
                v = Vector(deform(v))
            verts.append(v)
            t.append(i / nv)
    faces = []
    w = nu + 1
    for i in range(nv):
        for j in range(nu):
            a = i * w + j
            faces.append((a, a + w, a + w + 1, a + 1))
    g = Geom(verts, faces, t)
    # make faces point away from the origin
    out = 0.0
    for f in g.f:
        a, b, c = g.v[f[0]], g.v[f[1]], g.v[f[2]]
        out += (b - a).cross(c - a).dot(a)
    if out < 0:
        g.f = [tuple(reversed(f)) for f in g.f]
    return g


def solidify(g, thickness):
    """Give an open shell (outward faces) thickness inward, closing its boundary."""
    nv = len(g.v)
    normals = [Vector() for _ in range(nv)]
    for f in g.f:
        a, b, c = g.v[f[0]], g.v[f[1]], g.v[f[2]]
        n = (b - a).cross(c - a)
        for i in f:
            normals[i] += n
    inner = [g.v[i] - normals[i].normalized() * thickness if normals[i].length > 0 else g.v[i].copy()
             for i in range(nv)]
    faces = list(g.f) + [tuple(reversed([i + nv for i in f])) for f in g.f]
    edges = {}
    for f in g.f:
        for k in range(len(f)):
            e = (f[k], f[(k + 1) % len(f)])
            edges[e] = edges.get(e, 0) + 1
    for (a, b) in list(edges):
        if (b, a) not in edges:
            faces.append((b, a, a + nv, b + nv))
    return Geom(g.v + inner, faces, g.t + g.t)


def _ray_ellipsoid(c, r, p0, d):
    """Furthest intersection of the line p0 + s*d with an axis-aligned ellipsoid."""
    A = sum((d[i] / r[i]) ** 2 for i in range(3))
    Bq = 2 * sum((p0[i] - c[i]) * d[i] / r[i] ** 2 for i in range(3))
    C = sum(((p0[i] - c[i]) / r[i]) ** 2 for i in range(3)) - 1
    disc = Bq * Bq - 4 * A * C
    s = (-Bq + math.sqrt(max(disc, 0.0))) / (2 * A)
    return p0 + d * s


def ellipsoid_normal(c, r, q):
    return Vector(((q[i] - c[i]) / r[i] ** 2 for i in range(3))).normalized()


def surface_point(c, r, direction):
    """Point on an axis-aligned ellipsoid (centre c, radii r) in a direction from c."""
    c = Vector(c)
    return _ray_ellipsoid(c, r, c, Vector(direction).normalized())


def decal(c, r, outline, view=(0, -1, 0), up=(0, 0, 1), centre2d=None, rings=3, out=0.003,
          depth=0.02, max_edge=None):
    """A thin shell lying on an axis-aligned ellipsoid (centre c, radii r).
    `outline` is a closed 2D polygon (star-shaped about centre2d) in a plane
    facing `view`; 2D x runs along up x view (world +X for a front decal), 2D y
    along `up`. Points are projected along `view` onto the surface, then pushed
    `out` along the normal (outer skin) and `depth` inward (inner skin)."""
    c = Vector(c)
    d = Vector(view).normalized()
    upv = Vector(up)
    upv = (upv - upv.dot(d) * d).normalized()
    side = upv.cross(d).normalized()
    pts = [Vector(p) for p in outline]
    if max_edge:
        dense = []
        for i, a in enumerate(pts):
            b = pts[(i + 1) % len(pts)]
            k = max(1, int(math.ceil((b - a).length / max_edge)))
            dense += [a.lerp(b, s / k) for s in range(k)]
        pts = dense
    if centre2d is None:
        centre2d = sum(pts, Vector((0, 0))) / len(pts)
    ctr = Vector(centre2d)
    n = len(pts)

    def proj(p2, off):
        p0 = c + side * p2[0] + upv * p2[1]
        q = _ray_ellipsoid(c, r, p0, d)
        return q + ellipsoid_normal(c, r, q) * off

    verts = []
    # outer skin: centre + rings
    for off in (out, -depth):
        verts.append(proj(ctr, off))
        for k in range(1, rings + 1):
            f = k / rings
            for p in pts:
                verts.append(proj(ctr + (p - ctr) * f, off))
    per = 1 + rings * n
    faces = []
    for layer in (0, 1):
        o = layer * per
        fl = [(o, o + 1 + (j + 1) % n, o + 1 + j) for j in range(n)]
        fl += _grid_faces(o + 1, rings, n)
        if layer == 1:
            fl = [tuple(reversed(f)) for f in fl]
        faces += fl
    # side wall between the outermost rings
    oa = 1 + (rings - 1) * n
    ob = per + 1 + (rings - 1) * n
    for j in range(n):
        j2 = (j + 1) % n
        faces.append((oa + j, oa + j2, ob + j2, ob + j))
    return Geom(verts, faces)


def band_decal(c, r, pts2d, half_thick, view=(0, -1, 0), up=(0, 0, 1), out=0.003, depth=0.02,
               taper=0.5, max_edge=None):
    """A strip of constant-ish width along a 2D polyline, lying on an ellipsoid
    (mouth lines, stripes, straps). Ends taper to `taper` of full width."""
    c = Vector(c)
    d = Vector(view).normalized()
    upv = Vector(up)
    upv = (upv - upv.dot(d) * d).normalized()
    side = upv.cross(d).normalized()
    P = [Vector(p) for p in pts2d]
    if max_edge:
        dense = []
        for i in range(len(P) - 1):
            k = max(1, int(math.ceil((P[i + 1] - P[i]).length / max_edge)))
            dense += [P[i].lerp(P[i + 1], s / k) for s in range(k)]
        P = dense + [P[-1]]
    n = len(P)

    def proj(p2, off):
        p0 = c + side * p2[0] + upv * p2[1]
        q = _ray_ellipsoid(c, r, p0, d)
        return q + ellipsoid_normal(c, r, q) * off

    edges = []
    for i in range(n):
        a = P[max(i - 1, 0)]
        b = P[min(i + 1, n - 1)]
        tng = (b - a).normalized()
        nrm = Vector((-tng.y, tng.x))
        u = i / (n - 1)
        w = half_thick * (taper + (1 - taper) * math.sin(math.pi * u) ** 0.5)
        edges.append((P[i] - nrm * w, P[i] + nrm * w))
    verts = []
    for off in (out, -depth):
        for lo, hi in edges:
            verts.append(proj(lo, off))
            verts.append(proj(hi, off))
    faces = []
    per = 2 * n
    for layer in (0, 1):
        o = layer * per
        for i in range(n - 1):
            f = (o + 2 * i, o + 2 * i + 2, o + 2 * i + 3, o + 2 * i + 1)
            faces.append(f if layer == 0 else tuple(reversed(f)))
    # walls
    for i in range(n - 1):
        faces.append((2 * i, per + 2 * i, per + 2 * i + 2, 2 * i + 2))
        faces.append((2 * i + 1, 2 * i + 3, per + 2 * i + 3, per + 2 * i + 1))
    faces.append((0, 1, per + 1, per))
    last = 2 * (n - 1)
    faces.append((last, per + last, per + last + 1, last + 1))
    return Geom(verts, faces)


def ellipse2d(cx, cy, rx, ry, n=16, rot=0.0):
    a0 = math.radians(rot)
    out = []
    for i in range(n):
        a = 2 * math.pi * i / n
        x, y = rx * math.cos(a), ry * math.sin(a)
        out.append((cx + x * math.cos(a0) - y * math.sin(a0), cy + x * math.sin(a0) + y * math.cos(a0)))
    return out


def grin2d(cx, cy, half_w, drop, corner_lift=0.0, n=14, top_sag=0.0):
    """D-shaped open grin: near-flat top edge (corners lifted), round bottom."""
    pts = []
    for i in range(n + 1):  # bottom edge left -> right
        u = -1 + 2 * i / n
        pts.append((cx + u * half_w, cy + corner_lift * u * u - drop * (1 - u * u) ** 0.65))
    for i in range(n - 1, 0, -1):  # top edge right -> left
        u = -1 + 2 * i / n
        pts.append((cx + u * half_w, cy + corner_lift * u * u - top_sag * (1 - u * u)))
    return pts


def band2d(cx, cy, half_w, thick, curve, n=12):
    """A curved band (closed-mouth line); curve > 0 smiles."""
    top, bot = [], []
    for i in range(n + 1):
        u = -1 + 2 * i / n
        y = cy + curve * u * u
        taper = 0.55 + 0.45 * (1 - u * u)
        top.append((cx + u * half_w, y + thick * taper / 2))
        bot.append((cx + u * half_w, y - thick * taper / 2))
    return bot + list(reversed(top))


# --------------------------------------------------------------------------
# mesh builder with rigid / explicit weights
# --------------------------------------------------------------------------

_LR = re.compile(r"\.([LR])(?=$|\.)")


def mirror_name(name):
    return _LR.sub(lambda m: ".R" if m.group(1) == "L" else ".L", name)


class Builder:
    def __init__(self):
        self.V, self.F, self.FM, self.W = [], [], [], []
        self.mat_names = []
        self.parts = []

    def _mi(self, mat):
        if mat not in self.mat_names:
            self.mat_names.append(mat)
        return self.mat_names.index(mat)

    def add(self, g, mat, bone=None, wfn=None, label=None):
        """Add a closed shell. Either `bone` (rigid weight 1.0) or `wfn(t, v)` -> {bone: w}."""
        g = g.copy().fix_orientation()
        off = len(self.V)
        mi = self._mi(mat)
        self.V += g.v
        self.F += [tuple(i + off for i in f) for f in g.f]
        self.FM += [mi] * len(g.f)
        for t, v in zip(g.t, g.v):
            self.W.append(dict(wfn(t, v)) if wfn else {bone: 1.0})
        self.parts.append((label or mat, g.tris()))
        return g

    def add_sym(self, g, mat, bone=None, wfn=None, label=None):
        """Add a left-side (+X) shell and its mirror on the right."""
        self.add(g, mat, bone, wfn, label)
        gm = g.mirrored()
        if wfn:
            mw = lambda t, v, _f=wfn: {mirror_name(k): w for k, w in _f(t, Vector((-v.x, v.y, v.z))).items()}
            self.add(gm, mat, None, mw, label)
        else:
            self.add(gm, mat, mirror_name(bone), None, label)

    def tri_count(self):
        return sum(len(f) - 2 for f in self.F)

    def build(self, name, materials, coll):
        me = bpy.data.meshes.new(name)
        me.from_pydata([tuple(v) for v in self.V], [], self.F)
        me.update()
        for mn in self.mat_names:
            me.materials.append(materials[mn])
        me.polygons.foreach_set("material_index", self.FM)
        me.shade_smooth()
        me.update()
        ob = bpy.data.objects.new(name, me)
        coll.objects.link(ob)
        groups = {}
        for vi, wd in enumerate(self.W):
            for b, w in wd.items():
                if w <= 0:
                    continue
                groups.setdefault(b, {}).setdefault(round(w, 4), []).append(vi)
        for b in sorted(groups):
            vg = ob.vertex_groups.new(name=b)
            for w, idx in groups[b].items():
                vg.add(idx, w, "REPLACE")
        return ob


def blend2(b0, b1, t0, t1):
    """Weight function blending bone b0 -> b1 as t goes t0 -> t1 (smoothstep)."""
    def f(t, v):
        if t <= t0:
            return {b0: 1.0}
        if t >= t1:
            return {b1: 1.0}
        x = (t - t0) / (t1 - t0)
        x = x * x * (3 - 2 * x)
        return {b0: 1 - x, b1: x}
    return f


def chain_weights(bones, overlap=0.12):
    """Weight function along t for a chain of bones (equal segments, soft joints)."""
    n = len(bones)

    def f(t, v):
        x = t * n
        i = min(int(x), n - 1)
        local = x - i
        h = overlap * n
        if i > 0 and local < h / 2:
            s = 0.5 + local / h
            return {bones[i]: s, bones[i - 1]: 1 - s}
        if i < n - 1 and local > 1 - h / 2:
            s = 0.5 + (1 - local) / h
            return {bones[i]: s, bones[i + 1]: 1 - s}
        return {bones[i]: 1.0}
    return f


def eye(B, center, r, direction, bone, white="eye_white", pupil_mat="pupil", hl="highlight",
        pupil=0.62, flat=0.45, pupil_shape=(1.0, 1.0), seg=(12, 8), hl_size=0.2, hl_side=1.0,
        iris=None, iris_size=1.45):
    """White eyeball + pupil + highlight, all geometry. Returns the pupil centre."""
    c = Vector(center)
    d = Vector(direction).normalized()
    B.add(ellipsoid(c, (r, r, r), seg), white, bone, label="eye")
    # pupil frame: z along d, x horizontal
    side = Vector((0, 0, 1)).cross(d)
    if side.length < 1e-4:
        side = Vector((1, 0, 0))
    side.normalize()
    upv = d.cross(side).normalized()
    m = Matrix((side, upv, d)).transposed()
    pc = c + d * (r * 0.78)
    pr = r * pupil
    if iris:
        # iris cap protrudes ~0.06r past the white, pupil ~0.05r past the iris
        ir = pr * iris_size
        B.add(ellipsoid((0, 0, 0), (ir, ir, r * 0.26), (seg[0], 6)).xform(c + d * (r * 0.8), m),
              iris, bone, label="iris")
        pc = c + d * (r * 0.86)
        flat = min(flat, 0.25 * r / pr) if pr > 0 else flat
    B.add(ellipsoid((0, 0, 0), (pr * pupil_shape[0], pr * pupil_shape[1], pr * flat), (seg[0], 6)).xform(pc, m),
          pupil_mat, bone, label="pupil")
    hc = pc + d * (pr * flat * 0.95) + upv * (pr * 0.42) - side * (pr * 0.38 * hl_side)
    B.add(ellipsoid(hc, (r * hl_size,) * 3, (6, 4)), hl, bone, label="highlight")
    return pc


# --------------------------------------------------------------------------
# scene, armature, animation
# --------------------------------------------------------------------------

def reset_scene():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    sc = bpy.context.scene
    sc.render.fps = FPS
    sc.unit_settings.system = "METRIC"
    sc.unit_settings.scale_length = 1.0
    exp = bpy.data.collections.new("Export")
    prev = bpy.data.collections.new("Preview")
    sc.collection.children.link(exp)
    sc.collection.children.link(prev)
    return exp, prev


def build_armature(name, bones, coll):
    """bones: list of (name, head, tail, parent[, roll_degrees])."""
    ad = bpy.data.armatures.new(name)
    ao = bpy.data.objects.new(name, ad)
    coll.objects.link(ao)
    ad.display_type = "OCTAHEDRAL"
    ao.show_in_front = True
    bpy.context.view_layer.objects.active = ao
    ao.select_set(True)
    bpy.ops.object.mode_set(mode="EDIT")
    for b in bones:
        nm, h, t, p = b[:4]
        roll = b[4] if len(b) > 4 else 0.0
        eb = ad.edit_bones.new(nm)
        eb.head = h
        eb.tail = t
        eb.roll = math.radians(roll)
        if p:
            eb.parent = ad.edit_bones[p]
        eb.use_deform = nm != "root"
    bpy.ops.object.mode_set(mode="OBJECT")
    for pb in ao.pose.bones:
        pb.rotation_mode = "XYZ"
    return ao


def skin(mesh_ob, arm_ob):
    mesh_ob.parent = arm_ob
    mod = mesh_ob.modifiers.new("Armature", "ARMATURE")
    mod.object = arm_ob


def _local_rot(M, rot_deg, prev):
    if isinstance(rot_deg, list):
        # list of (world_axis, degrees) applied in order
        Rw = Matrix.Identity(3)
        for axis, deg in rot_deg:
            Rw = Matrix.Rotation(math.radians(deg), 3, Vector(axis).normalized()) @ Rw
    else:
        Rw = Euler([math.radians(a) for a in rot_deg], "XYZ").to_matrix()
    Rl = M.transposed() @ Rw @ M
    return Rl.to_euler("XYZ", prev) if prev is not None else Rl.to_euler("XYZ")


def make_actions(ao, specs, loc_scale=1.0):
    """specs: list of (name, n_frames, n_keys, pose_fn). pose_fn(phase 0..1) returns
    {bone: {"rot": (x, y, z) world-axis degrees or [(world_axis, degrees), ...],
            "loc": (x, y, z) world metres,
            "scale": s or (x, y, z) local}}.
    Every channel used by any action is keyed in all actions so switching resets
    the pose. Keys are evenly spaced, the last key equals the first, and every
    F-curve gets a Cycles modifier so Bezier handles wrap seamlessly."""
    rest = {b.name: b.matrix_local.to_3x3() for b in ao.data.bones}
    sampled = {}
    used = {}
    for name, nf, nk, fn in specs:
        poses = [fn(k / nk) for k in range(nk)]
        poses.append(poses[0])
        sampled[name] = poses
        for p in poses:
            for bone, d in p.items():
                for kind in d:
                    used.setdefault((bone, kind), True)
    # convert to local channel values
    local = {}
    for name, nf, nk, fn in specs:
        chans = {}
        for (bone, kind) in sorted(used):
            M = rest[bone]
            vals = []
            prev = None
            for p in sampled[name]:
                d = p.get(bone, {})
                if kind == "rot":
                    e = _local_rot(M, d.get("rot", (0, 0, 0)), prev)
                    prev = e
                    vals.append(tuple(e))
                elif kind == "loc":
                    vals.append(tuple(M.transposed() @ (Vector(d.get("loc", (0, 0, 0))) * loc_scale)))
                elif kind == "scale":
                    s = d.get("scale", 1.0)
                    vals.append((s, s, s) if isinstance(s, (int, float)) else tuple(s))
            chans[(bone, kind)] = vals
        local[name] = chans
    # which indices are ever non-rest
    restval = {"rot": 0.0, "loc": 0.0, "scale": 1.0}
    live = set()
    for name in local:
        for (bone, kind), vals in local[name].items():
            for i in range(3):
                if any(abs(v[i] - restval[kind]) > 1e-5 for v in vals):
                    live.add((bone, kind, i))
    path = {"rot": "rotation_euler", "loc": "location", "scale": "scale"}
    ao.animation_data_create()
    actions = []
    for name, nf, nk, fn in specs:
        act = bpy.data.actions.new(name)
        ao.animation_data.action = act
        for (bone, kind), vals in local[name].items():
            for i in range(3):
                if (bone, kind, i) not in live:
                    continue
                fc = act.fcurve_ensure_for_datablock(ao, f'pose.bones["{bone}"].{path[kind]}', index=i,
                                                     group_name=bone)
                kp = fc.keyframe_points
                kp.add(len(vals))
                for k, v in enumerate(vals):
                    f = 1 + nf * k / nk
                    kp[k].co = (f, v[i])
                    kp[k].interpolation = "BEZIER"
                    kp[k].handle_left_type = "AUTO_CLAMPED"
                    kp[k].handle_right_type = "AUTO_CLAMPED"
                fc.modifiers.new("CYCLES")
                fc.update()
        act.use_fake_user = True
        act.use_frame_range = True
        act.frame_start = 1
        act.frame_end = 1 + nf
        act.use_cyclic = True
        actions.append(act)
    # Storage arrangement for glTF: no active action, one muted NLA track per
    # action (track named after the action), fake users on both actions.
    ad = ao.animation_data
    ad.action = None
    for act in actions:
        tr = ad.nla_tracks.new()
        tr.name = act.name
        st = tr.strips.new(act.name, 1, act)
        st.action_slot = act.slots[0]
        tr.mute = True
    # reset pose
    for pb in ao.pose.bones:
        pb.location = (0, 0, 0)
        pb.rotation_euler = (0, 0, 0)
        pb.scale = (1, 1, 1)
    return actions


def setup_preview(prev_coll, ground_hex="#C9A27A"):
    sc = bpy.context.scene
    # ground: 10 x 10 m with a darker 1 x 1 m tile under the character
    def quad(name, size, z, hexcol, rough=0.9):
        s = size / 2
        me = bpy.data.meshes.new(name)
        me.from_pydata([(-s, -s, z), (s, -s, z), (s, s, z), (-s, s, z)], [], [(0, 1, 2, 3)])
        me.materials.append(make_material(name + "_mat", hexcol, rough))
        ob = bpy.data.objects.new(name, me)
        prev_coll.objects.link(ob)
        return ob
    quad("PreviewGround", 12.0, 0.0, ground_hex)
    quad("PreviewTile", 0.98, 0.001, "#B48A63")
    sun_d = bpy.data.lights.new("PreviewSun", "SUN")
    sun_d.energy = 3.2
    sun_d.angle = math.radians(8)
    sun = bpy.data.objects.new("PreviewSun", sun_d)
    sun.rotation_euler = (math.radians(42), 0, math.radians(-35))
    prev_coll.objects.link(sun)
    fill_d = bpy.data.lights.new("PreviewFill", "SUN")
    fill_d.energy = 0.8
    fill_d.use_shadow = False
    fill = bpy.data.objects.new("PreviewFill", fill_d)
    fill.rotation_euler = (math.radians(60), 0, math.radians(150))
    prev_coll.objects.link(fill)
    cam_d = bpy.data.cameras.new("PreviewCamera")
    cam = bpy.data.objects.new("PreviewCamera", cam_d)
    prev_coll.objects.link(cam)
    sc.camera = cam
    w = bpy.data.worlds.new("PreviewWorld")
    try:
        w.use_nodes = True
    except Exception:
        pass
    bg = w.node_tree.nodes.get("Background")
    if bg:
        bg.inputs[0].default_value = hex_linear("#BFD3E6")
        bg.inputs[1].default_value = 0.9
    w.color = hex_linear("#BFD3E6")[:3]
    sc.world = w
    sc.view_settings.view_transform = "Standard"
    sc.view_settings.look = "None"


def finish_and_save(path, frame_end=49):
    sc = bpy.context.scene
    sc.frame_start = 1
    sc.frame_end = frame_end
    sc.frame_set(1)
    bpy.ops.object.select_all(action="DESELECT")
    # drop anything orphaned (default data, unused materials)
    for _ in range(3):
        bpy.data.orphans_purge(do_local_ids=True, do_linked_ids=True, do_recursive=True)
    bpy.context.preferences.filepaths.save_version = 0
    os.makedirs(os.path.dirname(path), exist_ok=True)
    bpy.ops.wm.save_as_mainfile(filepath=path, compress=False)
    print("SAVED", path)


def build_character(cid, build_geometry, bones, idle_fn, walk_fn, materials_spec,
                    idle_frames=48, walk_frames=24, idle_keys=24, walk_keys=12, scale=1.0):
    """Full pipeline: reset, materials, mesh, armature, skin, actions, preview rig, save."""
    exp, prev = reset_scene()
    mats = {k: make_material(k, *v[:1], **(v[1] if len(v) > 1 else {})) for k, v in materials_spec.items()}
    B = Builder()
    build_geometry(B)
    if scale != 1.0:
        B.V = [v * scale for v in B.V]
        bones = [(b[0], tuple(Vector(b[1]) * scale), tuple(Vector(b[2]) * scale)) + tuple(b[3:]) for b in bones]
    arm = build_armature(cid + "_rig", bones, exp)
    mesh = B.build(cid + "_mesh", mats, exp)
    skin(mesh, arm)
    make_actions(arm, [("Idle", idle_frames, idle_keys, idle_fn),
                       ("Walk", walk_frames, walk_keys, walk_fn)], loc_scale=scale)
    setup_preview(prev)
    # unused materials are purged; report
    print("TRIS", cid, B.tri_count())
    parts = {}
    for lbl, n in B.parts:
        parts[lbl] = parts.get(lbl, 0) + n
    print("PARTS", sorted(parts.items(), key=lambda x: -x[1])[:12])
    finish_and_save(os.path.join(CHAR_DIR, cid + ".blend"), 1 + idle_frames)
    return B


# small maths helpers for pose functions
TAU = 2 * math.pi


def leg_depth(a1, a2, l1, l2):
    """Vertical hip-to-ankle distance for thigh pitch a1 and knee bend a2 (degrees)."""
    return l1 * math.cos(math.radians(a1)) + l2 * math.cos(math.radians(a1 + a2))


def planted_bob(leg_angles, l1, l2):
    """Hip drop that keeps the lowest ankle at its rest height."""
    deepest = max(leg_depth(a1, a2, l1, l2) for a1, a2 in leg_angles)
    return deepest - (l1 + l2)


def sn(p, cycles=1, off=0.0):
    return math.sin(TAU * (p * cycles + off))


def cs(p, cycles=1, off=0.0):
    return math.cos(TAU * (p * cycles + off))
