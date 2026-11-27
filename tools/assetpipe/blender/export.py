"""Trashport asset export. Runs inside Blender, launched by the assetpipe crate:

    blender -b -X -Y --python export.py -- <jobs.json>

`jobs.json` is {"protocol": 1, "jobs": [job, ...]} where each job is

    {"blend": ..., "category": ..., "id": ..., "glb": ..., "result": ..., "icon": null | ...}

For every job this opens the .blend (it never saves it), validates it against
the asset contract in CLAUDE.md, exports the `Export` collection to `glb`,
optionally renders an icon, and writes `result` as JSON. Jobs run in order and
each result is written before the next job starts, so the caller can tell which
job was running if Blender dies.

Coordinates in the result are Blender world space (Z up, front faces -Y). The
Rust side converts them to Bevy space and writes the sidecar, so the axis
conversion lives in one tested place.
"""

import json
import math
import os
import re
import struct
import sys
import traceback

import bpy

PROTOCOL = 1
EXPORT_COLLECTION = "Export"
SOCKET_PREFIX = "socket."

# Object types the glTF exporter turns into meshes.
GEOMETRY_TYPES = {"MESH", "CURVE", "SURFACE", "FONT", "META"}
# Object types that never belong in a game model.
SKIPPED_TYPES = {"CAMERA", "LIGHT", "LIGHT_PROBE", "SPEAKER"}

# Shader nodes the glTF exporter understands when they feed a Principled BSDF:
# image textures and the plumbing around them.
ALLOWED_MATERIAL_NODES = {
    "TEX_IMAGE",
    "NORMAL_MAP",
    "SEPARATE_COLOR",
    "UVMAP",
    "TEX_COORD",
    "MAPPING",
    "REROUTE",
    "VERTEX_COLOR",
}


def log(message):
    print(f"[assetpipe] {message}", flush=True)


def write_json(path, data):
    tmp = path + ".tmp"
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(data, f, indent=1)
    os.replace(tmp, path)


def first_line(err):
    text = str(err).strip()
    lines = [line for line in text.splitlines() if line.strip()]
    if not lines:
        return type(err).__name__
    # Operator errors put the useful bit last ("Error: ...").
    for line in reversed(lines):
        if line.startswith("Error:"):
            return line[len("Error:"):].strip()
    return lines[-1].strip()


def fmt_vec(values, digits=3):
    return "(" + ", ".join(f"{v:.{digits}f}" for v in values) + ")"


# --------------------------------------------------------------------------
# Scene setup


def find_export_collection():
    coll = bpy.data.collections.get((EXPORT_COLLECTION, None))
    if coll is not None:
        return coll, None
    if any(c.name == EXPORT_COLLECTION for c in bpy.data.collections):
        return None, "the `Export` collection is linked from another file; it must be local to this .blend"
    near = [c.name for c in bpy.data.collections if c.name.strip().lower() == "export"]
    if near:
        return None, f"no `Export` collection (found {near[0]!r}; the name must be exactly `Export`)"
    return None, "no `Export` collection (only objects in a collection named `Export` are exported)"


def find_layer_collection(layer_coll, coll):
    if layer_coll.collection == coll:
        return layer_coll
    for child in layer_coll.children:
        found = find_layer_collection(child, coll)
        if found is not None:
            return found
    return None


def activate_scene_with(coll):
    """Make the scene that contains `coll` the active one. Returns it, or None."""
    current = bpy.context.scene
    scenes = [current] + [s for s in bpy.data.scenes if s != current]
    for scene in scenes:
        if scene.collection == coll or coll in scene.collection.children_recursive:
            window = bpy.context.window
            if window is not None and window.scene != scene:
                window.scene = scene
            return scene
    return None


def ensure_object_mode():
    obj = bpy.context.view_layer.objects.active
    if obj is not None and obj.mode != "OBJECT":
        try:
            bpy.ops.object.mode_set(mode="OBJECT")
        except RuntimeError:
            pass


# --------------------------------------------------------------------------
# Validation


def is_animated(obj, animated):
    if obj in animated:
        return True
    ad = obj.animation_data
    return ad is not None and (ad.action is not None or len(ad.nla_tracks) > 0 or len(ad.drivers) > 0)


def check_transforms(objs, animated, warn):
    for obj in objs:
        if obj.type != "MESH" or is_animated(obj, animated):
            continue
        _loc, rot, scale = obj.matrix_basis.decompose()
        if any(abs(s - 1.0) > 1e-4 for s in scale):
            hint = " (negative scale flips normals)" if any(s < 0 for s in scale) else ""
            warn(f"mesh '{obj.name}' has unapplied scale {fmt_vec(scale)}{hint}; apply it with Ctrl+A > Scale")
        angle = 2.0 * math.acos(min(1.0, abs(rot.w)))
        if angle > 1e-4:
            degrees = [math.degrees(a) for a in obj.matrix_basis.to_euler()]
            warn(f"mesh '{obj.name}' has unapplied rotation {fmt_vec(degrees, 1)} degrees; apply it with Ctrl+A > Rotation")


def upstream(node):
    for socket in node.inputs:
        for link in socket.links:
            if link.is_valid and not link.is_muted:
                yield link.from_node


def skip_reroutes(node):
    seen = 0
    while node is not None and node.type == "REROUTE" and seen < 64:
        seen += 1
        links = [l for l in node.inputs[0].links if l.is_valid and not l.is_muted] if node.inputs else []
        node = links[0].from_node if links else None
    return node


def material_output(tree):
    outputs = [n for n in tree.nodes if n.type == "OUTPUT_MATERIAL"]
    for n in outputs:
        if n.is_active_output and n.target in {"ALL", "EEVEE"}:
            return n
    for n in outputs:
        if n.is_active_output:
            return n
    return outputs[0] if outputs else None


def check_material(mat, warn, images):
    tree = mat.node_tree
    if tree is None:
        return  # Plain material without nodes: exports its viewport colour.
    out = material_output(tree)
    if out is None:
        warn(f"material '{mat.name}' has no Material Output node")
        return
    surface = out.inputs.get("Surface")
    links = [l for l in surface.links if l.is_valid and not l.is_muted] if surface is not None else []
    shader = skip_reroutes(links[0].from_node) if links else None
    if shader is None:
        warn(f"material '{mat.name}' has nothing connected to its Material Output surface")
        return
    if shader.type != "BSDF_PRINCIPLED":
        warn(f"material '{mat.name}' uses {shader.bl_label} instead of Principled BSDF; it will not export as authored")
        return
    displacement = out.inputs.get("Displacement")
    if displacement is not None and displacement.is_linked:
        warn(f"material '{mat.name}' uses displacement, which glTF does not support")

    unsupported = set()
    stack = [shader]
    seen = {shader.name}
    while stack:
        node = stack.pop()
        for src in upstream(node):
            if src.name in seen:
                continue
            seen.add(src.name)
            if src.mute:
                unsupported.add(f"{src.bl_label} (muted)")
                continue
            if src.type not in ALLOWED_MATERIAL_NODES:
                unsupported.add(src.bl_label)
                continue
            if src.type == "TEX_IMAGE":
                if src.image is None:
                    warn(f"material '{mat.name}' has an Image Texture node with no image")
                else:
                    images.add(src.image)
            stack.append(src)
    if unsupported:
        names = ", ".join(sorted(unsupported))
        warn(
            f"material '{mat.name}' uses nodes that do not export to glTF ({names}); "
            "use plain Principled BSDF values or bake to an image texture"
        )


def check_materials(objs, warn):
    images = set()
    seen = set()
    for obj in objs:
        for slot in obj.material_slots:
            mat = slot.material
            if mat is None or mat.name in seen:
                continue
            seen.add(mat.name)
            check_material(mat, warn, images)
    return images


def collect_dependencies(images, warn):
    """Files outside the .blend that change what gets exported."""
    deps = set()
    for lib in bpy.data.libraries:
        path = os.path.normpath(bpy.path.abspath(lib.filepath, library=lib.parent))
        if lib.packed_file is not None:
            continue
        deps.add(path)
        if not os.path.exists(path):
            warn(f"linked library '{lib.filepath}' is missing")
    for img in sorted(images, key=lambda i: i.name):
        if img.packed_file is not None or len(img.packed_files) > 0:
            continue
        if img.source not in {"FILE", "TILED"}:
            continue
        raw = img.filepath_raw or img.filepath
        path = os.path.normpath(bpy.path.abspath(raw, library=img.library))
        if "<UDIM>" in path or "<UVTILE>" in path:
            warn(f"image '{img.name}' is a tiled (UDIM) texture, which glTF does not support")
            continue
        if os.path.exists(path):
            deps.add(path)
            warn(f"image '{img.name}' is not packed into the .blend (File > External Data > Pack Resources); read from {raw}")
        else:
            warn(f"image '{img.name}' is not packed and its file is missing ({raw}); it will not export")
    return sorted(deps)


def collect_sockets(scene, objs, export_set, warn):
    sockets = []
    for obj in objs:
        if not obj.name.startswith(SOCKET_PREFIX):
            continue
        name = obj.name[len(SOCKET_PREFIX):]
        if obj.type != "EMPTY":
            warn(f"'{obj.name}' is a {obj.type.lower()}, not an empty; sockets must be empties")
            continue
        if not name:
            warn(f"'{obj.name}' has no socket name after `socket.`")
            continue
        if re.search(r"\.\d{3}$", name):
            warn(f"socket '{obj.name}' has a Blender duplicate suffix; give it a real name")
        sockets.append(obj)
    for obj in scene.objects:
        if obj.name.startswith(SOCKET_PREFIX) and obj not in export_set:
            warn(f"'{obj.name}' is outside the `Export` collection and is ignored")
    return sockets


# --------------------------------------------------------------------------
# Actions
#
# In "ACTIONS" mode the glTF exporter writes one animation per action, but only
# for actions an object can reach: its active action, its NLA strips, and (for
# a lone armature) any armature action. An action an artist made in the Action
# Editor and then switched away from may be reachable from nothing, so before
# exporting we add a muted NLA track for every action that targets an object
# in `Export`. The file is never saved, so this only lives in memory.


def channelbag(action, slot):
    try:
        from bpy_extras.anim_utils import action_get_channelbag_for_slot
    except ImportError:
        return None
    try:
        return action_get_channelbag_for_slot(action, slot)
    except Exception:
        return None


def bone_names_in(action, slot):
    bag = channelbag(action, slot)
    names = set()
    if bag is None:
        return names
    for fc in bag.fcurves:
        m = re.match(r'pose\.bones\["((?:[^"\\]|\\.)*)"\]', fc.data_path)
        if m:
            names.add(m.group(1).replace('\\"', '"'))
    return names


def reachable(idblock, action, slot):
    ad = idblock.animation_data
    if ad is None:
        return False
    if ad.action == action and ad.action_slot == slot:
        return True
    for track in ad.nla_tracks:
        strips = [s for s in track.strips if s.action is not None and not s.mute]
        if len(strips) == 1 and strips[0].action == action and strips[0].action_slot == slot:
            return True
    return False


def attach(idblock, action, slot):
    ad = idblock.animation_data or idblock.animation_data_create()
    track = ad.nla_tracks.new()
    track.name = f"assetpipe {action.name}"
    start = int(math.floor(action.frame_range[0]))
    strip = track.strips.new(action.name, start, action)
    if strip.action_slot != slot:
        strip.action_slot = slot
    # Muted so it does not change the pose we measure; the exporter reads
    # strips regardless of the track's mute flag.
    track.mute = True


def attach_actions(objs, export_set, warn):
    """Returns (names of actions that should be exported, objects they animate)."""
    by_name = {o.name: o for o in objs}
    armatures = [o for o in objs if o.type == "ARMATURE"]
    keys = {}
    for o in objs:
        if o.type == "MESH" and o.data.shape_keys is not None:
            keys.setdefault(o.data.shape_keys, o)
    expected = set()
    animated = set()

    for action in bpy.data.actions:
        if len(action.slots) == 0:
            continue
        targets_something_else = False
        for slot in action.slots:
            users = list(slot.users())
            if slot.target_id_type == "OBJECT":
                in_export = [u for u in users if u in export_set]
                if in_export:
                    for u in in_export:
                        if not reachable(u, action, slot):
                            attach(u, action, slot)
                        animated.add(u)
                    expected.add(action.name)
                    continue
                if users:
                    targets_something_else = True
                    continue
                target = by_name.get(slot.identifier[2:])
                if target is None:
                    bones = bone_names_in(action, slot)
                    if bones:
                        fits = [a for a in armatures if bones & set(a.data.bones.keys())]
                        if len(fits) == 1:
                            target = fits[0]
                if target is None:
                    continue
                attach(target, action, slot)
                animated.add(target)
                expected.add(action.name)
            elif slot.target_id_type == "KEY":
                in_export = [keys[u] for u in users if u in keys]
                if not in_export and not users:
                    key = bpy.data.shape_keys.get(slot.identifier[2:])
                    if key in keys:
                        in_export = [keys[key]]
                        attach(key, action, slot)
                elif users and not in_export:
                    targets_something_else = True
                if in_export:
                    expected.add(action.name)
        if action.name not in expected and not targets_something_else:
            warn(f"action '{action.name}' does not target any object in `Export` and is not exported")
    return expected, animated


# --------------------------------------------------------------------------
# Measurement


def measure(objs, export_set, sockets, warn):
    """Triangles and bounds of the exported geometry (modifiers applied, rest
    pose), plus socket world matrices. All in Blender world space."""
    import numpy as np

    pose_state = []
    for obj in objs:
        if obj.type == "ARMATURE" and obj.data.pose_position != "REST":
            pose_state.append((obj.data, obj.data.pose_position))
            obj.data.pose_position = "REST"
    # The exporter evaluates skinned meshes with their Armature modifiers off.
    modifier_state = []
    for obj in objs:
        if obj.type != "MESH":
            continue
        for mod in obj.modifiers:
            if mod.type == "ARMATURE" and mod.show_viewport:
                modifier_state.append(mod)
                mod.show_viewport = False

    try:
        depsgraph = bpy.context.evaluated_depsgraph_get()
        depsgraph.update()
        triangles = 0
        lo = np.full(3, np.inf)
        hi = np.full(3, -np.inf)
        gn_instancers = set()
        for inst in depsgraph.object_instances:
            ob = inst.object
            if inst.is_instance:
                owner = inst.parent.original if inst.parent is not None else None
                if owner is None or owner not in export_set:
                    continue
                if owner.instance_type not in {"COLLECTION", "VERTS", "FACES"}:
                    gn_instancers.add(owner.name)
                    continue
            else:
                if ob.original not in export_set:
                    continue
            if ob.type not in GEOMETRY_TYPES:
                continue
            mesh = ob.to_mesh()
            if mesh is None:
                continue
            try:
                mesh.calc_loop_triangles()
                triangles += len(mesh.loop_triangles)
                count = len(mesh.vertices)
                if count:
                    co = np.empty(count * 3, dtype=np.float32)
                    mesh.vertices.foreach_get("co", co)
                    co = co.reshape(count, 3).astype(np.float64)
                    m = np.array(inst.matrix_world, dtype=np.float64)
                    world = co @ m[:3, :3].T + m[:3, 3]
                    lo = np.minimum(lo, world.min(axis=0))
                    hi = np.maximum(hi, world.max(axis=0))
            finally:
                ob.to_mesh_clear()
        for name in sorted(gn_instancers):
            warn(f"'{name}' makes Geometry Nodes instances, which are not exported; add a Realize Instances node")

        socket_matrices = {}
        for s in sockets:
            m = s.evaluated_get(depsgraph).matrix_world
            socket_matrices[s.name[len(SOCKET_PREFIX):]] = [[float(v) for v in row] for row in m]
    finally:
        for data, position in pose_state:
            data.pose_position = position
        for mod in modifier_state:
            mod.show_viewport = True
        bpy.context.evaluated_depsgraph_get().update()

    if not np.all(np.isfinite(lo)):
        lo = np.zeros(3)
        hi = np.zeros(3)
    return triangles, [float(v) for v in lo], [float(v) for v in hi], socket_matrices


# --------------------------------------------------------------------------
# Export


def export_gltf(path):
    bpy.ops.export_scene.gltf(
        filepath=path,
        check_existing=False,
        export_format="GLB",
        collection=EXPORT_COLLECTION,
        use_selection=False,
        use_visible=False,
        use_renderable=False,
        use_active_collection=False,
        export_cameras=False,
        export_lights=False,
        export_yup=True,
        export_apply=True,
        export_extras=True,
        export_texcoords=True,
        export_normals=True,
        export_materials="EXPORT",
        export_image_format="AUTO",
        export_animations=True,
        export_animation_mode="ACTIONS",
        export_merge_animation="ACTION",
        export_anim_slide_to_zero=True,
        export_force_sampling=True,
        export_skins=True,
        export_morph=True,
        export_anim_single_armature=True,
        export_reset_pose_bones=True,
        export_rest_position_armature=True,
        export_hierarchy_full_collections=False,
        will_save_settings=False,
    )


def read_glb_json(path):
    with open(path, "rb") as f:
        header = f.read(20)
        magic, _version, _length, chunk_len, chunk_type = struct.unpack("<4sIIII", header)
        if magic != b"glTF" or chunk_type != 0x4E4F534A:
            raise ValueError("exporter did not write a valid .glb")
        return json.loads(f.read(chunk_len).decode("utf-8"))


# --------------------------------------------------------------------------
# Icons


def render_icon(scene, export_set, lo, hi, path):
    from mathutils import Vector

    for obj in scene.objects:
        obj.hide_render = obj not in export_set
    # Workbench draws a material's viewport colour; make that the colour the
    # game will show (Principled base colour) where it is a plain value.
    for obj in export_set:
        for slot in obj.material_slots:
            mat = slot.material
            tree = mat.node_tree if mat is not None else None
            out = material_output(tree) if tree is not None else None
            surface = out.inputs.get("Surface") if out is not None else None
            if surface is None or not surface.is_linked:
                continue
            bsdf = skip_reroutes(surface.links[0].from_node)
            if bsdf is None or bsdf.type != "BSDF_PRINCIPLED":
                continue
            base = bsdf.inputs.get("Base Color")
            if base is not None and not base.is_linked:
                mat.diffuse_color = tuple(base.default_value)
            for name, attr in (("Metallic", "metallic"), ("Roughness", "roughness")):
                socket = bsdf.inputs.get(name)
                if socket is not None and not socket.is_linked:
                    setattr(mat, attr, socket.default_value)
    lo = Vector(lo)
    hi = Vector(hi)
    centre = (lo + hi) / 2.0
    radius = max((hi - lo).length / 2.0, 0.05)

    # Three-quarter view: front (-Y) and right (+X) sides visible, from above.
    elevation = math.radians(30.0)
    azimuth = Vector((1.0, -1.0, 0.0)).normalized()
    direction = Vector((azimuth.x * math.cos(elevation), azimuth.y * math.cos(elevation), math.sin(elevation)))

    cam_data = bpy.data.cameras.new("assetpipe icon")
    cam_data.type = "ORTHO"
    cam = bpy.data.objects.new("assetpipe icon", cam_data)
    scene.collection.objects.link(cam)
    cam.location = centre + direction * (radius * 4.0)
    cam.rotation_euler = (-direction).to_track_quat("-Z", "Y").to_euler()
    cam_data.clip_start = radius * 0.01
    cam_data.clip_end = radius * 10.0
    bpy.context.view_layer.update()

    inverse = cam.matrix_world.inverted()
    extent = 0.0
    for x in (lo.x, hi.x):
        for y in (lo.y, hi.y):
            for z in (lo.z, hi.z):
                p = inverse @ Vector((x, y, z))
                extent = max(extent, abs(p.x), abs(p.y))
    cam_data.ortho_scale = max(extent * 2.0 * 1.08, 0.1)
    scene.camera = cam

    r = scene.render
    r.engine = "BLENDER_WORKBENCH"
    r.resolution_x = 256
    r.resolution_y = 256
    r.resolution_percentage = 100
    r.pixel_aspect_x = 1.0
    r.pixel_aspect_y = 1.0
    r.film_transparent = True
    r.use_compositing = False
    r.use_sequencer = False
    r.image_settings.file_format = "PNG"
    r.image_settings.color_mode = "RGBA"
    r.filepath = path
    shading = scene.display.shading
    shading.light = "STUDIO"
    shading.color_type = "TEXTURE"
    shading.show_shadows = False
    shading.show_cavity = True
    scene.display.render_aa = "16"
    try:
        scene.view_settings.view_transform = "Standard"
    except TypeError:
        pass
    bpy.ops.render.render(write_still=True)
    if not os.path.exists(path):
        raise RuntimeError("render produced no image")


# --------------------------------------------------------------------------
# Jobs


def run_job(job):
    result = {"ok": False, "warnings": [], "deps": []}
    warnings = result["warnings"]
    warn = warnings.append

    try:
        bpy.ops.wm.open_mainfile(filepath=job["blend"], load_ui=False, use_scripts=False)
    except RuntimeError as err:
        result["error"] = f"Blender could not open the file: {first_line(err)}"
        return result

    coll, problem = find_export_collection()
    if coll is None:
        result["error"] = problem
        return result
    scene = activate_scene_with(coll)
    if scene is None:
        result["error"] = "the `Export` collection is not linked into any scene"
        return result
    view_layer = bpy.context.view_layer
    layer_coll = find_layer_collection(view_layer.layer_collection, coll)
    if layer_coll is not None and layer_coll.exclude:
        warn("the `Export` collection is excluded from the view layer; it was included for export")
        layer_coll.exclude = False
    ensure_object_mode()

    objs = sorted(coll.all_objects, key=lambda o: o.name)
    if not objs:
        result["error"] = "the `Export` collection is empty"
        return result
    for obj in objs:
        if obj.type in SKIPPED_TYPES:
            warn(f"{obj.type.lower().replace('_', ' ')} '{obj.name}' is inside `Export`; cameras and lights are not exported")
    in_view_layer = set(view_layer.objects)
    for obj in objs:
        if obj not in in_view_layer:
            warn(f"'{obj.name}' is in an excluded child collection and is not exported")
        elif obj.hide_viewport:
            warn(f"'{obj.name}' is disabled in viewports (monitor icon), so it is left out of the bounds and may not export")
    objs = [o for o in objs if o.type not in SKIPPED_TYPES and o in in_view_layer]
    export_set = set(objs)
    geometry = [o for o in objs if o.type in GEOMETRY_TYPES]

    expected_actions, animated = attach_actions(objs, export_set, warn)
    check_transforms(geometry, animated, warn)
    images = check_materials(geometry, warn)
    result["deps"] = collect_dependencies(images, warn)
    sockets = collect_sockets(scene, objs, export_set, warn)

    triangles, lo, hi, socket_matrices = measure(objs, export_set, sockets, warn)
    if triangles == 0:
        result["error"] = "the `Export` collection has no mesh geometry"
        return result

    try:
        export_gltf(job["glb"])
    except RuntimeError as err:
        result["error"] = f"glTF export failed: {first_line(err)}"
        return result
    gltf = read_glb_json(job["glb"])

    animations = [a.get("name", "") for a in gltf.get("animations", [])]
    for name in sorted(expected_actions - set(animations)):
        warn(f"action '{name}' was not exported (check its slot and NLA strips)")
    node_names = {n.get("name") for n in gltf.get("nodes", [])}
    for s in sockets:
        if s.name not in node_names:
            warn(f"socket '{s.name}' did not make it into the glTF as a node")

    if job.get("icon"):
        try:
            render_icon(scene, export_set, lo, hi, job["icon"])
            result["icon"] = True
        except Exception as err:
            result["icon"] = False
            warn(f"icon render failed: {first_line(err)}")

    result.update(
        ok=True,
        triangles=triangles,
        bounds={"min": lo, "max": hi},
        sockets={name: {"matrix": m} for name, m in socket_matrices.items()},
        animations=animations,
    )
    return result


def main():
    argv = sys.argv
    if "--" not in argv or len(argv) <= argv.index("--") + 1:
        raise SystemExit("usage: blender -b --python export.py -- <jobs.json>")
    with open(argv[argv.index("--") + 1], encoding="utf-8") as f:
        spec = json.load(f)
    if spec.get("protocol") != PROTOCOL:
        raise SystemExit(f"export.py speaks protocol {PROTOCOL}, got {spec.get('protocol')}")
    if spec.get("started"):
        with open(spec["started"], "w", encoding="utf-8") as f:
            f.write(bpy.app.version_string)
    for job in spec["jobs"]:
        name = f"{job['category']}/{job['id']}"
        log(f"begin {name}")
        try:
            result = run_job(job)
        except Exception as err:
            traceback.print_exc()
            result = {"ok": False, "warnings": [], "deps": [], "error": f"export script error: {first_line(err)}"}
        result["protocol"] = PROTOCOL
        result["blender_version"] = bpy.app.version_string
        write_json(job["result"], result)
        log(f"end {name}: {'ok' if result['ok'] else result.get('error')}")


if __name__ == "__main__":
    main()
