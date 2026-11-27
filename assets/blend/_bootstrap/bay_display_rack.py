# Bootstrap generator for assets/blend/props/display_rack.blend.
# WARNING: re-running this script OVERWRITES display_rack.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_display_rack.py
#
# 1 x 1 tile, about 1.7 m tall. A rotating wire spinner rack on a weighted
# base: three tiers of postcards on all four faces, a tier of keyrings on
# hooks, novelty squeaky slugs in a tray at the bottom, and a round GIFTS sign
# on top. The rack is turned a little on its pole; the sign faces the front.

import math
import os
import random
import sys

from mathutils import Matrix, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "display_rack"
parts = B.start()
B.materials()
P = parts.append
rnd = random.Random(9)

SPIN = math.radians(-24)        # how far the rack is turned on its pole
HW = 0.2                        # half width of the square column
TIERS = [0.62, 0.92, 1.22]      # postcard pocket bottoms
KEYS_Z = 0.42                   # keyring hooks


def rz(x, y, a=SPIN):
    c, s = math.cos(a), math.sin(a)
    return (x * c - y * s, x * s + y * c)


def face_frame(k, z, out=0.0):
    """Drawing frame on face k of the column (0 = front), u along the face,
    v up, normal pointing outward."""
    a = SPIN + k * math.pi / 2
    n = Vector((math.sin(a), -math.cos(a), 0))       # outward normal (k=0 -> -Y)
    u = Vector((math.cos(a), math.sin(a), 0))
    o = n * (HW + out) + Vector((0, 0, z))
    return o, u, n


# ---------------------------------------------------------------- base and pole
P(L.cyl(0.3, 0.06, (0, 0, 0.03), "dark_metal", verts=20, bevel=0.015, seg=1))
P(L.prism(L.arc_quads(0, 0, 0.28, 0.28, 0.2, 0.2, 0, 360, 20), L.frame_from((0, 0, 0.06), (1, 0, 0), (0, 1, 0)),
          0.006, "hazard_yellow"))
P(L.cyl(0.05, 0.08, (0, 0, 0.1), "steel", verts=10, bevel=0.0))
P(L.cyl(0.022, 1.5, (0, 0, 0.8), "steel", verts=8, bevel=0.0))

# ---------------------------------------------------------------- wire column
corners = [rz(sx * HW, sy * HW) for (sx, sy) in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
for (cx, cy) in corners:
    P(L.tube([(cx, cy, 0.3), (cx, cy, 1.5)], 0.008, "steel", sides=4))
for z in [0.3] + [t - 0.01 for t in TIERS] + [1.5]:
    P(L.tube([(cx, cy, z) for (cx, cy) in corners], 0.007, "steel", sides=4, closed=True))
# a cross brace at the top to the pole
P(L.tube([(corners[0][0], corners[0][1], 1.5), (corners[2][0], corners[2][1], 1.5)], 0.007, "steel", sides=4))
P(L.tube([(corners[1][0], corners[1][1], 1.5), (corners[3][0], corners[3][1], 1.5)], 0.007, "steel", sides=4))

# ---------------------------------------------------------------- postcards in wire pockets
SKY = ["sign_blue", "teal", "hazard_yellow", "neon_red", "plant_purple", "rust"]
GROUND = ["rust", "sand_panel", "plant_dark", "dark_metal", "cream"]
for t, z in enumerate(TIERS):
    for k in range(4):
        o, u, n = face_frame(k, z)
        # pocket lip wire in front of the cards
        lip0 = o + n * 0.03 - u * HW + Vector((0, 0, 0.05))
        lip1 = o + n * 0.03 + u * HW + Vector((0, 0, 0.05))
        P(L.tube([lip0, lip1], 0.006, "steel", sides=4))
        for c in (-1, 1):
            if (t, k, c) in ((2, 1, 1), (0, 3, -1)):
                continue      # sold out
            ctr = o + n * 0.015 + u * (c * 0.095) + Vector((0, 0, 0.1))
            tilt = math.radians(8 + rnd.uniform(-3, 3))
            v = Vector((0, 0, 1)) * math.cos(tilt) - n * math.sin(tilt)
            fr = (ctr, u, v)
            sky = SKY[(t * 4 + k * 2 + c) % len(SKY)]
            gnd = GROUND[(t + k + c) % len(GROUND)]
            # the card itself (white border), its sky and ground, and a sun or planet
            fr0 = (ctr + n * 0.0, u, v)
            P(L.prism([[(-0.075, -0.1), (0.075, -0.1), (0.075, 0.1), (-0.075, 0.1)]], fr0, -0.006, "paper", name="card"))
            P(ML.flat([[(-0.063, -0.02), (0.063, -0.02), (0.063, 0.088), (-0.063, 0.088)]], (ctr + n * 0.001, u, v), sky, name="sky"))
            P(ML.flat([[(-0.063, -0.088), (0.063, -0.088), (0.063, -0.02), (0.03, 0.0), (-0.02, -0.03), (-0.063, -0.005)]],
                      (ctr + n * 0.0015, u, v), gnd, name="gnd"))
            sun = "cream" if sky not in ("hazard_yellow", "cream") else "neon_red"
            P(ML.flat([L.circle2d(0.025 * c, 0.045, 0.022, 8)], (ctr + n * 0.002, u, v), sun, name="sun"))

# ---------------------------------------------------------------- keyrings on hooks
CHARMS = [("neon_red", "star"), ("teal", "rocket"), ("hazard_yellow", "planet"), ("plant_purple", "blob")]
for k in range(4):
    o, u, n = face_frame(k, KEYS_Z + 0.12)
    P(L.tube([o - u * HW, o + u * HW], 0.007, "steel", sides=4))
    for c in (-1, 0, 1):
        base = o + u * (c * 0.12)
        hook_end = base + n * 0.07 + Vector((0, 0, 0.01))
        P(L.tube([base, base + n * 0.07, hook_end], 0.004, "steel", sides=3))
        mat, kind = CHARMS[(k + c + 1) % 4]
        ring_c = base + n * 0.06 + Vector((0, 0, -0.03))
        P(L.torus(0.018, 0.004, tuple(ring_c), (0, 90, math.degrees(SPIN + k * math.pi / 2)), "steel", seg=8, sides=3))
        cc = ring_c + Vector((0, 0, -0.06))
        fr = (cc, u, Vector((0, 0, 1)))
        if kind == "star":
            pts = []
            for i in range(10):
                a = math.pi / 2 + i * math.pi / 5
                rr = 0.035 if i % 2 == 0 else 0.015
                pts.append((rr * math.cos(a), rr * math.sin(a)))
            P(L.prism([pts], (cc - n * 0.006, u, Vector((0, 0, 1))), 0.012, mat))
        elif kind == "rocket":
            P(L.prism([[(-0.012, -0.03), (0.012, -0.03), (0.012, 0.02), (0.0, 0.04), (-0.012, 0.02)],
                       [(-0.025, -0.035), (-0.012, -0.035), (-0.012, -0.01)], [(0.012, -0.035), (0.025, -0.035), (0.012, -0.01)]],
                      (cc - n * 0.006, u, Vector((0, 0, 1))), 0.012, mat))
        elif kind == "planet":
            P(L.sphere(0.022, tuple(cc), mat, seg=8, rings=5))
            P(L.torus(0.034, 0.005, tuple(cc), (75, 0, math.degrees(SPIN + k * math.pi / 2)), "cream", seg=10, sides=3))
        else:
            P(L.sphere(0.026, tuple(cc), mat, seg=8, rings=5, scale=(1, 1, 1.2)))
            P(L.sphere(0.009, tuple(cc + n * 0.022 + Vector((0, 0, 0.008))), "cream", seg=5, rings=4))

# ---------------------------------------------------------------- tray of squeaky space slugs at the bottom
P(L.tube([(cx * 1.0, cy * 1.0, 0.3) for (cx, cy) in corners], 0.01, "steel", sides=4, closed=True))
P(L.box((2 * HW - 0.02, 2 * HW - 0.02, 0.012), (0, 0, 0.3), "dark_metal", bevel=0.0, rot=(0, 0, math.degrees(SPIN))))
SLUGS = ["hazard_yellow", "plant_green", "soap_pink", "teal", "neon_red"]
for i in range(5):
    a = 2 * math.pi * i / 5 + 0.3
    sx, sy = 0.12 * math.cos(a), 0.12 * math.sin(a)
    m = SLUGS[i]
    P(L.sphere(0.055, (sx, sy, 0.34), m, seg=8, rings=5, scale=(1.4, 0.8, 0.7), rot=(0, 0, math.degrees(a) + 90)))
    hx, hy = sx + 0.06 * math.cos(a + math.pi / 2), sy + 0.06 * math.sin(a + math.pi / 2)
    P(L.sphere(0.016, (hx, hy, 0.39), "cream", seg=6, rings=4))
    P(L.sphere(0.008, (hx + 0.01 * math.cos(a), hy + 0.01 * math.sin(a), 0.395), "rubber", seg=5, rings=3))

# ---------------------------------------------------------------- GIFTS sign on top, facing the front, both sides
SZ = 1.6
P(L.cyl(0.018, 0.12, (0, 0, 1.52), "steel", verts=8, bevel=0.0))
P(L.cyl(0.17, 0.04, (0, 0, SZ), "neon_red", verts=24, rot=(90, 0, 0), bevel=0.01, seg=1))
for side in (-1, 1):
    fr = L.frame_from((0, side * 0.0205, SZ), (-side, 0, 0), (0, 0, 1))
    P(ML.flat([L.circle2d(0, 0, 0.145, 24)], fr, "hazard_yellow", name="sign_face"))
    fr2 = L.frame_from((0, side * 0.021, SZ - 0.005), (-side, 0, 0), (0, 0, 1))
    P(B.text("GIFTS", 0.085, fr2, 0.004, "neon_red", name="gifts_txt"))
    P(ML.flat([[(-0.09, -0.065), (0.09, -0.065), (0.09, -0.052), (-0.09, -0.052)]], fr2, "dark_metal", name="uline"))
# a little bulb on the very top
P(L.sphere(0.03, (0, 0, SZ + 0.2), "amber_light", seg=8, rings=5))
P(L.cyl(0.012, 0.04, (0, 0, SZ + 0.16), "dark_metal", verts=6, bevel=0.0))

B.finish(ID, parts,
         sockets=[("use", (0, -0.8, 0), (0, 1))],     # customer faces the rack (+Y)
         figure=(-0.85, 0.35, 0), az=30, el=26,
         views=[("front", (0, 0, 0.9), 0, 8, 4.0)],
         game_target=(0, 0, 0.8))
