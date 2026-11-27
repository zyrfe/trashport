# Bootstrap generator for assets/blend/props/table_set.blend.
# WARNING: re-running this script OVERWRITES table_set.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_table_set.py
#
# 2 x 2 tiles (x, y = -1..1), about 0.8 m tall. A round diner table on one
# pedestal bolted to the floor, with four mismatched bolted stools round it
# (one taped, one split), a napkin dispenser, a ketchup bottle, a mustard
# bottle and a little tent card on top. socket.seat_1..4 sit on the stools at
# seat height, each facing the table: 1 front (-Y), 2 right, 3 back, 4 left.

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "table_set"
parts = B.start()
B.materials()
P = parts.append

TOP = 0.76          # table top surface
TR = 0.47           # table top radius
SEAT = 0.5          # stool seat top
SR = 0.71           # stool distance from the centre

# ---------------------------------------------------------------- table
P(L.cyl(0.27, 0.035, (0, 0, 0.0175), "dark_metal", verts=16, bevel=0.01, seg=1))
P(B.bolts(L.frame_from((0, 0, 0.03), (1, 0, 0), (0, 1, 0)),
          [(0.18 * math.cos(math.radians(a)), 0.18 * math.sin(math.radians(a))) for a in (45, 135, 225, 315)],
          r=0.018, depth=0.012))
P(L.cyl(0.09, 0.1, (0, 0, 0.08), "dark_metal", verts=12, r2=0.06, bevel=0.0))
P(L.cyl(0.06, TOP - 0.17, (0, 0, 0.13 + (TOP - 0.17) / 2 - 0.02), "steel", verts=12, bevel=0.0))
# spider bracket under the top
for a in (0, 90, 180, 270):
    r = math.radians(a)
    P(L.tube([(0, 0, TOP - 0.12), (0.26 * math.cos(r), 0.26 * math.sin(r), TOP - 0.045)], 0.016, "dark_metal", sides=5))
P(L.cyl(0.08, 0.04, (0, 0, TOP - 0.1), "dark_metal", verts=12, bevel=0.0))
# top: cream laminate in a red band with a chrome lip
P(L.cyl(TR, 0.06, (0, 0, TOP - 0.03), "neon_red", verts=28, bevel=0.012, seg=1))
P(L.cyl(TR + 0.012, 0.016, (0, 0, TOP - 0.03), "steel", verts=28, bevel=0.0))
P(L.cyl(TR - 0.03, 0.004, (0, 0, TOP + 0.002), "cream", verts=28, bevel=0.0))
topf = L.frame_from((0, 0, TOP + 0.0045), (1, 0, 0), (0, 1, 0))
# wear: a sticky ring, a spill, a wad of gum
P(L.prism(L.arc_quads(0.16, -0.2, 0.05, 0.05, 0.04, 0.04, 0, 360, 10), topf, 0.001, "rust_stain"))
P(L.prism([B.blob(-0.18, -0.12, 0.07, seed=7, wob=0.3)], topf, 0.001, "porcelain_stain"))
P(L.sphere(0.018, (0.28, 0.12, TOP + 0.006), "soap_pink", seg=6, rings=4, scale=(1, 1, 0.5)))

# ---------------------------------------------------------------- things on the table
# napkin dispenser: chrome box, napkins poking out of both faces
NX, NY = -0.04, 0.08
P(L.box((0.13, 0.08, 0.12), (NX, NY, TOP + 0.06), "steel", bevel=0.018, seg=1))
P(L.box((0.1, 0.1, 0.07), (NX, NY, TOP + 0.075), "paper", bevel=0.0))
P(L.box((0.09, 0.02, 0.05), (NX + 0.01, NY + 0.02, TOP + 0.14), "paper", bevel=0.0, rot=(18, 0, 6)))
# ketchup and mustard squeeze bottles
for (bx, by, m) in ((0.12, 0.1, "neon_red"), (0.1, 0.22, "hazard_yellow")):
    P(L.lathe([(0.0, 0.0), (0.038, 0.0), (0.04, 0.12), (0.03, 0.15), (0.0, 0.15)], (bx, by, TOP), m, verts=10))
    P(L.cyl(0.016, 0.03, (bx, by, TOP + 0.162), "cream", verts=8, bevel=0.0))
    P(L.cyl(0.012, 0.05, (bx, by, TOP + 0.2), m, verts=6, r2=0.003, bevel=0.0))
    P(L.cyl(0.0405, 0.04, (bx, by, TOP + 0.065), "cream", verts=10, bevel=0.0))
# a tent card with the planet logo, facing the front
tc = 0.0
P(L.box((0.12, 0.05, 0.1), (-0.2, 0.14, TOP + 0.05), "teal", bevel=0.0, taper=(1.0, 0.1)))
fr_tc = L.frame_from((-0.2, 0.14 - 0.0145, TOP + 0.05), (1, 0, 0), (0, 0.24, 0.97))
parts += L.planet_logo(fr_tc, 0.022, "cream", "cream", depth=0.002, tilt=-16, n=16, name="tc")

# ---------------------------------------------------------------- stools
STOOLS = [  # (angle of position in degrees, cushion, wear)
    (-90, "neon_red", "tape"),
    (0, "teal", None),
    (90, "hazard_yellow", "split"),
    (180, "fabric_rust", None),
]
socks = []
for i, (ang, cush, wear) in enumerate(STOOLS):
    a = math.radians(ang)
    x, y = SR * math.cos(a), SR * math.sin(a)
    P(L.cyl(0.13, 0.025, (x, y, 0.0125), "dark_metal", verts=12, bevel=0.008, seg=1))
    P(B.bolts(L.frame_from((x, y, 0.025), (1, 0, 0), (0, 1, 0)),
              [(0.09 * math.cos(math.radians(t + ang)), 0.09 * math.sin(math.radians(t + ang))) for t in (0, 120, 240)],
              r=0.014, depth=0.01))
    P(L.cyl(0.032, SEAT - 0.12, (x, y, (SEAT - 0.12) / 2 + 0.02), "steel", verts=8, bevel=0.0))
    P(L.cyl(0.1, 0.035, (x, y, SEAT - 0.1), "dark_metal", verts=12, r2=0.06, bevel=0.0, rot=(180, 0, 0)))
    # foot ring
    P(L.torus(0.15, 0.012, (x, y, 0.2), (0, 0, 0), "steel", seg=12, sides=4))
    for t in (45, 225):
        tr = math.radians(t + ang)
        P(L.tube([(x, y, 0.2), (x + 0.15 * math.cos(tr), y + 0.15 * math.sin(tr), 0.2)], 0.01, "steel", sides=4))
    # cushion in a chrome band
    P(L.cyl(0.215, 0.05, (x, y, SEAT - 0.065), "steel", verts=16, bevel=0.0))
    P(L.cyl(0.21, 0.07, (x, y, SEAT - 0.035), cush, verts=16, bevel=0.028, seg=2))
    top = L.frame_from((x, y, SEAT + 0.0005), (math.cos(a + math.pi / 2), math.sin(a + math.pi / 2), 0),
                       (math.cos(a), math.sin(a), 0))
    if wear == "tape":
        P(L.prism([[(-0.13, -0.025), (0.13, -0.025), (0.13, 0.025), (-0.13, 0.025)]],
                  L.frame_from((x, y, SEAT + 0.001), (math.cos(a + 0.7), math.sin(a + 0.7), 0),
                               (-math.sin(a + 0.7), math.cos(a + 0.7), 0)), 0.004, "tape"))
        P(L.prism([[(-0.13, -0.025), (0.13, -0.025), (0.13, 0.025), (-0.13, 0.025)]],
                  L.frame_from((x, y, SEAT + 0.003), (math.cos(a - 0.7), math.sin(a - 0.7), 0),
                               (-math.sin(a - 0.7), math.cos(a - 0.7), 0)), 0.004, "tape"))
    elif wear == "split":
        P(L.prism([[(-0.1, -0.02), (-0.02, -0.035), (0.08, -0.015), (0.11, 0.01), (0.02, 0.03), (-0.08, 0.02)]],
                  top, 0.003, "paper"))
        P(L.sphere(0.03, (x - 0.02 * math.sin(a), y + 0.02 * math.cos(a), SEAT + 0.005), "paper", seg=6, rings=4,
                   scale=(1.2, 1, 0.6)))
    socks.append((f"seat_{i + 1}", (x, y, SEAT), (-math.cos(a), -math.sin(a))))

B.finish(ID, parts, sockets=socks,
         figure=(-1.35, 0.95, 0), az=32, el=36,
         views=[("top", (0, 0, 0.5), 20, 70, 4.5)],
         game_target=(0, 0, 0.4))
