# Mechanical checks for the "mess" batch .blend files (and the stairs' exact
# geometry). Read-only: opens each file and reports, never saves.
#
# Reuses props_check.main() unchanged by swapping in this batch's asset table,
# then measures the stairs against the numbers the game code relies on.
#
# Run: Blender -b --python assets/blend/_bootstrap/mess_check.py [-- id ...]

import math
import os
import sys

import bpy
from mathutils import Vector

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import props_check  # noqa: E402

# id: (category, footprint x, footprint y, triangle budget, required sockets)
MESS_ASSETS = {
    "stairs": ("structures", 1, 4, 5000, ["bottom", "top"]),
    "research_bench": ("props", 2, 1, 5000, ["use"]),
    "neon_sign": ("props", 1, 1, 5000, []),
    "staff_locker": ("props", 1, 1, 5000, ["use"]),
    "pest_trap": ("props", 1, 1, 5000, []),
    "pest_nest": ("props", 1, 1, 5000, []),
    "litter_a": ("props", 1, 1, 400, []),
    "litter_b": ("props", 1, 1, 400, []),
    "litter_c": ("props", 1, 1, 400, []),
    "toolbox_cart": ("props", 1, 1, 5000, ["use"]),
    "mop_bucket": ("props", 1, 1, 5000, []),
    "wet_floor_sign": ("props", 1, 1, 5000, []),
    "janitor_cap": ("props", 1, 1, 5000, []),
    "tech_hardhat": ("props", 1, 1, 5000, []),
}

props_check.ASSETS.clear()
props_check.ASSETS.update(MESS_ASSETS)


def stairs_geometry():
    path = os.path.join(props_check.ROOT, "structures", "stairs.blend")
    if not os.path.exists(path):
        return
    bpy.ops.wm.open_mainfile(filepath=path)
    exp = bpy.data.collections["Export"]
    verts = []
    for ob in exp.all_objects:
        if ob.type == "MESH":
            verts += [ob.matrix_world @ v.co for v in ob.data.vertices]
    lo = Vector([min(v[i] for v in verts) for i in range(3)])
    hi = Vector([max(v[i] for v in verts) for i in range(3)])
    print("\n==== STAIRS ====")
    print(f"plan x {lo.x:.4f}..{hi.x:.4f} (width {hi.x - lo.x:.4f})  y {lo.y:.4f}..{hi.y:.4f} "
          f"(length {hi.y - lo.y:.4f})  z {lo.z:.4f}..{hi.z:.4f}")
    # walking surface: cast rays down along the centre line
    dg = bpy.context.evaluated_depsgraph_get()
    sc = bpy.context.scene
    samples = []
    for y in (-1.999, -1.95, -1.85, -1.0, 0.0, 1.0, 1.75, 1.9, 1.999):
        hit, loc, nrm, idx, ob, mtx = sc.ray_cast(dg, Vector((0.0, y, 10.0)), Vector((0, 0, -1)))
        samples.append((y, loc.z if hit else None))
    print("tread height on the centre line:", "  ".join(f"y{y:+.3f}: z{z:.3f}" if z is not None else f"y{y:+.3f}: -"
                                                        for y, z in samples))
    for o in sorted(exp.all_objects, key=lambda o: o.name):
        if o.type == "EMPTY":
            p = o.matrix_world.translation
            fwd = o.matrix_world.to_3x3() @ Vector((0, -1, 0))
            print(f"{o.name}: at ({p.x:.3f}, {p.y:.3f}, {p.z:.3f}), its -Y points ({fwd.x:.2f}, {fwd.y:.2f}, {fwd.z:.2f})")


if __name__ == "__main__":
    props_check.main()
    only = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    if not only or "stairs" in only:
        stairs_geometry()
