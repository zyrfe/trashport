# Bootstrap generator for assets/blend/structures/floor_tile.blend.
# WARNING: re-running this script OVERWRITES floor_tile.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/structures_floor_tile.py
#
# 1 x 1 m, 3 cm thick (top at z = 0.03). Only the top edges are rounded, which
# leaves a shallow groove between neighbours; nothing crosses the tile edge, so
# it tiles seamlessly in any rotation.

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "floor_tile"
L.new_scene()

T = 0.03
parts = []
P = parts.append
P(L.box((1.0, 1.0, T), (0, 0, T / 2), "concrete", bevel=0.012, seg=2, bevel_axes="XY"))

top = L.frame_from((0, 0, T), (1, 0, 0), (0, 1, 0))
# worn patches: very subtle so the repeat does not jump out at a distance
L.M("concrete_scuff", "#A39D94", 0.9, 0.0)
L.M("concrete_stain", "#8E887F", 0.95, 0.0)


def blob(cx, cy, r, n, seed, squash=1.0, rot=0.0):
    pts = []
    for i in range(n):
        a = 2 * math.pi * i / n
        rr = r * (0.75 + 0.5 * ((math.sin(i * 7.31 + seed) * 43758.5) % 1.0))
        x, y = rr * math.cos(a), rr * math.sin(a) * squash
        c, s_ = math.cos(math.radians(rot)), math.sin(math.radians(rot))
        pts.append((cx + x * c - y * s_, cy + x * s_ + y * c))
    return pts


P(L.prism([blob(-0.15, -0.05, 0.22, 12, 1.0, 0.7, 20)], top, 0.0015, "concrete_scuff"))
P(L.prism([blob(0.25, 0.25, 0.1, 9, 2.0, 0.6, 30), blob(-0.3, 0.32, 0.05, 7, 3.0)], top, 0.002,
          "concrete_stain"))
# a hairline crack
crack = [(-0.38, -0.42), (-0.3, -0.33), (-0.31, -0.24), (-0.22, -0.16)]
quads = []
for (x0, y0), (x1, y1) in zip(crack[:-1], crack[1:]):
    dx, dy = x1 - x0, y1 - y0
    ln = math.hypot(dx, dy)
    nx, ny = -dy / ln * 0.006, dx / ln * 0.006
    quads.append([(x0 - nx, y0 - ny), (x1 - nx, y1 - ny), (x1 + nx, y1 + ny), (x0 + nx, y0 + ny)])
P(L.prism(quads, top, 0.002, "concrete_dark"))
# aggregate flecks
P(L.prism([L.circle2d(x, y, 0.018, 5) for (x, y) in ((0.3, -0.3), (0.36, -0.22), (-0.1, 0.35), (0.12, 0.3))],
          top, 0.0015, "concrete_dark"))

body = L.join(parts, ID)
print("TRIS", L.tri_count())
# preview a 3 x 3 patch (randomly rotated copies) to show the seamless tiling
offs, rots = [], []
for i in (-1, 0, 1):
    for j in (-1, 0, 1):
        if i or j:
            offs.append((i, j, 0))
            rots.append(((i * 3 + j) % 4) * 90)
copies = L.preview_copies(body, offs, rots)
L.setup_preview(objs=[body] + copies, figure=(-1.9, 1.2, 0), el=42)
L.render_preview(ID)
L.remove_preview_copies()
L.save("structures", ID)
