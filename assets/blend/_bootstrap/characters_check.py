# Mechanical check + glTF export test for character .blend files.
# Read-only with respect to the .blend files (never saves them). The test .glb
# is written to a temp directory outside the repo (CHAR_TMP or /tmp).
#
#   Blender -b --python characters_check.py -- axolotl toad bruiser octopod

import json
import math
import os
import struct
import sys

import bpy

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import characters_lib as L  # noqa: E402

TMP = os.environ.get("CHAR_TMP", "/tmp")
TRI_BUDGET = 8000


def is_identity(m, eps=1e-5):
    for i in range(4):
        for j in range(4):
            if abs(m[i][j] - (1.0 if i == j else 0.0)) > eps:
                return False
    return True


def glb_read(path):
    data = open(path, "rb").read()
    off = 12
    js, binc = None, None
    while off < len(data):
        ln, typ = struct.unpack("<II", data[off:off + 8])
        chunk = data[off + 8:off + 8 + ln]
        if typ == 0x4E4F534A:
            js = json.loads(chunk)
        elif typ == 0x004E4942:
            binc = chunk
        off += 8 + ln
    return js, binc


def accessor_floats(js, binc, idx):
    acc = js["accessors"][idx]
    bv = js["bufferViews"][acc["bufferView"]]
    ncomp = {"SCALAR": 1, "VEC2": 2, "VEC3": 3, "VEC4": 4}[acc["type"]]
    assert acc["componentType"] == 5126
    start = bv.get("byteOffset", 0) + acc.get("byteOffset", 0)
    stride = bv.get("byteStride", 4 * ncomp)
    out = []
    for i in range(acc["count"]):
        o = start + i * stride
        out.append(struct.unpack("<" + "f" * ncomp, binc[o:o + 4 * ncomp]))
    return out


def check(cid):
    path = os.path.join(L.CHAR_DIR, cid + ".blend")
    bpy.ops.wm.open_mainfile(filepath=path)
    rep = {"id": cid}
    problems = []
    exp = bpy.data.collections.get("Export")
    rep["export_collection"] = exp is not None
    rep["preview_collection"] = bpy.data.collections.get("Preview") is not None
    if not exp:
        problems.append("no Export collection")
        return rep, problems
    objs = list(exp.all_objects)
    rep["export_objects"] = sorted(f"{o.name}:{o.type}" for o in objs)
    arms = [o for o in objs if o.type == "ARMATURE"]
    meshes = [o for o in objs if o.type == "MESH"]
    if len(arms) != 1:
        problems.append(f"expected 1 armature, got {len(arms)}")
    arm = arms[0]
    for o in objs:
        if not is_identity(o.matrix_world):
            problems.append(f"{o.name} transform not applied/identity")
        if tuple(o.scale) != (1.0, 1.0, 1.0) or any(abs(a) > 1e-6 for a in o.rotation_euler):
            problems.append(f"{o.name} has unapplied rot/scale")
    # geometry at rest
    tris = 0
    zs, xs, ys = [], [], []
    for m in meshes:
        for p in m.data.polygons:
            tris += len(p.vertices) - 2
        for v in m.data.vertices:
            co = m.matrix_world @ v.co
            xs.append(co.x)
            ys.append(co.y)
            zs.append(co.z)
        # weights
        names = {g.index: g.name for g in m.vertex_groups}
        bad = 0
        for v in m.data.vertices:
            s = sum(g.weight for g in v.groups)
            if abs(s - 1.0) > 1e-3:
                bad += 1
        if bad:
            problems.append(f"{bad} vertices with weights not summing to 1")
        missing = [n for n in names.values() if n not in arm.data.bones]
        if missing:
            problems.append(f"vertex groups without bones: {missing}")
        if not any(md.type == "ARMATURE" and md.object == arm for md in m.modifiers):
            problems.append(f"{m.name} lacks armature modifier")
        if m.parent != arm:
            problems.append(f"{m.name} not parented to rig")
        if not all(p.use_smooth for p in m.data.polygons):
            problems.append(f"{m.name} not fully smooth shaded")
        # every part must be a closed shell with consistent winding (materials
        # are single-sided, so a flipped or open face would show as a hole)
        import bmesh
        bm = bmesh.new()
        bm.from_mesh(m.data)
        open_e = sum(1 for e in bm.edges if len(e.link_faces) != 2)
        flipped = sum(1 for e in bm.edges if len(e.link_faces) == 2 and not e.is_contiguous)
        bm.free()
        rep["open_edges"] = open_e
        rep["inconsistent_edges"] = flipped
        if open_e or flipped:
            problems.append(f"{m.name}: {open_e} open edges, {flipped} inconsistently wound edges")
    rep["tris"] = tris
    rep["height"] = round(max(zs), 3)
    rep["min_z"] = round(min(zs), 4)
    rep["extent_x"] = (round(min(xs), 3), round(max(xs), 3))
    rep["extent_y"] = (round(min(ys), 3), round(max(ys), 3))
    rep["bones"] = len(arm.data.bones)
    rep["meshes"] = len(meshes)
    if tris > TRI_BUDGET:
        problems.append(f"tris {tris} > {TRI_BUDGET}")
    if abs(min(zs)) > 0.005:
        problems.append(f"min z {min(zs):.4f} not on floor")
    # materials
    mats = set()
    for m in meshes:
        for s in m.material_slots:
            if s.material:
                mats.add(s.material)
    for mt in mats:
        kinds = {n.type for n in mt.node_tree.nodes}
        if kinds - {"BSDF_PRINCIPLED", "OUTPUT_MATERIAL"}:
            problems.append(f"material {mt.name} has extra nodes {kinds}")
    rep["materials"] = len(mats)
    # orphans
    orphans = []
    for coll_name in ("materials", "meshes", "armatures", "actions", "images", "textures", "node_groups",
                      "cameras", "lights", "objects", "worlds"):
        for idb in getattr(bpy.data, coll_name):
            if idb.users == 0:
                orphans.append(f"{coll_name}:{idb.name}")
    rep["orphans"] = orphans
    if orphans:
        problems.append(f"orphans: {orphans}")
    # actions
    acts = {}
    for name in ("Idle", "Walk"):
        a = bpy.data.actions.get(name)
        if not a:
            problems.append(f"missing action {name}")
            continue
        fcs = []
        for layer in a.layers:
            for strip in layer.strips:
                for cb in strip.channelbags:
                    fcs += list(cb.fcurves)
        worst = 0.0
        for fc in fcs:
            worst = max(worst, abs(fc.evaluate(a.frame_start) - fc.evaluate(a.frame_end)))
        bones_animated = {fc.data_path.split('"')[1] for fc in fcs if fc.data_path.startswith("pose.bones")}
        acts[name] = {
            "frames": (a.frame_start, a.frame_end),
            "seconds": round((a.frame_end - a.frame_start) / bpy.context.scene.render.fps, 3),
            "fcurves": len(fcs),
            "bones": len(bones_animated),
            "loop_mismatch": round(worst, 7),
            "fake_user": a.use_fake_user,
            "slots": [s.identifier for s in a.slots],
        }
        if worst > 1e-4:
            problems.append(f"{name} first/last frame mismatch {worst}")
        if not a.use_fake_user:
            problems.append(f"{name} has no fake user")
    rep["actions"] = acts
    ad = arm.animation_data
    rep["nla_tracks"] = [(t.name, [s.action.name for s in t.strips], t.mute) for t in ad.nla_tracks] if ad else []
    rep["active_action"] = ad.action.name if ad and ad.action else None
    # deformed floor contact during Walk / Idle
    dg = bpy.context.evaluated_depsgraph_get()
    for name in ("Idle", "Walk"):
        a = bpy.data.actions[name]
        ad.action = a
        ad.action_slot = a.slots[0]
        lo, hi = 9.0, -9.0
        maxr = 0.0
        f = int(a.frame_start)
        while f <= a.frame_end:
            bpy.context.scene.frame_set(f)
            ev = meshes[0].evaluated_get(dg)
            me = ev.to_mesh()
            mz = min(v.co.z for v in me.vertices)
            lo, hi = min(lo, mz), max(hi, mz)
            maxr = max(maxr, max(math.hypot(v.co.x, v.co.y) for v in me.vertices))
            ev.to_mesh_clear()
            f += 2
        rep["actions"][name]["min_z_range"] = (round(lo, 3), round(hi, 3))
        rep["actions"][name]["max_radius"] = round(maxr, 3)
    ad.action = None
    bpy.context.scene.frame_set(1)
    # glTF export of the Export collection only
    lc = bpy.context.view_layer.layer_collection.children["Export"]
    bpy.context.view_layer.active_layer_collection = lc
    out = os.path.join(TMP, f"check_{cid}.glb")
    bpy.ops.export_scene.gltf(filepath=out, export_format="GLB", use_active_collection=True,
                              use_active_collection_with_nested=True, export_yup=True,
                              export_animations=True)
    js, binc = glb_read(out)
    g = {
        "nodes": len(js.get("nodes", [])),
        "meshes": len(js.get("meshes", [])),
        "skins": len(js.get("skins", [])),
        "joints": len(js["skins"][0]["joints"]) if js.get("skins") else 0,
        "materials": len(js.get("materials", [])),
        "animations": [],
    }
    for an in js.get("animations", []):
        moving = set()
        for ch in an["channels"]:
            smp = an["samplers"][ch["sampler"]]
            vals = accessor_floats(js, binc, smp["output"])
            if any(max(abs(a - b) for a, b in zip(v, vals[0])) > 1e-4 for v in vals):
                moving.add(ch["target"]["node"])
            times = accessor_floats(js, binc, smp["input"])
        g["animations"].append({"name": an["name"], "channels": len(an["channels"]),
                                "joints_moving": len(moving), "duration": round(times[-1][0] - times[0][0], 3)})
    rep["gltf"] = g
    names = [a["name"] for a in g["animations"]]
    if names != ["Idle", "Walk"] and sorted(names) != ["Idle", "Walk"]:
        problems.append(f"glTF animations {names}")
    if g["skins"] < 1:
        problems.append("glTF has no skin")
    for a in g["animations"]:
        if a["joints_moving"] < 2:
            problems.append(f"glTF anim {a['name']} moves {a['joints_moving']} joints")
    return rep, problems


if __name__ == "__main__":
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    for cid in argv:
        rep, problems = check(cid)
        print("CHECK", json.dumps(rep))
        print("PROBLEMS", cid, problems if problems else "none")
