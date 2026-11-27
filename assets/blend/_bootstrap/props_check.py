# Mechanical checks for the prop, structure and ship .blend files.
# Read-only: opens each file and reports, never saves.
#
# Run: Blender -b --python assets/blend/_bootstrap/props_check.py [-- id ...]

import math
import os
import sys

import bpy
from mathutils import Vector

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)

# id: (category, footprint x, footprint y, triangle budget, required sockets)
ASSETS = {
    "drink_cabinet": ("props", 1, 1, 5000, ["use"]),
    "food_cabinet": ("props", 2, 1, 5000, ["use"]),
    "fuel_pump": ("props", 1, 1, 5000, ["use", "hose"]),
    "fuel_tank": ("props", 3, 2, 5000, []),
    "trash_bin": ("props", 1, 1, 5000, ["use"]),
    "pad_light": ("props", 1, 1, 5000, []),
    "bench": ("props", 2, 1, 5000, ["use"]),
    "landing_pad": ("structures", 12, 12, 5000, ["ship", "ramp", "fuel"]),
    "floor_tile": ("structures", 1, 1, 5000, []),
    "wall_panel": ("structures", 1, 0.2, 5000, []),
    "wall_post": ("structures", 0.25, 0.25, 5000, []),
    "door_frame": ("structures", 1, 0.2, 5000, []),
    "shuttle_small": ("ships", 7, 11, 20000, ["ramp", "fuel"]),
    "hauler_medium": ("ships", 9, 11, 20000, ["ramp", "fuel"]),
}


def main():
    only = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    EPS = 1e-3
    rows = []
    all_ok = True

    for aid, (cat, fx, fy, budget, socks) in ASSETS.items():
        if only and aid not in only:
            continue
        path = os.path.join(ROOT, cat, aid + ".blend")
        if not os.path.exists(path):
            rows.append((aid, "MISSING", ""))
            continue
        bpy.ops.wm.open_mainfile(filepath=path)
        problems = []
        exp = bpy.data.collections.get("Export")
        if exp is None or not exp.all_objects:
            problems.append("no/empty Export collection")
            rows.append((aid, "FAIL", "; ".join(problems)))
            all_ok = False
            continue
        if bpy.data.collections.get("Preview") is None:
            problems.append("no Preview collection")
        for ob in bpy.context.scene.collection.objects:
            problems.append(f"loose object {ob.name} outside collections")
        meshes = [o for o in exp.all_objects if o.type == "MESH"]
        lo = Vector((1e9, 1e9, 1e9))
        hi = Vector((-1e9, -1e9, -1e9))
        tris = 0
        for ob in meshes:
            r = ob.rotation_euler
            s = ob.scale
            if max(abs(r.x), abs(r.y), abs(r.z)) > 1e-5:
                problems.append(f"{ob.name} rotation not applied")
            if max(abs(s.x - 1), abs(s.y - 1), abs(s.z - 1)) > 1e-5:
                problems.append(f"{ob.name} scale not applied")
            if ob.modifiers:
                problems.append(f"{ob.name} has unapplied modifiers")
            for v in ob.data.vertices:
                w = ob.matrix_world @ v.co
                lo = Vector(map(min, lo, w))
                hi = Vector(map(max, hi, w))
            ob.data.calc_loop_triangles()
            tris += len(ob.data.loop_triangles)
            for slot in ob.material_slots:
                m = slot.material
                if m is None:
                    problems.append(f"{ob.name} empty material slot")
                    continue
                kinds = {n.bl_idname for n in m.node_tree.nodes}
                bad = kinds - {"ShaderNodeBsdfPrincipled", "ShaderNodeOutputMaterial"}
                if bad:
                    problems.append(f"material {m.name} has nodes {sorted(bad)}")
        if hi.x > fx / 2 + EPS or lo.x < -fx / 2 - EPS or hi.y > fy / 2 + EPS or lo.y < -fy / 2 - EPS:
            problems.append(f"outside footprint: x {lo.x:.3f}..{hi.x:.3f} y {lo.y:.3f}..{hi.y:.3f}")
        if abs(lo.z) > 0.01:
            problems.append(f"min z {lo.z:.3f}")
        if tris > budget:
            problems.append(f"tris {tris} > {budget}")
        names = {o.name for o in exp.all_objects if o.type == "EMPTY"}
        for s in socks:
            if "socket." + s not in names:
                problems.append(f"missing socket.{s}")
        socket_info = []
        for o in sorted(exp.all_objects, key=lambda o: o.name):
            if o.type == "EMPTY" and o.name.startswith("socket."):
                p = o.matrix_world.translation
                socket_info.append(f"{o.name}@({p.x:.2f},{p.y:.2f},{p.z:.2f}) rz={math.degrees(o.matrix_world.to_euler().z):.0f}")
        used = set()
        for ob in bpy.data.objects:
            if ob.type == "MESH":
                for sl in ob.material_slots:
                    used.add(sl.material)
        unused = [m.name for m in bpy.data.materials if m not in used]
        if unused:
            problems.append(f"unused materials {unused}")
        imgs = [i.name for i in bpy.data.images if i.type != "RENDER_RESULT"]
        if imgs:
            problems.append(f"images present {imgs}")
        orphan_meshes = [m.name for m in bpy.data.meshes if m.users == 0]
        if orphan_meshes:
            problems.append(f"orphan meshes {orphan_meshes}")
        mats = len({sl.material for ob in meshes for sl in ob.material_slots})
        info = (f"tris {tris}/{budget}  size {hi.x - lo.x:.2f}x{hi.y - lo.y:.2f}x{hi.z:.2f} "
                f"(fp {fx}x{fy})  z {lo.z:.3f}..{hi.z:.2f}  meshes {len(meshes)}  mats {mats}  "
                + " ".join(socket_info))
        status = "OK" if not problems else "FAIL"
        if problems:
            all_ok = False
        rows.append((aid, status, info + ("  PROBLEMS: " + "; ".join(problems) if problems else "")))

    print("\n==== CHECK ====")
    for aid, st, info in rows:
        print(f"{st:7s} {aid:15s} {info}")
    print("ALL OK" if all_ok else "SOME FAILED")


if __name__ == "__main__":
    main()
