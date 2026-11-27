# Bootstrap generator for assets/blend/structures/landing_pad.blend.
# WARNING: re-running this script OVERWRITES landing_pad.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/structures_landing_pad.py
#
# 12 x 12 m concrete slab, 0.15 m thick (top surface at z = 0.15). Markings are
# flat decals 4-8 mm proud of the surface. Sockets sit on the top surface:
#   socket.ship  centre of the pad, ship nose toward -Y
#   socket.ramp  where shuttle_small's side ramp meets the pad (left side)
#   socket.fuel  on the right edge, opposite shuttle_small's fuel port

import math
import os
import sys

from mathutils import Matrix

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "landing_pad"
L.new_scene()

S = 12.0
T = 0.15
parts = []
P = parts.append


def h(x, y):
    v = math.sin(x * 12.9898 + y * 78.233) * 43758.5453
    return v - math.floor(v)


# ---------------------------------------------------------------- slab: 4 x 4 panels
shades = ["concrete", "concrete_light", "concrete", "concrete_dark"]
n = 4
ps = S / n
for i in range(n):
    for j in range(n):
        cx = -S / 2 + ps * (i + 0.5)
        cy = -S / 2 + ps * (j + 0.5)
        k = int(h(i + 0.3, j + 0.7) * 4)
        P(L.box((ps - 0.02, ps - 0.02, T), (cx, cy, T / 2), shades[k], bevel=0.03, seg=1))
# fill the joints slightly lower so there is no gap to the ground
P(L.box((S - 0.04, S - 0.04, T - 0.03), (0, 0, (T - 0.03) / 2), "concrete_dark", bevel=0.0))

top = L.frame_from((0, 0, T), (1, 0, 0), (0, 1, 0))
D = 0.005


def deco(polys, mat, depth=D):
    P(L.prism(polys, top, depth, mat))


# ---------------------------------------------------------------- scorch and stains
scorch = []
for r, k in ((2.3, 0), (1.35, 1)):
    pts = []
    for a in range(0, 360, 15):
        rr = r * (0.85 + 0.3 * h(a * 0.1 + k, r))
        pts.append((rr * math.cos(math.radians(a)), rr * math.sin(math.radians(a))))
    scorch.append(pts)
P(L.prism([scorch[0]], top, 0.002, "concrete_dark"))
P(L.prism([scorch[1]], top, 0.003, "grime"))
stains = [L.circle2d(-2.8, 3.6, 0.45, 9, ry=0.3, rot=20), L.circle2d(3.9, -1.7, 0.35, 8, ry=0.25, rot=-30),
          L.circle2d(1.4, 3.3, 0.25, 8), L.circle2d(-4.4, -3.9, 0.3, 8, ry=0.2)]
P(L.prism(stains, top, 0.003, "grime"))

# ---------------------------------------------------------------- big circle (worn, broken)
Rc, wc = 4.3, 0.32
quads = L.arc_quads(0, 0, Rc + wc / 2, Rc + wc / 2, Rc - wc / 2, Rc - wc / 2, 0, 360, 56)
fresh, worn = [], []
for qi, q in enumerate(quads):
    r = h(qi, 1.7)
    if r < 0.08:
        continue                        # missing paint
    (worn if r < 0.3 else fresh).append(q)
deco(fresh, "hazard_yellow")
deco(worn, "hazard_yellow_worn")

# ---------------------------------------------------------------- border line, broken
bw = 0.22
inset = 0.45
e = S / 2 - inset
segs = []
seg_len = 1.5
for side in range(4):
    for k in range(8):
        a0 = -e + k * seg_len
        a1 = min(a0 + seg_len - 0.02, e)
        if h(side, k) < 0.12:
            continue
        if side == 0:
            segs.append([(a0, -e - bw / 2), (a1, -e - bw / 2), (a1, -e + bw / 2), (a0, -e + bw / 2)])
        elif side == 1:
            segs.append([(a0, e - bw / 2), (a1, e - bw / 2), (a1, e + bw / 2), (a0, e + bw / 2)])
        elif side == 2:
            segs.append([(-e - bw / 2, a0), (-e + bw / 2, a0), (-e + bw / 2, a1), (-e - bw / 2, a1)])
        else:
            segs.append([(e - bw / 2, a0), (e + bw / 2, a0), (e + bw / 2, a1), (e - bw / 2, a1)])
deco(segs, "hazard_yellow")


# ---------------------------------------------------------------- chevrons pointing in, front and back
def chevron(cx, cy, dirn, s=0.7, th=0.3):
    """Two arms forming a V that points along dirn (+1 is +Y, -1 is -Y)."""
    tip = cy + dirn * s * 0.6
    back = cy - dirn * s * 0.2
    inner = cy + dirn * (s * 0.6 - th * 1.3)
    return [[(cx - s, back), (cx - s + th, back), (cx, inner), (cx, tip)],
            [(cx + s, back), (cx, tip), (cx, inner), (cx + s - th, back)]]


chev = []
for cx in (-1.45, 0.0, 1.45):
    chev += chevron(cx, -5.05, +1, s=0.62, th=0.3)
    chev += chevron(cx, 5.05, -1, s=0.62, th=0.3)
deco(chev, "hazard_yellow")

# ---------------------------------------------------------------- pad designation "A-1"
# The built-in font's "1" reads as a capital I, so "A-" comes from the font and
# the "1" is drawn as geometry: a stem with a flag at the top left and a foot.
ONE = [(0.05, 0.0), (0.62, 0.0), (0.62, 0.13), (0.42, 0.13), (0.42, 1.0), (0.29, 1.0),
       (0.02, 0.8), (0.07, 0.69), (0.27, 0.81), (0.27, 0.13), (0.05, 0.13)]


def pad_code(origin, u, v, size, name):
    fr = L.frame_from(origin, u, v)
    o, uu, vv = fr
    a = L.text_mesh("A-", size, fr, D, "cream", name=name, align="LEFT")
    us = [(vt.co - o).dot(uu) for vt in a.data.vertices]
    vs = [(vt.co - o).dot(vv) for vt in a.data.vertices]
    hgt, base = max(vs) - min(vs), min(vs)
    x0 = max(us) + 0.1 * hgt
    one = L.prism([[(x0 + px * hgt, base + py * hgt) for (px, py) in ONE]], fr, D, "cream", name=name + "_one")
    # centre the whole code on the origin along u
    shift = Matrix.Translation(-uu * (min(us) + x0 + 0.62 * hgt) / 2)
    a.data.transform(shift)
    one.data.transform(shift)
    return [a, one]


parts += pad_code((3.3, -4.55, T), (1, 0, 0), (0, 1, 0), 1.35, "a1")
parts += pad_code((-3.3, 4.55, T), (-1, 0, 0), (0, -1, 0), 1.35, "a1b")

# ---------------------------------------------------------------- port logo in the centre
parts += L.planet_logo(top, 0.75, "hazard_yellow", "hazard_yellow", depth=0.004, tilt=-18, n=32,
                       name="pad_logo", gap_mat="concrete_dark")

# ---------------------------------------------------------------- boarding zone at the ramp foot (left)
RAMP = (-3.48, 0.6)   # matches shuttle_small socket.ramp
zone = L.frame_from((RAMP[0] - 0.35, RAMP[1], T), (1, 0, 0), (0, 1, 0))
parts += L.hazard_band(zone, 1.3, 2.2, stripe=0.22, depth=0.004, a="hazard_yellow", b="concrete_dark",
                       name="zone")
# dashed walkway from the zone to the left edge
deco([[(-5.75, RAMP[1] - 1.1 + k * 0.55), (-4.4, RAMP[1] - 1.1 + k * 0.55),
       (-4.4, RAMP[1] - 0.92 + k * 0.55), (-5.75, RAMP[1] - 0.92 + k * 0.55)] for k in range(5)], "cream")

# ---------------------------------------------------------------- fuel point on the right edge
FUEL = (5.55, 2.4)
P(L.box((0.7, 0.9, 0.04), (FUEL[0] - 0.05, FUEL[1], T + 0.0), "dark_metal", bevel=0.012))
P(L.cyl(0.18, 0.05, (FUEL[0] - 0.05, FUEL[1], T + 0.03), "hazard_yellow", verts=14, bevel=0.012, seg=1))
P(L.cyl(0.08, 0.03, (FUEL[0] - 0.05, FUEL[1], T + 0.06), "neon_red", verts=10, bevel=0.008, seg=1))
parts += L.hazard_band(L.frame_from((FUEL[0] - 0.05, FUEL[1] - 0.62, T), (1, 0, 0), (0, 1, 0)), 0.8, 0.22,
                       stripe=0.1, depth=0.004)
parts += L.hazard_band(L.frame_from((FUEL[0] - 0.05, FUEL[1] + 0.62, T), (1, 0, 0), (0, 1, 0)), 0.8, 0.22,
                       stripe=0.1, depth=0.004)

# ---------------------------------------------------------------- hazard band on the slab edge faces
for side in range(4):
    a = side * 90
    c, s_ = math.cos(math.radians(a)), math.sin(math.radians(a))
    # outward normal is (0, -1) rotated by a; u runs along the edge
    nx, ny = s_, -c
    ux, uy = c, s_
    org = (nx * (S / 2 - 0.009), ny * (S / 2 - 0.009), T / 2)
    fr = L.frame_from(org, (ux, uy, 0), (0, 0, 1))
    parts += L.hazard_band(fr, S - 0.1, T - 0.04, stripe=0.4, depth=0.004, name="edge")

body = L.join(parts, ID)

L.socket("ship", (0, 0, T), face=(0, -1))      # parked nose direction
L.socket("ramp", (RAMP[0], RAMP[1], T), face=(-1, 0))   # walking away from the ship
L.socket("fuel", (FUEL[0], FUEL[1], T), 90)
print("TRIS", L.tri_count())
L.setup_preview(figure=(-6.8, -5.0, 0), el=40, az=30, lens=40)
L.render_preview(ID)
L.save("structures", ID)
