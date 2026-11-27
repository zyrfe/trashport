# Bootstrap generator for assets/blend/props/toilet_stall.blend.
# WARNING: re-running this script OVERWRITES toilet_stall.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_toilet_stall.py
#
# 1 x 1 tile, about 2.1 m tall. A toilet cubicle: thin partitions on three
# sides raised on little legs, open at the front with a pair of saloon half
# doors swinging inward, and an engaged/vacant lamp box on the header (green,
# vacant). Inside, one plumbing contraption serving incompatible anatomies: a
# normal bowl, a tiny low bowl, a tall trumpet funnel that pokes up above the
# partitions, and a ribbed suction hose on a hook, all fed from one cistern.
# socket.use stands just outside the front, facing in.

import math
import os
import sys

from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402
from mathutils import Matrix  # noqa: E402

ID = "toilet_stall"
parts = B.start()
B.materials()
P = parts.append

WH = 1.85            # partition height
XW = 0.44            # side partitions centre line
YBK = 0.47           # back partition centre line
YFR = -0.45          # front posts

# ---------------------------------------------------------------- partitions
for sx in (-1, 1):
    P(L.box((0.04, 0.9, WH - 0.12), (sx * XW, 0.0, 0.12 + (WH - 0.12) / 2), "sign_blue", bevel=0.012, seg=1))
    P(L.box((0.06, 0.92, 0.04), (sx * XW, 0.0, WH + 0.0), "dark_metal", bevel=0.01, seg=1))      # cap rail
    for y in (-0.36, 0.36):
        P(L.cyl(0.018, 0.12, (sx * XW, y, 0.06), "steel", verts=6, bevel=0.0))
        P(L.cyl(0.03, 0.012, (sx * XW, y, 0.006), "dark_metal", verts=8, bevel=0.0))
P(L.box((2 * XW + 0.04, 0.04, WH), (0.0, YBK, WH / 2), "sign_blue", bevel=0.012, seg=1))
P(L.box((2 * XW + 0.06, 0.06, 0.04), (0.0, YBK, WH), "dark_metal", bevel=0.01, seg=1))
# teal kick band round the outside of the partitions
for sx in (-1, 1):
    P(L.box((0.046, 0.9, 0.08), (sx * XW, 0.0, 0.2), "cream", bevel=0.0))
P(L.box((2 * XW + 0.04, 0.046, 0.08), (0.0, YBK, 0.2), "cream", bevel=0.0))
# front posts and the header
for sx in (-1, 1):
    P(L.box((0.07, 0.07, WH + 0.02), (sx * (XW - 0.005), YFR, (WH + 0.02) / 2), "dark_metal", bevel=0.015, seg=1))
P(L.box((2 * XW + 0.08, 0.08, 0.12), (0.0, YFR, WH - 0.04), "dark_metal", bevel=0.015, seg=1))
hd = L.frame_from((0.25, YFR - 0.0405, WH - 0.04), (1, 0, 0), (0, 0, 1))
P(B.text("WC", 0.075, hd, 0.003, "cream", name="wc_txt"))
# engaged / vacant lamp box on top of the header
P(L.box((0.3, 0.1, 0.11), (-0.1, YFR + 0.02, WH + 0.075), "cream", bevel=0.02, seg=1))
for (lx, mat) in ((-0.17, "red_off"), (-0.03, "green_glow")):
    P(L.sphere(0.04, (lx, YFR - 0.028, WH + 0.075), mat, seg=10, rings=6, scale=(1, 0.4, 1)))
    P(L.torus(0.042, 0.008, (lx, YFR - 0.032, WH + 0.075), (90, 0, 0), "dark_metal", seg=12, sides=4))

# ---------------------------------------------------------------- saloon half doors, swung inward
def leaf(hinge_x, side, swing_deg, mat):
    """One saloon door leaf. side=+1 hinges on the left and opens toward +X;
    swing_deg turns it inward (toward +Y) about its hinge."""
    th = math.radians(swing_deg)
    u = Vector((side * math.cos(th), math.sin(th), 0))
    up = Vector((0, 0, 1))
    o = Vector((hinge_x, YFR + 0.015, 0))
    W = XW - 0.04
    # tall at the hinge, dipping in a curve toward the middle
    poly = [(0.0, 0.5), (W, 0.5)] + [(W * (1 - t), 1.2 + 0.16 * t * t) for t in [i / 6 for i in range(7)]]
    fr = (o, u, up)
    n = u.cross(up).normalized()
    out = [L.prism([poly], fr, 0.028, mat, name="leaf", bevel=0.008, seg=1)]
    band = [[(0.04, 0.95), (W - 0.04, 0.95), (W - 0.04, 1.03), (0.04, 1.03)]]
    slats = [[(0.06, z), (W - 0.06, z), (W - 0.06, z + 0.03), (0.06, z + 0.03)] for z in (0.6, 0.7, 0.8)]
    for face in (-1, 1):
        # prism spans 0..0.028 along n; decals sit just outside each face
        oo = o + n * (0.0285 if face > 0 else -0.0005)
        uu = u if face > 0 else -u
        mx = 1 if face > 0 else -1      # mirror x on the back face so the decal lines up
        out.append(ML.flat([[(mx * x, y) for (x, y) in p] for p in band], (oo, uu, up), "neon_red", name="band"))
        out.append(ML.flat([[(mx * x, y) for (x, y) in p] for p in slats], (oo, uu, up), "sign_blue", name="slat"))
    for z in (0.6, 1.1):
        out.append(L.cyl(0.016, 0.08, (hinge_x, YFR + 0.02, z), "steel", verts=6, bevel=0.0))
    return out


parts += leaf(-(XW - 0.02), 1, 62, "cream")
parts += leaf(XW - 0.02, -1, 38, "cream")

# ---------------------------------------------------------------- the contraption: cistern and plumbing
CX, CY = 0.02, YBK - 0.1
P(L.box((0.42, 0.16, 0.3), (CX, CY, 1.02), "porcelain", bevel=0.03, seg=2))
P(L.box((0.46, 0.18, 0.04), (CX, CY, 1.19), "porcelain", bevel=0.015, seg=1))
P(L.box((0.1, 0.03, 0.025), (CX + 0.16, CY - 0.09, 1.12), "steel", bevel=0.006, seg=1, rot=(0, -15, 0)))   # flush lever
P(L.tube([(CX - 0.12, CY - 0.05, 1.18), (CX - 0.12, CY - 0.06, 0.82)], 0.004, "steel", sides=3))            # pull chain
P(L.cyl(0.02, 0.05, (CX - 0.12, CY - 0.06, 0.8), "neon_red", verts=6, bevel=0.0))
# stains and a crack on the cistern
cf = L.frame_from((CX, CY - 0.081, 1.0), (1, 0, 0), (0, 0, 1))
P(ML.flat([B.blob(-0.08, -0.06, 0.05, seed=3, wob=0.3)], cf, "porcelain_stain"))

# main bowl: a squat oval pedestal toilet, teal seat, lid up against the cistern
MBX, MBY = 0.0, 0.04
bowl = L.lathe([(0.13, 0.0), (0.12, 0.05), (0.09, 0.18), (0.14, 0.3), (0.2, 0.4), (0.21, 0.43), (0.17, 0.43), (0.08, 0.3), (0.0, 0.3)],
               (0, 0, 0), "porcelain", verts=18, cap=True)
L.deform(bowl, lambda v: Vector((v.x * 0.92, v.y * 1.2, v.z)))
bowl.data.transform(Matrix.Translation((MBX, MBY, 0)))
P(bowl)
P(L.cyl(0.1, 0.01, (MBX, MBY, 0.33), "water", verts=14, bevel=0.0))
seat = L.torus(0.165, 0.028, (0, 0, 0), (0, 0, 0), "teal", seg=18, sides=6)
L.deform(seat, lambda v: Vector((v.x * 0.95, v.y * 1.2, v.z * 0.7 + 0.45)))
seat.data.transform(Matrix.Translation((MBX, MBY, 0)))
P(seat)
P(L.box((0.34, 0.03, 0.4), (MBX, 0.275, 0.66), "teal", bevel=0.02, seg=1, rot=(-6, 0, 0)))     # lid, up
P(L.tube([(CX, CY, 0.88), (CX, CY - 0.02, 0.5), (MBX, MBY + 0.2, 0.36)], 0.035, "steel", sides=8))

# tiny low bowl for the small folk, on the right, with a little step
TBX, TBY = 0.3, 0.06
P(L.lathe([(0.06, 0.0), (0.05, 0.08), (0.1, 0.17), (0.105, 0.19), (0.08, 0.19), (0.03, 0.13), (0.0, 0.13)],
          (TBX, TBY, 0), "porcelain", verts=12))
P(L.torus(0.085, 0.016, (TBX, TBY, 0.2), (0, 0, 0), "neon_red", seg=12, sides=5))
P(L.cyl(0.065, 0.006, (TBX, TBY, 0.17), "water", verts=10, bevel=0.0))
P(L.tube([(CX + 0.15, CY, 0.88), (TBX + 0.05, CY, 0.6), (TBX + 0.03, TBY + 0.1, 0.18)], 0.02, "steel", sides=6))
P(L.box((0.16, 0.12, 0.06), (TBX - 0.02, TBY - 0.2, 0.03), "hazard_yellow", bevel=0.01, seg=1))      # step

# tall trumpet funnel for the lanky ones: up the back-left corner, bell peeking above the walls
FX, FY = -0.25, YBK - 0.08
P(L.tube([(CX - 0.15, CY, 1.05), (FX, FY, 1.15), (FX, FY, 1.72), (FX, FY - 0.05, 1.86), (FX, FY - 0.12, 1.93)],
         0.032, "dark_metal", sides=8))
BELL_TF = L._mat_tf((FX, FY - 0.12, 1.93), (100, 0, 0))
bell = L.lathe([(0.032, 0.0), (0.04, 0.07), (0.07, 0.16), (0.13, 0.23), (0.2, 0.28), (0.18, 0.28), (0.11, 0.22), (0.0, 0.19)],
               (0, 0, 0), "hazard_yellow", verts=16)
bell.data.transform(BELL_TF)
P(bell)
rim = L.torus(0.195, 0.016, (0, 0, 0.28), (0, 0, 0), "dark_metal", seg=16, sides=4)
rim.data.transform(BELL_TF)
P(rim)

# ribbed suction hose for the tentacled: up from the cistern, over the right
# partition, down the outside, its suction cup stuck to the wall
HX = XW + 0.02 + 0.018
hose = [(CX + 0.2, CY - 0.02, 1.0), (0.26, 0.32, 1.25), (0.36, 0.22, 1.7), (XW - 0.01, 0.14, 1.9),
        (XW + 0.025, 0.11, 1.9), (HX, 0.08, 1.8), (HX, 0.03, 1.5), (HX, -0.05, 1.25), (HX, -0.1, 1.16)]
P(L.tube(hose, 0.018, "plant_purple", sides=6))
for t, (x, y, z) in enumerate(((0.3, 0.29, 1.4), (0.34, 0.25, 1.58))):
    P(L.torus(0.022, 0.006, (x, y, z), (20, 25, 0), "fabric_teal_dark", seg=8, sides=3))
P(L.cyl(0.07, 0.04, (XW + 0.02 + 0.02, -0.13, 1.12), "neon_red", verts=12, r2=0.025, rot=(0, -90, 0), bevel=0.0))

# three toilet rolls on the left wall near the front: huge, normal, tiny
RX = -0.31
P(L.cyl(0.008, 0.36, (RX, -0.2, 0.72), "steel", verts=6, rot=(90, 0, 0), bevel=0.0))
for y in (-0.37, -0.03):
    P(L.box((0.12, 0.012, 0.025), (RX - 0.06, y, 0.72), "steel", bevel=0.0))
for (ry, rr, ln) in ((-0.29, 0.1, 0.13), (-0.16, 0.055, 0.1), (-0.07, 0.025, 0.05)):
    P(L.cyl(rr, ln, (RX, ry, 0.72), "paper", verts=12 if rr > 0.05 else 8, rot=(90, 0, 0), bevel=0.0))
P(L.box((0.006, 0.1, 0.22), (RX + 0.1, -0.29, 0.6), "paper", bevel=0.0))   # trailing sheet

# plunger in the back-right corner
P(L.cyl(0.07, 0.07, (0.34, 0.33, 0.035), "neon_red", verts=12, r2=0.05, bevel=0.0))
P(L.tube([(0.34, 0.33, 0.06), (0.4, 0.4, 0.7)], 0.012, "wood", sides=5))

# graffiti on the inside of the left partition and the back wall
gl = L.frame_from((-XW + 0.021, 0, 0), (0, 1, 0), (0, 0, 1))   # faces +X
tally = [[(-0.25 + i * 0.03, 1.45), (-0.24 + i * 0.03, 1.45), (-0.24 + i * 0.03, 1.6), (-0.25 + i * 0.03, 1.6)] for i in range(4)]
tally.append([(-0.27, 1.5), (-0.13, 1.57), (-0.135, 1.585), (-0.275, 1.515)])
P(ML.flat(tally, gl, "board_dark", name="graffiti"))
gb = L.frame_from((0.25, YBK - 0.021, 1.45), (1, 0, 0), (0, 0, 1))
face = L.arc_quads(0, 0, 0.08, 0.08, 0.068, 0.068, 0, 360, 12)
face += [L.circle2d(x, 0.02, 0.012, 5) for x in (-0.03, 0.0, 0.03)]
face += [[(-0.03, -0.035), (0.03, -0.035), (0.03, -0.025), (-0.03, -0.025)]]
face += [[(-0.01, 0.075), (0.0, 0.075), (-0.03, 0.14), (-0.04, 0.14)], [(0.0, 0.075), (0.01, 0.075), (0.04, 0.14), (0.03, 0.14)]]
P(ML.flat(face, gb, "neon_red", name="graffiti"))
# a puddle of something
P(L.prism([B.blob(0.1, -0.15, 0.09, seed=8, wob=0.35)], L.frame_from((0, 0, 0.001), (1, 0, 0), (0, 1, 0)), 0.002, "plant_green"))

B.finish(ID, parts,
         sockets=[("use", (0, -0.75, 0), (0, 1))],     # just outside, facing in (+Y)
         figure=(-0.9, -0.3, 0), az=28, el=32,
         views=[("front", (0, 0, 1.0), 0, 18, 5.0), ("top", (0, 0, 0.8), 30, 55, 4.5)],
         game_target=(0, 0, 0.9))
