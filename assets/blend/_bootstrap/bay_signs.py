# Bootstrap generator for assets/blend/props/sign_food.blend,
# assets/blend/props/sign_shop.blend and assets/blend/props/sign_restroom.blend.
# WARNING: re-running this script OVERWRITES all three .blend files and any
# manual edits made to them in Blender. The .blend files are the source of
# truth; this script is kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_signs.py
#
# Each 1 x 1 tile and slim, about 2.6 m tall: a concrete foot with a hazard
# band, a dark pole, and a round double-sided board (dark rim, coloured face,
# cream ring) carrying a cream pictogram built from geometry, with a little
# amber lamp on top. One design, three boards:
#   sign_food      red board, a bowl with chopsticks and three wisps of steam
#   sign_shop      teal board, a one-handled shopping bag with the port's planet on it
#   sign_restroom  blue board, three very different alien silhouettes
# Also renders all three side by side from the game camera (signs_game.png).

import math
import os
import sys

import bpy
from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

BZ = 2.08          # board centre height
BR = 0.47          # board outer radius
FACE_R = 0.435     # coloured face radius
RING = (0.39, 0.415)
PS = 1.13          # pictogram scale
SW = 0.034         # stroke width
TH = 0.07          # board thickness


# ---------------------------------------------------------------- 2D pictogram helpers
def ellipse(cx, cy, rx, ry, n=16, a0=0.0, a1=360.0):
    out = []
    full = abs(a1 - a0 - 360.0) < 1e-6
    cnt = n if full else n + 1
    for i in range(cnt):
        a = math.radians(a0 + (a1 - a0) * i / n)
        out.append((cx + rx * math.cos(a), cy + ry * math.sin(a)))
    return out


def stroke(pts, w, caps=True):
    """Polyline of width w as quads, with round-ish caps."""
    polys = []
    for (x0, y0), (x1, y1) in zip(pts[:-1], pts[1:]):
        dx, dy = x1 - x0, y1 - y0
        d = math.hypot(dx, dy) or 1.0
        nx, ny = -dy / d * w / 2, dx / d * w / 2
        polys.append([(x0 - nx, y0 - ny), (x1 - nx, y1 - ny), (x1 + nx, y1 + ny), (x0 + nx, y0 + ny)])
    # joints and caps
    for (x, y) in (pts if caps else pts[1:-1]):
        polys.append(ellipse(x, y, w / 2, w / 2, 8))
    return polys


def wave(x, y0, y1, amp, n=10, phase=0.0, turns=1.25):
    return [(x + amp * math.sin(phase + turns * 2 * math.pi * i / n), y0 + (y1 - y0) * i / n) for i in range(n + 1)]


def picto_food():
    cream, cut = [], []
    # bowl: lower half-ellipse body, a rim band and a foot
    cream.append(ellipse(0.0, -0.02, 0.22, 0.16, 16, 180, 360))
    cream.append([(-0.245, -0.035), (0.245, -0.035), (0.245, 0.0), (-0.245, 0.0)])
    cream.append([(-0.08, -0.2), (0.08, -0.2), (0.06, -0.16), (-0.06, -0.16)])
    # a cut stripe round the bowl
    cut.append([(-0.205, -0.075), (0.205, -0.075), (0.19, -0.1), (-0.19, -0.1)])
    # chopsticks poking out to the right
    cream += stroke([(0.04, 0.01), (0.27, 0.2)], SW)
    cream += stroke([(0.08, 0.0), (0.3, 0.14)], SW)
    # steam
    for k, x in enumerate((-0.12, -0.03, 0.06)):
        cream += stroke(wave(x, 0.04, 0.25 - 0.03 * (k == 2), 0.025, n=8, phase=k * 1.3), SW)
    return cream, cut


def picto_shop():
    cream, cut = [], []
    # bag body (slightly tapered) and a fold band at the top
    cream.append([(-0.205, -0.22), (0.205, -0.22), (0.17, 0.09), (-0.17, 0.09)])
    # one rope handle, a single wide loop (two side-by-side arches would read as a famous logo)
    arc = ellipse(0.0, 0.09, 0.055, 0.1, 12, 0, 180)
    cream += stroke(arc, SW, caps=False)
    cut.append([(-0.17, 0.045), (0.17, 0.045), (0.168, 0.06), (-0.168, 0.06)])
    # the port's ringed planet on the bag, cut out in the board colour
    cut.append(ellipse(0.0, -0.075, 0.07, 0.07, 14))
    ring_back = L.arc_quads(0.0, -0.075, 0.135, 0.045, 0.11, 0.03, 0, 180, 6, rot=-18)
    ring_front = L.arc_quads(0.0, -0.075, 0.135, 0.045, 0.11, 0.03, 180, 360, 6, rot=-18)
    cut += ring_back + ring_front
    return cream, cut


def picto_restroom():
    cream, cut = [], []
    s = 0.92
    # 1. lanky one: small long head, antennae with blobs, stick body, very long legs
    x = -0.2
    cream.append(ellipse(x, 0.15, 0.04, 0.065, 12))
    cream += stroke([(x - 0.015, 0.2), (x - 0.05, 0.27)], 0.018)
    cream += stroke([(x + 0.015, 0.2), (x + 0.05, 0.27)], 0.018)
    cream.append(ellipse(x - 0.05, 0.275, 0.018, 0.018, 8))
    cream.append(ellipse(x + 0.05, 0.275, 0.018, 0.018, 8))
    cream.append([(x - 0.038, -0.05), (x + 0.038, -0.05), (x + 0.03, 0.08), (x - 0.03, 0.08)])
    cream += stroke([(x - 0.032, 0.07), (x - 0.07, -0.02), (x - 0.075, -0.1)], 0.024)
    cream += stroke([(x + 0.032, 0.07), (x + 0.07, -0.02), (x + 0.075, -0.1)], 0.024)
    cream += stroke([(x - 0.02, -0.04), (x - 0.03, -0.27)], 0.026)
    cream += stroke([(x + 0.02, -0.04), (x + 0.03, -0.27)], 0.026)
    # 2. tentacled blob with one big eye
    x = 0.0
    cream.append(ellipse(x, 0.0, 0.085, 0.09, 16))
    for k, tx in enumerate((-0.06, -0.02, 0.02, 0.06)):
        cream += stroke(wave(tx, -0.05, -0.25, 0.018, n=6, phase=k * 1.7, turns=0.8)[::-1], 0.024)
    cut.append(ellipse(x, 0.015, 0.038, 0.038, 12))
    eye_dot = ellipse(x + 0.008, 0.012, 0.016, 0.016, 8)
    # 3. squat horned one: wide body, little head, horns, stubby legs and arms
    x = 0.2
    cream.append([(x - 0.075, -0.2), (x + 0.075, -0.2), (x + 0.085, -0.06), (x + 0.06, -0.01), (x - 0.06, -0.01),
                  (x - 0.085, -0.06)])
    cream.append(ellipse(x, 0.03, 0.045, 0.04, 12))
    cream.append([(x - 0.04, 0.05), (x - 0.025, 0.06), (x - 0.06, 0.12)])
    cream.append([(x + 0.025, 0.06), (x + 0.04, 0.05), (x + 0.06, 0.12)])
    cream.append([(x - 0.07, -0.27), (x - 0.02, -0.27), (x - 0.025, -0.19), (x - 0.065, -0.19)])
    cream.append([(x + 0.02, -0.27), (x + 0.07, -0.27), (x + 0.065, -0.19), (x + 0.025, -0.19)])
    cream += stroke([(x - 0.08, -0.07), (x - 0.115, -0.13)], 0.03)
    cream += stroke([(x + 0.08, -0.07), (x + 0.115, -0.13)], 0.03)
    # thin dividers between them
    for dx in (-0.1, 0.1):
        cream.append([(dx - 0.005, -0.2), (dx + 0.005, -0.2), (dx + 0.005, 0.14), (dx - 0.005, 0.14)])
    sc = lambda polys: [[(px * s, py * s) for (px, py) in p] for p in polys]  # noqa: E731
    return sc(cream), sc(cut), sc([eye_dot])


VARIANTS = {
    "sign_food": ("neon_red", picto_food, "hazard_yellow"),
    "sign_shop": ("teal", picto_shop, "neon_red"),
    "sign_restroom": ("sign_blue", picto_restroom, "teal"),
}


def build(asset_id):
    board_mat, picto, sticker = VARIANTS[asset_id]
    parts = B.start()
    B.materials()
    P = parts.append

    # foot: a concrete block on a dark plate, hazard band on the front and back
    P(L.box((0.44, 0.44, 0.03), (0, 0, 0.015), "dark_metal", bevel=0.008, seg=1))
    P(L.box((0.38, 0.38, 0.16), (0, 0, 0.03 + 0.08), "concrete", bevel=0.03, seg=2, taper=(0.85, 0.85)))
    for side in (-1, 1):
        fr = L.frame_from((0, side * 0.179, 0.1), (-side, 0, 0), (0, -side * 0.178, 1))
        parts.extend(L.hazard_band(fr, 0.3, 0.06, stripe=0.04, depth=0.003, name="foot_hz"))
    P(L.cyl(0.09, 0.03, (0, 0, 0.205), "dark_metal", verts=12, bevel=0.008, seg=1))
    P(B.bolts(L.frame_from((0, 0, 0.22), (1, 0, 0), (0, 1, 0)),
              [(0.06 * math.cos(math.radians(a)), 0.06 * math.sin(math.radians(a))) for a in (45, 135, 225, 315)],
              r=0.012, depth=0.01))
    # pole, with a rust ring at the bottom and a sticker
    P(L.cyl(0.042, BZ - BR - 0.2, (0, 0, 0.2 + (BZ - BR - 0.2) / 2), "dark_metal", verts=10, bevel=0.0))
    P(L.cyl(0.044, 0.08, (0, 0, 0.3), "rust_stain", verts=10, bevel=0.0))
    P(L.box((0.06, 0.008, 0.08), (0, -0.044, 1.2), sticker, bevel=0.0))
    # yoke under the board
    P(L.cyl(0.06, 0.12, (0, 0, BZ - BR - 0.02), "dark_metal", verts=10, bevel=0.01, seg=1))
    P(L.box((0.16, TH + 0.03, 0.05), (0, 0, BZ - BR + 0.02), "dark_metal", bevel=0.012, seg=1))

    # board: dark rim disc, coloured faces, cream ring, a few rivets
    P(L.cyl(BR, TH, (0, 0, BZ), "dark_metal", verts=32, rot=(90, 0, 0), bevel=0.018, seg=2))
    for side in (-1, 1):
        y = side * (TH / 2 + 0.0005)
        u = Vector((-side, 0, 0))          # reads left-to-right from either side
        fr = (Vector((0, y, BZ)), u, Vector((0, 0, 1)))
        P(ML.flat([L.circle2d(0, 0, FACE_R, 32)], fr, board_mat, name="face"))
        fr1 = (Vector((0, side * (TH / 2 + 0.0015), BZ)), u, Vector((0, 0, 1)))
        P(ML.flat(L.arc_quads(0, 0, RING[1], RING[1], RING[0], RING[0], 0, 360, 28), fr1, "cream", name="ring"))
        res = [[[(x * PS, y * PS) for (x, y) in poly] for poly in layer] for layer in picto()]
        cream, cut = res[0], res[1]
        P(ML.flat(cream, fr1, "cream", name="picto"))
        if cut:
            fr2 = (Vector((0, side * (TH / 2 + 0.0035), BZ)), u, Vector((0, 0, 1)))
            P(ML.flat(cut, fr2, board_mat, name="cut"))
        if len(res) > 2:
            fr3 = (Vector((0, side * (TH / 2 + 0.0045), BZ)), u, Vector((0, 0, 1)))
            P(ML.flat(res[2], fr3, "cream", name="dot"))
        for k in range(4):
            a = math.radians(45 + 90 * k)
            P(L.cyl(0.012, 0.006, (0.452 * math.cos(a), side * (TH / 2 + 0.002), BZ + 0.452 * math.sin(a)), "steel",
                    verts=6, rot=(90, 0, 0), bevel=0.0))
    # rust streak down from a rivet on the front, a dent of grime on the rim
    P(ML.flat([[(0.3, -0.3), (0.32, -0.3), (0.315, -0.4), (0.305, -0.41)]],
              (Vector((0, -(TH / 2 + 0.0025), BZ)), Vector((1, 0, 0)), Vector((0, 0, 1))), "rust_stain", name="streak"))
    # lamp on top
    P(L.cyl(0.03, 0.06, (0, 0, BZ + BR + 0.02), "dark_metal", verts=8, bevel=0.0))
    P(L.sphere(0.045, (0, 0, BZ + BR + 0.085), "amber_light", seg=10, rings=6))
    P(L.torus(0.046, 0.008, (0, 0, BZ + BR + 0.07), (0, 0, 0), "dark_metal", seg=10, sides=4))

    B.finish(asset_id, parts, figure=(-0.75, 0.3, 0), az=28, el=18,
             views=[("front", (0, 0, 1.6), 0, 6, 6.5)], game_target=(0, 0, 1.2))


for aid in VARIANTS:
    build(aid)

# ---------------------------------------------------------------- the three side by side from the game camera
L.new_scene()
objs = []
for i, aid in enumerate(VARIANTS):
    ob = ML.append_object("props", aid)
    ob.location = ((i - 1) * 1.6, 0, 0)
    objs.append(ob)
bpy.context.view_layer.update()
L.setup_preview(objs=objs, figure=(-2.7, 0.2, 0), az=40, el=30)
ML.tile_grid(n=9)
ML.aim_camera((0, 0, 1.3), 40, 30, 16.0, lens=50, res=(960, 560))
ML.render_to(os.path.join(B.PREVIEW_DIR, "signs_game.png"))
ML.aim_camera((0, 0, 1.3), 40, 35, 28.0, lens=50, res=(960, 560))
ML.render_to(os.path.join(B.TMP, "signs_far.png"))
