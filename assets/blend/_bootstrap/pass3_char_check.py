# Verifies the characters changed by pass3_char_actions.py against untouched
# backups, then checks the new actions and a glTF export. Read-only: never
# saves a .blend; the test .glb goes to $PASS3_TMP.
#
#   Blender -b --python pass3_char_check.py -- <backup_dir> axolotl [toad ...]
#
# Identical to the backup (exact comparison): vertex count, vertex positions,
# polygons, vertex-group weights, bone names / parents / rest matrices / head /
# tail / flags, material list and Principled values, every key of Idle and
# Walk (co, handles, types, interpolation, modifiers, frame range, slots) and
# their NLA tracks.
# New actions: Sit / Eat / Work present, stored like Idle and Walk, loops
# closed, Sit and Eat staying above z = -0.55 (Blender's own deform).
# Export: exactly the five animations, one skin.

import hashlib
import json
import os
import struct
import sys

import bpy
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pass3_char_lib as PL  # noqa: E402

TMP = os.environ.get("PASS3_TMP", "/tmp/trashport_pass3")
os.makedirs(TMP, exist_ok=True)
NEW = ("Sit", "Eat", "Work")
EXPECTED = ["Idle", "Walk", "Sit", "Eat", "Work"]


def r6(x):
    return round(float(x), 6)


def snapshot():
    """Everything that must not change, as plain data."""
    arm, mesh = PL.find_rig()
    me = mesh.data
    snap = {}
    co = np.empty(len(me.vertices) * 3)
    me.vertices.foreach_get("co", co)
    snap["vert_count"] = len(me.vertices)
    snap["verts_sha"] = hashlib.sha1(co.tobytes()).hexdigest()
    snap["polys"] = hashlib.sha1(np.array([v for p in me.polygons for v in p.vertices]).tobytes()).hexdigest()
    snap["poly_mat"] = hashlib.sha1(np.array([p.material_index for p in me.polygons]).tobytes()).hexdigest()
    w = []
    for v in me.vertices:
        w.append(tuple((g.group, r6(g.weight)) for g in v.groups))
    snap["weights"] = hashlib.sha1(repr(w).encode()).hexdigest()
    snap["vgroups"] = [g.name for g in mesh.vertex_groups]
    snap["modifiers"] = [(m.name, m.type, getattr(m, "object", None) and m.object.name) for m in mesh.modifiers]
    snap["object_mats"] = {o.name: [tuple(r6(x) for x in row) for row in o.matrix_world] for o in (arm, mesh)}
    snap["bones"] = [(b.name, b.parent.name if b.parent else None, tuple(r6(x) for x in b.head_local),
                      tuple(r6(x) for x in b.tail_local),
                      tuple(tuple(r6(x) for x in row) for row in b.matrix_local),
                      b.use_deform, b.use_connect, b.inherit_scale, b.use_inherit_rotation)
                     for b in arm.data.bones]
    mats = []
    for s in mesh.material_slots:
        m = s.material
        vals = []
        for n in m.node_tree.nodes:
            for i in n.inputs:
                if hasattr(i, "default_value"):
                    dv = i.default_value
                    try:
                        dv = tuple(r6(x) for x in dv)
                    except TypeError:
                        dv = r6(dv) if isinstance(dv, float) else dv
                    vals.append((n.name, i.identifier, dv))
        mats.append((m.name, m.blend_method if hasattr(m, "blend_method") else None, m.use_backface_culling,
                     tuple(r6(x) for x in m.diffuse_color), vals))
    snap["materials"] = mats
    snap["material_names"] = sorted(m.name for m in bpy.data.materials)
    acts = {}
    for name in PL.ORIGINAL_ACTIONS:
        a = bpy.data.actions[name]
        fcs = []
        for fc in PL.channelbag_fcurves(a):
            keys = [(tuple(r6(x) for x in k.co), tuple(r6(x) for x in k.handle_left),
                     tuple(r6(x) for x in k.handle_right), k.interpolation, k.handle_left_type,
                     k.handle_right_type, k.easing) for k in fc.keyframe_points]
            fcs.append((fc.data_path, fc.array_index, fc.group.name if fc.group else None, keys,
                        [m.type for m in fc.modifiers], fc.extrapolation))
        acts[name] = dict(fcurves=fcs, range=tuple(a.frame_range), manual=a.use_frame_range,
                          cyclic=a.use_cyclic, fake=a.use_fake_user,
                          slots=[(s.identifier, s.target_id_type) for s in a.slots],
                          layers=[(l.name, [(st.type, len(st.channelbags)) for st in l.strips]) for l in a.layers])
    snap["actions"] = acts
    ad = arm.animation_data
    snap["orig_tracks"] = [(t.name, t.mute, t.is_solo, [(s.name, s.action.name, s.frame_start, s.frame_end,
                                                         s.action_slot.identifier, s.mute) for s in t.strips])
                           for t in ad.nla_tracks if t.name in PL.ORIGINAL_ACTIONS]
    sc = bpy.context.scene
    snap["scene"] = (sc.render.fps, sc.frame_start, sc.frame_end, sorted(c.name for c in bpy.data.collections),
                     sorted(o.name for o in bpy.data.objects))
    return snap


def diff(a, b, path=""):
    out = []
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b), key=str):
            if k not in a or k not in b:
                out.append(f"{path}/{k}: only in {'new' if k in b else 'backup'}")
            else:
                out += diff(a[k], b[k], f"{path}/{k}")
    elif a != b:
        out.append(f"{path}: differs")
    return out


def glb_json(path):
    data = open(path, "rb").read()
    ln, typ = struct.unpack("<II", data[12:20])
    return json.loads(data[20:20 + ln])


def check_new(arm, mesh):
    rep = {}
    problems = []
    ad = arm.animation_data
    if ad.action is not None:
        problems.append(f"rig has an active action {ad.action.name}")
    tracks = {t.name: t for t in ad.nla_tracks}
    for name, frames in (("Sit", 48), ("Eat", 36), ("Work", 28)):
        a = bpy.data.actions.get(name)
        if a is None:
            problems.append(f"missing {name}")
            continue
        fcs = PL.channelbag_fcurves(a)
        worst = max(abs(fc.evaluate(a.frame_start) - fc.evaluate(a.frame_end)) for fc in fcs)
        no_cyc = [fc.data_path for fc in fcs if [m.type for m in fc.modifiers] != ["CYCLES"]]
        tr = tracks.get(name)
        ok_track = (tr is not None and tr.mute and len(tr.strips) == 1 and tr.strips[0].action == a
                    and tr.strips[0].action_slot == a.slots[0])
        info = dict(frames=tuple(a.frame_range), seconds=round((a.frame_end - a.frame_start) / 24, 3),
                    fcurves=len(fcs), slots=len(a.slots), fake=a.use_fake_user, manual=a.use_frame_range,
                    loop_mismatch=round(worst, 7), track_ok=ok_track, layers=len(a.layers))
        if worst > 1e-5 or no_cyc or not ok_track or len(a.slots) != 1 or not a.use_fake_user \
                or not a.use_frame_range or a.frame_end - a.frame_start != frames:
            problems.append(f"{name} storage {info} no_cycles={no_cyc[:3]}")
        # Blender's own deform: lowest point over the loop
        ad.action = a
        ad.action_slot = a.slots[0]
        dg = bpy.context.evaluated_depsgraph_get()
        lo = 9.0
        for f in range(int(a.frame_start), int(a.frame_end) + 1):
            bpy.context.scene.frame_set(f)
            ev = mesh.evaluated_get(dg)
            m = ev.to_mesh()
            z = np.empty(len(m.vertices) * 3)
            m.vertices.foreach_get("co", z)
            lo = min(lo, z[2::3].min())
            ev.to_mesh_clear()
        info["min_z"] = round(float(lo), 3)
        if name in ("Sit", "Eat") and lo < -0.55:
            problems.append(f"{name} dips to {lo:.3f}")
        ad.action = None
        rep[name] = info
    for pb in arm.pose.bones:
        pb.location = (0, 0, 0)
        pb.rotation_euler = (0, 0, 0)
        pb.scale = (1, 1, 1)
    bpy.context.scene.frame_set(1)
    return rep, problems


def export_check(cid):
    """Export Export/ the way tools/assetpipe/blender/export.py does."""
    out = os.path.join(TMP, f"check_{cid}.glb")
    bpy.ops.export_scene.gltf(
        filepath=out, check_existing=False, export_format="GLB", collection="Export",
        use_selection=False, use_visible=False, use_renderable=False, use_active_collection=False,
        export_cameras=False, export_lights=False, export_yup=True, export_apply=True,
        export_animations=True, export_animation_mode="ACTIONS", export_merge_animation="ACTION",
        export_anim_slide_to_zero=True, export_force_sampling=True, export_skins=True,
        export_anim_single_armature=True, export_reset_pose_bones=True,
        export_rest_position_armature=True, will_save_settings=False)
    js = glb_json(out)
    anims = []
    for an in js.get("animations", []):
        paths = {}
        for ch in an["channels"]:
            paths.setdefault(ch["target"]["path"], set()).add(ch["target"]["node"])
        anims.append((an["name"], {k: len(v) for k, v in paths.items()}))
    return dict(animations=[a[0] for a in anims], channels=anims[0][1] if anims else {},
                skins=len(js.get("skins", [])), joints=len(js["skins"][0]["joints"]) if js.get("skins") else 0)


def main():
    argv = sys.argv[sys.argv.index("--") + 1:]
    backup_dir, ids = argv[0], argv[1:]
    allok = True
    for cid in ids:
        bpy.ops.wm.open_mainfile(filepath=os.path.join(backup_dir, cid + ".blend"))
        old = snapshot()
        bpy.ops.wm.open_mainfile(filepath=os.path.join(PL.CHAR_DIR, cid + ".blend"))
        new = snapshot()
        # the scene object/collection list is the same; actions added are expected
        d = diff(old, new)
        arm, mesh = PL.find_rig()
        rep, problems = check_new(arm, mesh)
        exp = export_check(cid)
        if exp["animations"] != EXPECTED and sorted(exp["animations"]) != sorted(EXPECTED):
            problems.append(f"glTF animations {exp['animations']}")
        if exp["skins"] != 1:
            problems.append(f"glTF skins {exp['skins']}")
        print("IDENTICAL", cid, "yes" if not d else d)
        print("NEWACTIONS", cid, json.dumps(rep))
        print("EXPORT", cid, json.dumps(exp))
        print("PROBLEMS", cid, problems or "none")
        allok &= not d and not problems
    print("ALLOK", allok)


if __name__ == "__main__":
    main()
