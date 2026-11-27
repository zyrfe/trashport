# glTF export smoke test for the prop, structure and ship .blend files.
# Exports the `Export` collection of each file to a .glb in a temporary folder
# OUTSIDE the repo (never to assets/models), then parses the .glb and reports
# materials (base colour, emission, alpha mode), meshes, nodes and triangles.
# Read-only for the .blend files.
#
# Run: Blender -b --python assets/blend/_bootstrap/props_gltf_test.py -- OUTDIR [id ...]

import json
import os
import struct
import sys

import bpy

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)
sys.path.insert(0, HERE)
from props_check import ASSETS  # noqa: E402

args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
outdir = args[0] if args else "/tmp/trashport_gltf_test"
only = args[1:]
os.makedirs(outdir, exist_ok=True)


def read_glb(path):
    with open(path, "rb") as f:
        data = f.read()
    magic, ver, length = struct.unpack_from("<4sII", data, 0)
    assert magic == b"glTF", "not a glb"
    clen, ctype = struct.unpack_from("<I4s", data, 12)
    return json.loads(data[20:20 + clen])


report = []
for aid, (cat, *_rest) in ASSETS.items():
    if only and aid not in only:
        continue
    src = os.path.join(ROOT, cat, aid + ".blend")
    if not os.path.exists(src):
        continue
    bpy.ops.wm.open_mainfile(filepath=src)
    out = os.path.join(outdir, aid + ".glb")
    exp = bpy.data.collections["Export"]
    # Select exactly the Export collection's objects and export the selection.
    for ob in bpy.context.scene.objects:
        ob.select_set(ob.name in exp.all_objects)
    try:
        bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", use_selection=True,
                                  export_yup=True, export_apply=True, export_lights=False,
                                  export_cameras=False)
    except Exception as e:  # noqa: BLE001
        report.append(f"FAIL {aid}: export raised {e}")
        continue
    g = read_glb(out)
    mats = []
    for m in g.get("materials", []):
        pbr = m.get("pbrMetallicRoughness", {})
        bc = pbr.get("baseColorFactor", [1, 1, 1, 1])
        em = m.get("emissiveFactor")
        strength = m.get("extensions", {}).get("KHR_materials_emissive_strength", {}).get("emissiveStrength")
        s = f"{m['name']}(bc={','.join(f'{c:.2f}' for c in bc)}"
        if em and any(em):
            s += f" em={','.join(f'{c:.2f}' for c in em)}"
            if strength:
                s += f"x{strength:g}"
        if m.get("alphaMode"):
            s += f" {m['alphaMode']}"
        if "baseColorTexture" in pbr:
            s += " TEXTURE"
        s += ")"
        mats.append(s)
    nodes = [n.get("name") for n in g.get("nodes", [])]
    tris = 0
    for mesh in g.get("meshes", []):
        for prim in mesh["primitives"]:
            acc = g["accessors"][prim["indices"]]
            tris += acc["count"] // 3
    size = os.path.getsize(out)
    report.append(f"OK   {aid}: {size // 1024} KB, tris {tris}, nodes {nodes}\n       materials: {' '.join(mats)}")

print("\n==== GLTF ====")
print("\n".join(report))
