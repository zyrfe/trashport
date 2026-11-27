"""Writes small fixture .blend files for the assetpipe tests.

    blender -b -X --python make_fixtures.py -- <assets dir> [name ...]

Creates <assets dir>/blend/<category>/<id>.blend for each named fixture (all of
them when no names are given). Run by tests/e2e.rs; nothing here ships.
"""

import math
import os
import sys

import bmesh
import bpy


def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.frame_start = 1
    scene.frame_end = 24
    return scene


def export_collection(scene):
    coll = bpy.data.collections.new("Export")
    scene.collection.children.link(coll)
    return coll


def box_mesh(name, size, base_z=0.0):
    """Axis-aligned box of `size` (x, y, z) standing on z = base_z."""
    sx, sy, sz = size
    mesh = bpy.data.meshes.new(name)
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=1.0)
    for v in bm.verts:
        v.co.x *= sx
        v.co.y *= sy
        v.co.z = v.co.z * sz + sz / 2.0 + base_z
    bm.to_mesh(mesh)
    bm.free()
    return mesh


def principled(name, colour):
    mat = bpy.data.materials.new(name)
    bsdf = mat.node_tree.nodes.get("Principled BSDF")
    bsdf.inputs["Base Color"].default_value = (*colour, 1.0)
    bsdf.inputs["Roughness"].default_value = 0.6
    return mat


def keyframes(obj, path, frames):
    for frame, value in frames:
        setattr(obj, path, value)
        obj.keyframe_insert(path, frame=frame)


def save(root, category, name):
    folder = os.path.join(root, "blend", category)
    os.makedirs(folder, exist_ok=True)
    path = os.path.join(folder, name + ".blend")
    bpy.ops.wm.save_as_mainfile(filepath=path, compress=False)
    print(f"fixture: wrote {path}")


def fixture_box(root):
    """props/fixture_box: a 1 x 1 x 2 m box, socket.use in front of it turned
    90 degrees, and two actions: Idle (assigned) and Walk (only a fake user)."""
    scene = reset()
    coll = export_collection(scene)

    body = bpy.data.objects.new("Body", box_mesh("Body", (1.0, 1.0, 2.0)))
    body.data.materials.append(principled("Paint", (0.8, 0.2, 0.1)))
    body["trashport_note"] = "fixture"
    coll.objects.link(body)

    socket = bpy.data.objects.new("socket.use", None)
    socket.location = (0.0, -0.8, 0.0)
    socket.rotation_euler = (0.0, 0.0, math.radians(90.0))
    coll.objects.link(socket)

    # Outside Export: must not affect the model or its bounds.
    ref = bpy.data.objects.new("Reference", box_mesh("Reference", (10.0, 10.0, 0.1), base_z=-3.0))
    scene.collection.objects.link(ref)
    cam = bpy.data.objects.new("Camera", bpy.data.cameras.new("Camera"))
    cam.location = (4.0, -4.0, 3.0)
    scene.collection.objects.link(cam)
    lamp = bpy.data.objects.new("Lamp", bpy.data.lights.new("Lamp", "SUN"))
    scene.collection.objects.link(lamp)

    body.animation_data_create()
    walk = bpy.data.actions.new("Walk")
    walk.use_fake_user = True
    body.animation_data.action = walk
    keyframes(body, "location", [(1, (0.0, 0.0, 0.0)), (12, (0.0, 0.0, 0.3)), (24, (0.0, 0.0, 0.0))])
    idle = bpy.data.actions.new("Idle")
    idle.use_fake_user = True
    body.animation_data.action = idle
    keyframes(body, "rotation_euler", [(1, (0.0, 0.0, 0.0)), (24, (0.0, 0.0, math.radians(10.0)))])
    body.location = (0.0, 0.0, 0.0)
    body.rotation_euler = (0.0, 0.0, 0.0)
    # Idle stays assigned; Walk is reachable only through its fake user.
    save(root, "props", "fixture_box")


def fixture_walker(root):
    """characters/fixture_walker: a two-bone armature with a skinned mesh and
    Idle/Walk actions on the bones, plus socket.hand parented to a bone."""
    scene = reset()
    coll = export_collection(scene)

    arm_data = bpy.data.armatures.new("Rig")
    rig = bpy.data.objects.new("Rig", arm_data)
    coll.objects.link(rig)
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode="EDIT")
    root_bone = arm_data.edit_bones.new("Hips")
    root_bone.head = (0.0, 0.0, 0.0)
    root_bone.tail = (0.0, 0.0, 0.9)
    top = arm_data.edit_bones.new("Chest")
    top.head = (0.0, 0.0, 0.9)
    top.tail = (0.0, 0.0, 1.7)
    top.parent = root_bone
    bpy.ops.object.mode_set(mode="OBJECT")

    body = bpy.data.objects.new("Body", box_mesh("Body", (0.5, 0.3, 1.7)))
    body.data.materials.append(principled("Skin", (0.2, 0.6, 0.3)))
    coll.objects.link(body)
    body.parent = rig
    lower = body.vertex_groups.new(name="Hips")
    upper = body.vertex_groups.new(name="Chest")
    for v in body.data.vertices:
        (upper if v.co.z > 0.9 else lower).add([v.index], 1.0, "REPLACE")
    mod = body.modifiers.new("Armature", "ARMATURE")
    mod.object = rig

    hand = bpy.data.objects.new("socket.hand", None)
    coll.objects.link(hand)
    hand.parent = rig
    hand.parent_type = "BONE"
    hand.parent_bone = "Chest"
    # Bone space: Y runs along the (vertical) bone, Z points to Blender -Y.
    # This puts the socket 0.3 m to the right of the chest tip, facing front.
    hand.location = (0.3, 0.0, 0.0)
    hand.rotation_euler = (math.radians(-90.0), 0.0, 0.0)

    rig.animation_data_create()
    chest = rig.pose.bones["Chest"]
    chest.rotation_mode = "XYZ"
    for name, swing in (("Walk", 25.0), ("Idle", 4.0)):
        action = bpy.data.actions.new(name)
        action.use_fake_user = True
        rig.animation_data.action = action
        for frame, angle in ((1, -swing), (12, swing), (24, -swing)):
            chest.rotation_euler = (0.0, math.radians(angle), 0.0)
            chest.keyframe_insert("rotation_euler", frame=frame)
    chest.rotation_euler = (0.0, 0.0, 0.0)
    save(root, "characters", "fixture_walker")


def fixture_no_export(root):
    """props/fixture_no_export: geometry but no `Export` collection."""
    scene = reset()
    obj = bpy.data.objects.new("Thing", box_mesh("Thing", (1.0, 1.0, 1.0)))
    scene.collection.objects.link(obj)
    save(root, "props", "fixture_no_export")


def fixture_sloppy(root):
    """structures/fixture_sloppy: breaks several rules on purpose (unapplied
    scale, procedural material, floating origin, nothing in front)."""
    scene = reset()
    coll = export_collection(scene)
    obj = bpy.data.objects.new("Slab", box_mesh("Slab", (1.0, 1.0, 0.5), base_z=0.75))
    obj.scale = (2.0, 2.0, 1.0)
    mat = bpy.data.materials.new("Noisy")
    tree = mat.node_tree
    noise = tree.nodes.new("ShaderNodeTexNoise")
    tree.links.new(noise.outputs["Color"], tree.nodes["Principled BSDF"].inputs["Base Color"])
    obj.data.materials.append(mat)
    coll.objects.link(obj)
    save(root, "structures", "fixture_sloppy")


FIXTURES = {
    "fixture_box": fixture_box,
    "fixture_walker": fixture_walker,
    "fixture_no_export": fixture_no_export,
    "fixture_sloppy": fixture_sloppy,
}


def main():
    args = sys.argv[sys.argv.index("--") + 1:]
    root = args[0]
    names = args[1:] or list(FIXTURES)
    for name in names:
        FIXTURES[name](root)


main()
