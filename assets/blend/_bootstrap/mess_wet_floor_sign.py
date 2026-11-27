# Bootstrap generator for assets/blend/props/wet_floor_sign.blend.
# WARNING: re-running this script OVERWRITES wet_floor_sign.blend and any
# manual edits made to it in Blender. The .blend is the source of truth; this
# script is kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/mess_wet_floor_sign.py
#
# A yellow folding A-frame sign, 1 x 1 tile, about 0.65 m tall, with a
# slipping-alien pictogram (antennae, flailing arms, legs in the air, a puddle)
# built from flat geometry on both faces, and "WET!" across the top.

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "wet_floor_sign"
L.new_scene()

parts = []
P = parts.append

H = 0.62          # panel length along its slope
SPLAY = math.radians(13)
TH = 0.016
BOT_Y = H * math.sin(SPLAY)     # half the spread at the floor


def outline():
    """Panel outline in its own frame: x across, y up the slope."""
    pts = [(-0.17, 0.0), (0.17, 0.0), (0.15, H - 0.07)]
    for i in range(1, 6):
        a = math.radians(90 * i / 6)
        pts.append((0.08 + 0.07 * math.cos(a), H - 0.07 + 0.07 * math.sin(a)))
    pts += [(-0.08, H)]
    for i in range(1, 6):
        a = math.radians(90 + 90 * i / 6)
        pts.append((-0.08 + 0.07 * math.cos(a), H - 0.07 + 0.07 * math.sin(a)))
    pts.append((-0.15, H - 0.07))
    return pts


def rect(x0, y0, x1, y1):
    return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]


def bar(p0, p1, w):
    (x0, y0), (x1, y1) = p0, p1
    dx, dy = x1 - x0, y1 - y0
    ln = math.hypot(dx, dy)
    nx, ny = -dy / ln * w / 2, dx / ln * w / 2
    return [(x0 - nx, y0 - ny), (x1 - nx, y1 - ny), (x1 + nx, y1 + ny), (x0 + nx, y0 + ny)]


def pictogram():
    """The slipping alien, mid-fall, in panel coordinates (centred at x = 0)."""
    cy = 0.19
    polys = []
    # body: leaning back, a lozenge
    polys.append(bar((0.03, cy + 0.02), (-0.04, cy + 0.11), 0.06))
    # head with two antennae
    polys.append(L.circle2d(-0.07, cy + 0.17, 0.038, 12))
    polys.append(bar((-0.08, cy + 0.2), (-0.11, cy + 0.26), 0.01))
    polys.append(bar((-0.055, cy + 0.205), (-0.035, cy + 0.265), 0.01))
    polys.append(L.circle2d(-0.112, cy + 0.268, 0.013, 6))
    polys.append(L.circle2d(-0.033, cy + 0.272, 0.013, 6))
    # arms flailing
    polys.append(bar((-0.02, cy + 0.1), (0.05, cy + 0.17), 0.018))
    polys.append(bar((0.05, cy + 0.17), (0.06, cy + 0.22), 0.016))
    polys.append(bar((-0.05, cy + 0.08), (-0.11, cy + 0.06), 0.018))
    polys.append(bar((-0.11, cy + 0.06), (-0.13, cy + 0.11), 0.016))
    # legs: one kicked high, one skidding out
    polys.append(bar((0.03, cy + 0.03), (0.1, cy + 0.08), 0.022))
    polys.append(bar((0.1, cy + 0.08), (0.13, cy + 0.15), 0.02))
    polys.append(bar((0.02, cy + 0.01), (0.07, cy - 0.06), 0.022))
    polys.append(bar((0.07, cy - 0.06), (0.13, cy - 0.065), 0.02))
    # puddle and splash drops
    polys.append(L.circle2d(0.0, cy - 0.12, 0.12, 14, ry=0.025))
    polys.append(L.circle2d(-0.1, cy - 0.06, 0.012, 6))
    polys.append(L.circle2d(-0.06, cy - 0.04, 0.009, 6))
    polys.append(L.circle2d(0.09, cy - 0.1, 0.01, 6))
    # motion swooshes
    polys.append(bar((-0.15, cy + 0.0), (-0.12, cy - 0.04), 0.008))
    polys.append(bar((-0.15, cy + 0.04), (-0.13, cy + 0.0), 0.008))
    return polys


for side in (-1, 1):            # -1 front panel (faces -Y), +1 back panel
    ox, oy = 0.0, side * BOT_Y
    up = (0.0, -side * math.sin(SPLAY), math.cos(SPLAY))
    u = (-side, 0.0, 0.0) if side > 0 else (1.0, 0.0, 0.0)
    fr = L.frame_from((ox, oy, 0.0), u, up)
    nrm = fr[1].cross(fr[2])
    # panel: yellow with a black border strip and a dark foot
    P(L.prism([outline()], L.frame_from(tuple(fr[0] - nrm * TH), u, up), TH, "hazard_yellow", bevel=0.005, seg=1))
    fr_d = L.frame_from(tuple(fr[0] + nrm * 0.0008), u, up)
    border = []
    o = outline()
    for i in range(len(o)):
        a, b = o[i], o[(i + 1) % len(o)]
        # inset by 0.012 towards the centre
        ca = (a[0] * 0.93, 0.02 + a[1] * 0.95)
        cb = (b[0] * 0.93, 0.02 + b[1] * 0.95)
        border.append(bar(ca, cb, 0.012))
    P(ML.flat(border, fr_d, "rubber"))
    P(ML.flat(pictogram(), L.frame_from(tuple(fr[0] + nrm * 0.0012), u, up), "rubber"))
    P(L.text_mesh("WET!", 0.085, L.frame_from(tuple(fr[0] + nrm * 0.001 + fr[2] * 0.535), u, up), 0.002, "rubber",
                  name="wet_txt"))
    # rubber feet
    for fx in (-0.14, 0.14):
        P(L.box((0.05, 0.04, 0.025), (fx, oy - side * 0.004, 0.0125), "rubber", bevel=0.008, seg=1))
# hinge and handle at the top
top_z = H * math.cos(SPLAY)
P(L.cyl(0.014, 0.2, (0, 0, top_z - 0.012), "dark_metal", verts=8, rot=(0, 90, 0), bevel=0.0))
P(L.torus(0.05, 0.011, (0, 0, top_z - 0.004), (90, 0, 0), "dark_metal", seg=12, sides=5, arc=180))
# a spreader bar between the panels, low down
P(L.tube([(-0.12, -BOT_Y * 0.6, 0.18), (-0.12, BOT_Y * 0.6, 0.18)], 0.006, "steel", sides=4))
P(L.tube([(0.12, -BOT_Y * 0.6, 0.18), (0.12, BOT_Y * 0.6, 0.18)], 0.006, "steel", sides=4))

body = L.join(parts, ID)
print("TRIS", L.tri_count())
L.setup_preview(figure=(-0.8, 0.7, 0), az=30, el=22)
L.render_preview(ID)
ML.aim_camera((0, 0, 0.3), 0, 8, 2.2)
ML.render_to(os.path.join(ML.TMP, "wet_floor_sign_front.png"))
ML.tile_grid()
ML.aim_camera((0, 0, 0.3), 40, 40, 14, res=(720, 480))
ML.render_to(os.path.join(ML.TMP, "wet_floor_sign_game.png"))
ML.remove_refs()
L.save("props", ID)
