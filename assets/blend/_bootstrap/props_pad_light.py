# Bootstrap generator for assets/blend/props/pad_light.blend.
# WARNING: re-running this script OVERWRITES pad_light.blend and any manual
# edits made to it in Blender. The .blend is the source of truth; this script is
# kept for reference only.
#
# Run: Blender -b --python assets/blend/_bootstrap/props_pad_light.py

import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

ID = "pad_light"
L.new_scene()

parts = []
P = parts.append

# concrete footing with anchor bolts
P(L.box((0.42, 0.42, 0.08), (0, 0, 0.04), "concrete", bevel=0.025))
for sx in (-1, 1):
    for sy in (-1, 1):
        P(L.cyl(0.022, 0.03, (sx * 0.15, sy * 0.15, 0.09), "dark_metal", verts=6, bevel=0.0))
P(L.prism([L.circle2d(0.1, -0.12, 0.06, 8)], L.frame_from((0, 0, 0.0801), (1, 0, 0), (0, 1, 0)), 0.002, "grime"))
# base flange
P(L.cyl(0.15, 0.04, (0, 0, 0.1), "dark_metal", verts=16, bevel=0.012))
# post: dark metal with hazard bands
z0, z1 = 0.12, 0.66
P(L.cyl(0.11, z1 - z0, (0, 0, (z0 + z1) / 2), "dark_metal", verts=16, bevel=0.0))
# a rust collar where water sits on the flange
P(L.cyl(0.113, 0.035, (0, 0, z0 + 0.02), "rust_stain", verts=16, bevel=0.0, caps=False))
for zb in (0.22, 0.42):
    P(L.cyl(0.114, 0.08, (0, 0, zb), "hazard_yellow", verts=16, bevel=0.0, caps=False))
# lamp collar
P(L.cyl(0.135, 0.05, (0, 0, z1 + 0.02), "dark_metal", verts=16, bevel=0.012))
# amber lens
zl0, zl1 = z1 + 0.045, z1 + 0.19
P(L.cyl(0.105, zl1 - zl0, (0, 0, (zl0 + zl1) / 2), "amber_light", verts=16, bevel=0.0))
# cage bars
for a in range(0, 360, 60):
    r = 0.125
    x, y = r * math.cos(math.radians(a + 30)), r * math.sin(math.radians(a + 30))
    P(L.box((0.025, 0.025, zl1 - zl0 + 0.02), (x, y, (zl0 + zl1) / 2), "dark_metal", bevel=0.006, seg=1,
            rot=(0, 0, a + 30)))
# cap
P(L.lathe([(0.0, 0.0), (0.145, 0.0), (0.14, 0.04), (0.09, 0.07), (0.0, 0.08)], (0, 0, zl1), "dark_metal",
          verts=16, sharp_angle=50))

body = L.join(parts, ID)
print("TRIS", L.tri_count())
L.setup_preview(figure=(-0.7, 0.35, 0))
L.render_preview(ID)
L.save("props", ID)
