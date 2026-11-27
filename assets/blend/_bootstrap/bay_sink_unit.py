# Bootstrap generator for assets/blend/props/sink_unit.blend.
# WARNING: re-running this script OVERWRITES sink_unit.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_sink_unit.py
#
# 1 x 1 tile, about 1.4 m tall. A chunky porcelain pedestal basin against a
# tiled splashback in restroom blue: a gooseneck tap with a drip falling into a
# puddle, red and blue taps, a cracked mirror with a missing shard, a pink soap
# dispenser that has been leaking, and a WASH ALL HANDS plate.

import math
import os
import sys

from mathutils import Matrix, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bay_lib as B  # noqa: E402
import mess_lib as ML  # noqa: E402
import props_lib as L  # noqa: E402

ID = "sink_unit"
parts = B.start()
B.materials()
P = parts.append

PY = 0.44            # splashback centre line
PW, PH = 0.9, 1.4    # splashback width, height
BZ = 0.84            # basin rim height
BY = 0.12            # basin centre

# ---------------------------------------------------------------- splashback
P(L.box((PW, 0.06, PH - 0.05), (0, PY, (PH - 0.05) / 2), "cream", bevel=0.02, seg=1))
P(L.box((PW + 0.04, 0.08, 0.06), (0, PY, PH - 0.03), "sign_blue", bevel=0.02, seg=1))      # top rail
P(L.box((PW + 0.02, 0.08, 0.12), (0, PY, 0.06), "sign_blue", bevel=0.015, seg=1))          # skirting
P(L.box((PW + 0.03, 0.075, 0.05), (0, PY, 0.62), "sign_blue", bevel=0.01, seg=1))          # dado band
# tile grout below the dado and between basin and mirror
sb = L.frame_from((0, PY - 0.031, 0), (1, 0, 0), (0, 0, 1))
grout = []
for i in range(1, 6):
    x = -PW / 2 + i * PW / 6
    grout.append([(x - 0.004, 0.12), (x + 0.004, 0.12), (x + 0.004, 0.595), (x - 0.004, 0.595)])
    grout.append([(x - 0.004, 0.645), (x + 0.004, 0.645), (x + 0.004, 0.95), (x - 0.004, 0.95)])
for z in (0.27, 0.43, 0.8):
    grout.append([(-PW / 2 + 0.01, z - 0.004), (PW / 2 - 0.01, z - 0.004), (PW / 2 - 0.01, z + 0.004), (-PW / 2 + 0.01, z + 0.004)])
P(ML.flat(grout, sb, "sand_panel", name="grout"))
# a couple of mismatched replacement tiles and a mildew stain
P(ML.flat([[(0.15 + 0.004, 0.27 + 0.004), (0.3 - 0.004, 0.27 + 0.004), (0.3 - 0.004, 0.43 - 0.004), (0.15 + 0.004, 0.43 - 0.004)],
           [(-0.3 + 0.004, 0.645 + 0.004), (-0.15 - 0.004, 0.645 + 0.004), (-0.15 - 0.004, 0.8 - 0.004), (-0.3 + 0.004, 0.8 - 0.004)]],
          (Vector((0, PY - 0.0315, 0)), Vector((1, 0, 0)), Vector((0, 0, 1))), "teal", name="tiles"))
P(ML.flat([B.blob(-0.3, 0.2, 0.08, seed=12, wob=0.4)], (Vector((0, PY - 0.032, 0)), Vector((1, 0, 0)), Vector((0, 0, 1))),
          "porcelain_stain", name="mildew"))

# ---------------------------------------------------------------- pedestal basin
ped = L.lathe([(0.17, 0.0), (0.16, 0.04), (0.125, 0.12), (0.11, 0.45), (0.14, 0.62), (0.0, 0.62)], (0, 0, 0), "porcelain",
              verts=16)
L.deform(ped, lambda v: Vector((v.x, v.y * 0.85, v.z)))
ped.data.transform(Matrix.Translation((0, BY + 0.04, 0)))
P(ped)
basin = L.lathe([(0.12, 0.6), (0.2, 0.66), (0.26, 0.74), (0.28, 0.8), (0.285, BZ), (0.25, BZ + 0.012), (0.22, BZ - 0.01),
                 (0.17, BZ - 0.08), (0.0, BZ - 0.1)], (0, 0, 0), "porcelain", verts=20)
L.deform(basin, lambda v: Vector((v.x * 1.1, v.y * 0.85, v.z)))
basin.data.transform(Matrix.Translation((0, BY, 0)))
P(basin)
# back deck the tap sits on, joining the basin to the wall
P(L.box((0.8, 0.14, 0.06), (0, PY - 0.1, BZ - 0.02), "porcelain", bevel=0.02, seg=1))
# water pooled in the bottom, a grubby ring, the plughole
P(L.cyl(0.13, 0.006, (0, BY, BZ - 0.092), "water", verts=14, bevel=0.0))
P(L.cyl(0.025, 0.004, (0, BY, BZ - 0.086), "dark_metal", verts=8, bevel=0.0))
P(L.prism(L.arc_quads(0, 0, 0.27 * 1.1, 0.27 * 0.85, 0.255 * 1.1, 0.255 * 0.85, 0, 360, 16),
          L.frame_from((0, BY, BZ + 0.0125), (1, 0, 0), (0, 1, 0)), 0.002, "porcelain_stain"))
# exposed waste pipe and U-trap behind the pedestal
P(L.tube([(0.0, BY + 0.06, 0.62), (0.0, BY + 0.15, 0.5), (0.0, 0.3, 0.42), (0.0, PY - 0.03, 0.42)], 0.025, "steel", sides=8))

# ---------------------------------------------------------------- taps and the drip
TY = PY - 0.12
P(L.cyl(0.03, 0.05, (0, TY, BZ + 0.035), "steel", verts=10, bevel=0.0))
spout = [(0, TY, BZ + 0.05), (0, TY, BZ + 0.2), (0, TY - 0.03, BZ + 0.26), (0, TY - 0.09, BZ + 0.27),
         (0, TY - 0.14, BZ + 0.24), (0, TY - 0.155, BZ + 0.2)]
P(L.tube(spout, 0.018, "steel", sides=8))
P(L.cyl(0.02, 0.025, (0, TY - 0.155, BZ + 0.185), "steel", verts=8, bevel=0.0))
for (tx, mat) in ((-0.14, "neon_red"), (0.14, "sign_blue")):
    P(L.cyl(0.022, 0.05, (tx, TY, BZ + 0.035), "steel", verts=8, bevel=0.0))
    P(L.cyl(0.04, 0.03, (tx, TY, BZ + 0.07), mat, verts=4, bevel=0.008, seg=1, rot=(0, 0, 45 if tx < 0 else 20)))
    P(L.cyl(0.012, 0.012, (tx, TY, BZ + 0.09), "cream", verts=6, bevel=0.0))
# the drip: a teardrop halfway down, a second one just forming, a splash ring
DX, DY = 0.0, TY - 0.155
P(L.sphere(0.022, (DX, DY, BZ + 0.08), "water", seg=10, rings=6))
P(L.cyl(0.021, 0.04, (DX, DY, BZ + 0.11), "water", verts=10, r2=0.0, bevel=0.0))
P(L.sphere(0.013, (DX, DY, BZ + 0.162), "water", seg=8, rings=5, scale=(1, 1, 1.3)))
P(L.torus(0.04, 0.006, (DX, DY, BZ - 0.084), (0, 0, 0), "water", seg=10, sides=3))
# a puddle on the floor where it has been dripping over the rim for weeks
P(L.prism([B.blob(0.12, -0.25, 0.14, seed=14, wob=0.3), L.circle2d(-0.06, -0.38, 0.03, 6)],
          L.frame_from((0, 0, 0.001), (1, 0, 0), (0, 1, 0)), 0.002, "water"))
P(L.prism([[(0.22, -0.02), (0.25, -0.02), (0.25, -0.1), (0.235, -0.12), (0.22, -0.1)]],
          L.frame_from((0, BY - 0.24, BZ - 0.02), (1, 0, 0), (0, 0, 1)), 0.004, "water"))  # drip run down the rim

# ---------------------------------------------------------------- cracked mirror with a missing shard
MZ = 1.12
MW, MH = 0.48, 0.38
P(L.box((MW + 0.06, 0.04, MH + 0.06), (-0.08, PY - 0.045, MZ), "dark_metal", bevel=0.015, seg=1))
mf = L.frame_from((-0.08, PY - 0.066, MZ), (1, 0, 0), (0, 0, 1))
P(ML.flat([[(-MW / 2, -MH / 2), (MW / 2, -MH / 2), (MW / 2, 0.06), (0.06, 0.06), (0.12, MH / 2), (-MW / 2, MH / 2)],
           [(0.06, 0.06), (MW / 2, 0.06), (MW / 2, MH / 2)]], mf, "mirror", name="mirror"))
P(ML.flat([[(0.06, 0.06), (MW / 2, MH / 2), (0.12, MH / 2)]], mf, "board_dark", name="shard_gap"))
# cracks radiating from the impact point
cf = L.frame_from((-0.08, PY - 0.0675, MZ), (1, 0, 0), (0, 0, 1))
cracks = []
ix, iz = 0.06, 0.06
for ang, ln in ((200, 0.26), (240, 0.2), (300, 0.16), (160, 0.22), (20, 0.12), (110, 0.1)):
    a = math.radians(ang)
    ex, ez = ix + ln * math.cos(a), iz + ln * math.sin(a)
    mx, mz = ix + ln * 0.5 * math.cos(a + 0.12), iz + ln * 0.5 * math.sin(a + 0.12)
    for (x0, z0, x1, z1) in ((ix, iz, mx, mz), (mx, mz, ex, ez)):
        dx, dz = x1 - x0, z1 - z0
        d = math.hypot(dx, dz)
        nx, nz = -dz / d * 0.0035, dx / d * 0.0035
        cracks.append([(x0 - nx, z0 - nz), (x1 - nx, z1 - nz), (x1 + nx, z1 + nz), (x0 + nx, z0 + nz)])
cracks.append(L.circle2d(ix, iz, 0.012, 6))
P(ML.flat(cracks, cf, "board_dark", name="cracks"))
# a strip of tape holding a piece in
P(L.box((0.14, 0.004, 0.03), (-0.08 - 0.1, PY - 0.069, MZ - 0.08), "tape", bevel=0.0, rot=(0, -35, 0)))

# ---------------------------------------------------------------- soap dispenser, leaking
SX = 0.33
P(L.box((0.14, 0.09, 0.2), (SX, PY - 0.075, 1.08), "cream", bevel=0.025, seg=1))
P(L.box((0.08, 0.01, 0.08), (SX, PY - 0.12, 1.1), "soap_pink", bevel=0.004, seg=1))
P(L.box((0.06, 0.03, 0.04), (SX, PY - 0.125, 1.0), "dark_metal", bevel=0.01, seg=1))      # push lever
P(L.cyl(0.008, 0.025, (SX, PY - 0.12, 0.965), "dark_metal", verts=6, bevel=0.0))
P(L.lathe([(0.0, 0.0), (0.012, 0.01), (0.008, 0.06), (0.0, 0.07)], (SX, PY - 0.12, 0.88), "soap_pink", verts=8))
P(L.prism([B.blob(SX - 0.02, PY - 0.12, 0.045, seed=15, wob=0.3)], L.frame_from((0, 0, BZ + 0.01), (1, 0, 0), (0, 1, 0)), 0.006,
          "soap_pink"))

# ---------------------------------------------------------------- WASH ALL HANDS plate
P(L.box((0.4, 0.015, 0.09), (-0.08, PY - 0.04, MZ + MH / 2 + 0.1), "sign_blue", bevel=0.006, seg=1))
P(B.text("WASH ALL HANDS", 0.045, L.frame_from((-0.08, PY - 0.048, MZ + MH / 2 + 0.1), (1, 0, 0), (0, 0, 1)), 0.003,
         "cream", name="wash_txt"))

B.finish(ID, parts,
         sockets=[("use", (0, -0.8, 0), (0, 1))],     # customer faces the basin (+Y)
         figure=(-0.85, 0.1, 0), az=30, el=26,
         views=[("front", (0, 0, 0.9), 0, 10, 3.8)],
         game_target=(0, 0, 0.7))
