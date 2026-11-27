# One telescoping leaf of the vertical port hatch. Three leaves fit inside
# the 0.86 m opening of door_frame and stack on separate tracks in its header.
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L

L.new_scene()
height = 2.2 / 3
parts = [L.box((0.856, 0.021, height), (0, 0, height / 2), "dark_metal", bevel=0.007)]
for side in (-1, 1):
    # A pressed teal face, a steel kick rail and amber lift indicators on both faces.
    parts.append(L.box((0.80, 0.007, height - 0.06), (0, side * 0.013, height / 2),
                       "teal", bevel=0.009))
    parts.append(L.box((0.75, 0.006, 0.035), (0, side * 0.018, 0.09),
                       "steel", bevel=0.004))
    for x in (-0.30, 0.30):
        parts.append(L.box((0.11, 0.006, 0.025), (x, side * 0.018, height - 0.10),
                           "amber_light", bevel=0.003))
    for x, slope in ((-0.045, -0.55), (0.045, 0.55)):
        parts.append(L.box((0.116, 0.006, 0.032), (x, side * 0.018, height / 2),
                           "cream", bevel=0.004, rot=(0, slope, 0)))

L.join(parts, "hatch_panel")
L.save("structures", "hatch_panel")
