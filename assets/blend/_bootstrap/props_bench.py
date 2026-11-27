# Bootstrap generator for assets/blend/props/bench.blend.
# WARNING: re-running this script OVERWRITES bench.blend and any manual edits
# made to it in Blender. The .blend is the source of truth; this script is kept
# for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/props_bench.py
#
# 2 x 1 m waiting bench: three moulded seats on a steel beam, one of them a
# mismatched replacement. Sockets: socket.use in front of the centre, and
# socket.seat_1..3 on each seat (at seat height, -Y facing out from the backrest).

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "bench"
L.new_scene()

parts = []
P = parts.append
SEAT_Z = 0.45
xs = (-0.62, 0.0, 0.62)
seat_mats = ("rust", "teal", "hazard_yellow")

# legs and beam
for sx in (-1, 1):
    x = sx * 0.85
    P(L.box((0.08, 0.5, 0.05), (x, 0.02, 0.025), "dark_metal", bevel=0.015))
    P(L.box((0.07, 0.07, 0.36), (x, 0.05, 0.05 + 0.18), "dark_metal", bevel=0.015))
    P(L.cyl(0.03, 0.01, (x, -0.2, 0.005), "rubber", verts=8, bevel=0.0))
    P(L.cyl(0.03, 0.01, (x, 0.24, 0.005), "rubber", verts=8, bevel=0.0))
P(L.box((1.86, 0.1, 0.08), (0, 0.05, 0.38), "steel", bevel=0.02))
# back support bar
P(L.box((1.8, 0.05, 0.05), (0, 0.24, 0.55), "steel", bevel=0.015))

for i, x in enumerate(xs):
    m = seat_mats[i]
    # seat pan, slightly dished back
    P(L.box((0.54, 0.46, 0.06), (x, -0.02, SEAT_Z), m, bevel=0.025, seg=2, rot=(-4, 0, 0)))
    # back rest, leaning back
    P(L.box((0.52, 0.06, 0.42), (x, 0.24, SEAT_Z + 0.27), m, bevel=0.025, seg=2, rot=(-12, 0, 0)))
    # bracket
    P(L.box((0.12, 0.2, 0.06), (x, 0.08, SEAT_Z - 0.06), "dark_metal", bevel=0.015))
    P(L.box((0.08, 0.05, 0.25), (x, 0.24, SEAT_Z + 0.08), "dark_metal", bevel=0.012, rot=(-12, 0, 0)))

# decals on the front of the backrests: frame tilted with the backrest
import math  # noqa: E402

v_back = (0, math.sin(math.radians(12)), math.cos(math.radians(12)))


def back_frame(x, up=0.0, out=0.002):
    c = (x, 0.24 - 0.031 + v_back[1] * up, SEAT_Z + 0.27 + 0.006 + v_back[2] * up)
    n = (0, -0.978, 0.208)
    return L.frame_from((c[0] + n[0] * out, c[1] + n[1] * out, c[2] + n[2] * out), (1, 0, 0), v_back)


def rect(w, h, ang):
    ca, sa = math.cos(math.radians(ang)), math.sin(math.radians(ang))
    return [(x * ca - y * sa, x * sa + y * ca) for (x, y) in ((-w / 2, -h / 2), (w / 2, -h / 2), (w / 2, h / 2),
                                                               (-w / 2, h / 2))]


# the middle seat is a mismatched teal replacement held on with duct tape
P(L.prism([rect(0.34, 0.06, 25), rect(0.34, 0.06, -20)], back_frame(0.0, 0.05), 0.004, "steel"))
# the right seat carries a port sticker
parts += L.planet_logo(back_frame(0.62, 0.06), 0.045, "rust", "rust", depth=0.003, gap_mat="hazard_yellow",
                       name="sticker")
# the left seat pan has a taped crack
P(L.prism([rect(0.22, 0.05, -20)], L.frame_from((-0.6, -0.06, SEAT_Z + 0.032), (1, 0, 0), (0, 1, 0)), 0.004,
          "steel"))
# armrests between seats
for x in (-0.31, 0.31):
    P(L.box((0.06, 0.34, 0.04), (x, 0.0, SEAT_Z + 0.2), "dark_metal", bevel=0.015))
    P(L.box((0.05, 0.05, 0.2), (x, 0.0, SEAT_Z + 0.08), "dark_metal", bevel=0.01))
# a forgotten drink can on the right seat
P(L.cyl(0.035, 0.12, (0.72, -0.12, SEAT_Z + 0.09), "neon_red", verts=8, bevel=0.0))
P(L.cyl(0.036, 0.04, (0.72, -0.12, SEAT_Z + 0.09), "cream", verts=8, bevel=0.0, caps=False))

body = L.join(parts, ID)
L.socket("use", (0, -0.8, 0), face=(0, 1))   # -Y faces the bench
for i, x in enumerate(xs):
    L.socket("seat_%d" % (i + 1), (x, -0.05, SEAT_Z + 0.03), face=(0, -1), size=0.2)  # faces out
print("TRIS", L.tri_count())
L.setup_preview(figure=(1.4, 0.3, 0))
L.render_preview(ID)
L.save("props", ID)
