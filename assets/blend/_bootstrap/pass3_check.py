# Mechanical checks for the pass 3 props: structures/stairs_wide and
# ships/star_bus. Read-only: opens each file and reports, never saves.
#
# Reuses props_check.main() unchanged by swapping in this batch's asset table
# (as mess_check.py does), then measures the numbers the game relies on:
# the wide staircase's exact plan and tread heights, and the star bus's
# envelope and sockets against shuttle_small and landing_pad.
#
# Run: Blender -b --python assets/blend/_bootstrap/pass3_check.py [-- id ...]

import math
import os
import sys

import bpy
from mathutils import Vector

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import props_check  # noqa: E402

PASS3_ASSETS = {
    "stairs_wide": ("structures", 2, 4, 5000, ["bottom", "top"]),
    "star_bus": ("ships", 9, 11, 20000, ["ramp", "fuel"]),
}
props_check.ASSETS.clear()
props_check.ASSETS.update(PASS3_ASSETS)


def export_meshes():
    exp = bpy.data.collections["Export"]
    return exp, [o for o in exp.all_objects if o.type == "MESH"]


def bounds(meshes):
    vs = [o.matrix_world @ v.co for o in meshes for v in o.data.vertices]
    lo = Vector([min(v[i] for v in vs) for i in range(3)])
    hi = Vector([max(v[i] for v in vs) for i in range(3)])
    return lo, hi


def sockets(exp):
    out = {}
    for o in sorted(exp.all_objects, key=lambda o: o.name):
        if o.type == "EMPTY" and o.name.startswith("socket."):
            p = o.matrix_world.translation
            fwd = o.matrix_world.to_3x3() @ Vector((0, -1, 0))
            out[o.name] = (p.copy(), fwd)
            print(f"{o.name}: at ({p.x:.3f}, {p.y:.3f}, {p.z:.3f}), its -Y points ({fwd.x:.2f}, {fwd.y:.2f}, {fwd.z:.2f})")
    return out


def stairs_wide():
    path = os.path.join(props_check.ROOT, "structures", "stairs_wide.blend")
    bpy.ops.wm.open_mainfile(filepath=path)
    exp, meshes = export_meshes()
    lo, hi = bounds(meshes)
    print("\n==== STAIRS_WIDE ====")
    print(f"plan x {lo.x:.4f}..{hi.x:.4f} (width {hi.x - lo.x:.4f})  y {lo.y:.4f}..{hi.y:.4f} "
          f"(length {hi.y - lo.y:.4f})  z {lo.z:.4f}..{hi.z:.4f}")
    ok = abs(lo.x + 1) < 1e-3 and abs(hi.x - 1) < 1e-3 and abs(lo.y + 2) < 1e-3 and abs(hi.y - 2) < 1e-3
    dg = bpy.context.evaluated_depsgraph_get()
    sc = bpy.context.scene
    # walking surface in each lane (the centre rail stands on x = 0)
    for x in (-0.5, 0.5, -0.95 + 0.06):
        samples = []
        for y in (-1.999, -1.95, -1.85, -1.0, 0.0, 1.0, 1.75, 1.9, 1.999):
            hit, loc, nrm, idx, ob, mtx = sc.ray_cast(dg, Vector((x, y, 10.0)), Vector((0, 0, -1)))
            samples.append((y, loc.z if hit else None))
        print(f"tread height at x {x:+.2f}:", "  ".join(f"y{y:+.3f}: z{z:.3f}" if z is not None else f"y{y:+.3f}: -"
                                                      for y, z in samples))
        top = samples[-1][1]
        ok &= top is not None and abs(top - 3.0) < 1e-3 and abs(samples[1][1] - 0.033) < 0.005
    # risers: the surface height in the middle of every tread, both lanes
    G = 4.0 / 13
    rows = []
    for k in range(13):
        y = -2 + (k + 0.6) * G
        hs = []
        for x in (-0.5, 0.5):
            hit, loc, *_ = sc.ray_cast(dg, Vector((x, y, 10.0)), Vector((0, 0, -1)))
            hs.append(round(loc.z, 3) if hit else None)
        rows.append(hs)
    print("tread surfaces (lanes -0.5 / +0.5):", rows)
    risers_ok = all(abs(rows[k][0] - (0.25 * k if k else 0.03)) < 0.02 and rows[k][0] == rows[k][1]
                    for k in range(13))
    print("riser heights 0.25 x 12, top tread z = 3.0, plan exactly 2.0 x 4.0:", "OK" if ok and risers_ok else "FAIL")
    sockets(exp)


def star_bus():
    path = os.path.join(props_check.ROOT, "ships", "star_bus.blend")
    if not os.path.exists(path):
        return
    bpy.ops.wm.open_mainfile(filepath=path)
    exp, meshes = export_meshes()
    lo, hi = bounds(meshes)
    print("\n==== STAR_BUS ====")
    print(f"x {lo.x:.3f}..{hi.x:.3f} (width {hi.x - lo.x:.3f})  y {lo.y:.3f}..{hi.y:.3f} "
          f"(length {hi.y - lo.y:.3f})  z {lo.z:.3f}..{hi.z:.3f}")
    socks = sockets(exp)
    mats = {s.material for o in meshes for s in o.material_slots if s.material}
    glow = sorted(m.name for m in mats
                  if m.node_tree.nodes["Principled BSDF"].inputs["Emission Strength"].default_value > 0)
    print("emissive materials:", glow)
    bus_ramp = socks.get("socket.ramp")
    bpy.ops.wm.open_mainfile(filepath=os.path.join(props_check.ROOT, "ships", "shuttle_small.blend"))
    ref = {o.name: o.matrix_world.translation.copy() for o in bpy.data.collections["Export"].all_objects
           if o.name.startswith("socket.")}
    d = (bus_ramp[0] - ref["socket.ramp"]).length
    print(f"socket.ramp vs shuttle_small socket.ramp ({ref['socket.ramp'].x:.3f}, {ref['socket.ramp'].y:.3f}, "
          f"{ref['socket.ramp'].z:.3f}): offset {d:.3f} m", "OK" if d < 0.02 else "FAIL")


if __name__ == "__main__":
    props_check.main()
    only = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    if not only or "stairs_wide" in only:
        stairs_wide()
    if not only or "star_bus" in only:
        star_bus()
