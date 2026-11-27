# glTF export smoke test for the "bay" batch .blend files. Runs
# props_gltf_test.py unchanged against this batch's asset table, then prints
# every socket node's position and yaw as the game sees them (Bevy space,
# Y up, yaw 0 facing +Z). Exports to a folder OUTSIDE the repo (never
# assets/models); read-only for the .blend files.
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_gltf_test.py -- OUTDIR [id ...]

import math
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import props_check  # noqa: E402
from bay_check import BAY_ASSETS  # noqa: E402

props_check.ASSETS.clear()
props_check.ASSETS.update(BAY_ASSETS)
import props_gltf_test as T  # noqa: E402  (runs on import)

print("\n==== GLTF SOCKETS ====")
for aid in BAY_ASSETS:
    if T.only and aid not in T.only:
        continue
    path = os.path.join(T.outdir, aid + ".glb")
    if not os.path.exists(path):
        continue
    g = T.read_glb(path)
    for n in g.get("nodes", []):
        if not n.get("name", "").startswith("socket."):
            continue
        t = n.get("translation", [0, 0, 0])
        x, y, z, w = n.get("rotation", [0, 0, 0, 1])
        # the node's own +Z (Blender -Y, the socket's front) in glTF space
        fz = (2 * (x * z + w * y), 2 * (y * z - w * x), 1 - 2 * (x * x + y * y))
        yaw = math.atan2(fz[0], fz[2])
        print(f"  {aid:15s} {n['name']:14s} at ({t[0]:+.2f}, {t[1]:+.2f}, {t[2]:+.2f})  yaw {yaw:+.4f}")
