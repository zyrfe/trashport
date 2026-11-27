# Preview renders for the Sit / Eat / Work actions added by pass3_char_actions.py.
# Read-only: builds a scratch scene, appends characters and props into it and
# never saves any .blend.
#
#   Blender -b --python pass3_char_previews.py -- poses axolotl [toad ...]
#   Blender -b --python pass3_char_previews.py -- diner
#   Blender -b --python pass3_char_previews.py -- side axolotl      (scratch views)
#
# poses: assets/blend/_previews/<id>_poses.png, one frame each of Sit and Eat
#        on a table_set stool (character origin on socket.seat_1) and Work
#        behind a service_counter (origin on socket.staff).
# diner: assets/blend/_previews/pass3_diner.png, a table_set and a
#        service_counter with characters seated on the stools and one working
#        behind the counter, from the game camera.
# side:  profile and front views of each action to $PASS3_TMP (scratch).

import math
import os
import re
import sys

import bpy
from mathutils import Matrix, Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L  # noqa: E402

TMP = os.environ.get("PASS3_TMP", "/tmp/trashport_pass3")
os.makedirs(TMP, exist_ok=True)
BLEND = L.BLEND_ROOT


def scene():
    L.new_scene()
    sc = bpy.context.scene
    sc.render.fps = 24
    return sc


def append_prop(category, asset_id):
    """The prop's Export mesh plus its socket empties, in Preview."""
    path = os.path.join(BLEND, category, asset_id + ".blend")
    with bpy.data.libraries.load(path, link=False) as (src, dst):
        dst.objects = [n for n in src.objects if n == asset_id or n.startswith("socket.")]
    root = bpy.data.objects.new("ref_" + asset_id + "_root", None)
    L.preview_col().objects.link(root)
    socks = {}
    for ob in dst.objects:
        L.preview_col().objects.link(ob)
        ob.parent = root
        if ob.name.startswith("socket."):
            socks[re.sub(r"\.\d{3}$", "", ob.name[len("socket."):])] = ob
            ob.hide_render = True
    return root, socks


def place_on_socket(root, sock, world_matrix):
    """Move a prop so that its socket lands on world_matrix (character origin)."""
    root.matrix_world = Matrix.Identity(4)
    bpy.context.view_layer.update()
    sm = sock.matrix_world.copy()
    root.matrix_world = world_matrix @ sm.inverted()
    bpy.context.view_layer.update()


def character(cid, action, frame, mat=None):
    path = os.path.join(BLEND, "characters", cid + ".blend")
    with bpy.data.libraries.load(path, link=False) as (src, dst):
        dst.collections = ["Export"]
    coll = dst.collections[0]
    coll.name = "char_" + cid
    L.preview_col().children.link(coll)
    rig = next(o for o in coll.all_objects if o.type == "ARMATURE")
    if mat is not None:
        rig.matrix_world = mat
    ad = rig.animation_data
    act = next(t.strips[0].action for t in ad.nla_tracks if t.name == action)
    ad.action = act
    ad.action_slot = act.slots[0]
    # per-object time offset through an NLA-free trick: evaluate via frame
    rig["frame"] = frame
    return rig


def pose_all(rigs, frame_of):
    """Several rigs at different frames of their actions: bake each pose by
    setting the scene frame, then freezing the evaluated pose as rest-free
    pose values with the action unassigned."""
    sc = bpy.context.scene
    for rig in rigs:
        sc.frame_set(int(frame_of(rig)))
        bpy.context.view_layer.update()
        vals = [(pb.name, pb.location.copy(), pb.rotation_euler.copy(), pb.scale.copy()) for pb in rig.pose.bones]
        rig.animation_data.action = None
        for name, l, r, s in vals:
            pb = rig.pose.bones[name]
            pb.location, pb.rotation_euler, pb.scale = l, r, s
    bpy.context.view_layer.update()


def lights(ground=True, ground_z=0.0, size=40.0, hexg="#C9A27A"):
    sc = bpy.context.scene
    pc = L.preview_col()
    if ground:
        gm = L.M("preview_ground", hexg, 0.95, 0.0)
        import bmesh
        bm = bmesh.new()
        bmesh.ops.create_grid(bm, x_segments=1, y_segments=1, size=size / 2)
        for v in bm.verts:
            v.co.z = ground_z - 0.002
        L._obj_from_bm(bm, "preview_ground", gm, pc)
    sun_d = bpy.data.lights.new("PreviewSun", "SUN")
    sun_d.energy = 3.2
    sun_d.angle = math.radians(6)
    sun = bpy.data.objects.new("PreviewSun", sun_d)
    sun.rotation_euler = (math.radians(42), 0, math.radians(-35))
    pc.objects.link(sun)
    fill_d = bpy.data.lights.new("PreviewFill", "SUN")
    fill_d.energy = 0.8
    fill_d.use_shadow = False
    fill = bpy.data.objects.new("PreviewFill", fill_d)
    fill.rotation_euler = (math.radians(60), 0, math.radians(150))
    pc.objects.link(fill)
    w = bpy.data.worlds.new("PreviewWorld")
    sc.world = w
    bg = w.node_tree.nodes.get("Background")
    bg.inputs[0].default_value = L.hexcol("#BFD3E6")
    bg.inputs[1].default_value = 0.9
    cd = bpy.data.cameras.new("cam")
    cam = bpy.data.objects.new("cam", cd)
    pc.objects.link(cam)
    sc.camera = cam
    sc.render.engine = "BLENDER_EEVEE"
    sc.view_settings.view_transform = "Standard"
    sc.view_settings.exposure = -0.2
    sc.render.image_settings.file_format = "PNG"
    sc.render.image_settings.color_mode = "RGB"
    return cam


def aim(cam, target, az, el, dist, lens=50.0, ortho=None):
    t = Vector(target)
    a, e = math.radians(az), math.radians(el)
    d = Vector((math.sin(a) * math.cos(e), -math.cos(a) * math.cos(e), math.sin(e)))
    cam.location = t + d * dist
    cam.rotation_euler = (-d).to_track_quat("-Z", "Y").to_euler()
    if ortho:
        cam.data.type = "ORTHO"
        cam.data.ortho_scale = ortho
    else:
        cam.data.type = "PERSP"
        cam.data.lens = lens
    cam.data.clip_start = 0.05
    cam.data.clip_end = 200


def render(path, w, h, samples=32):
    sc = bpy.context.scene
    sc.render.resolution_x, sc.render.resolution_y = w, h
    sc.render.resolution_percentage = 100
    sc.eevee.taa_render_samples = samples
    sc.render.filepath = path
    bpy.ops.render.render(write_still=True)
    return path


def hstrip(paths, out):
    import numpy as np
    imgs = []
    for p in paths:
        im = bpy.data.images.load(p)
        w, h = im.size
        a = np.empty(w * h * 4, dtype=np.float32)
        im.pixels.foreach_get(a)
        imgs.append(a.reshape(h, w, 4))
        bpy.data.images.remove(im)
    strip = np.concatenate(imgs, axis=1)
    im = bpy.data.images.new("strip", strip.shape[1], strip.shape[0], alpha=False)
    im.pixels.foreach_set(strip.ravel())
    im.filepath_raw = out
    im.file_format = "PNG"
    im.save()
    bpy.data.images.remove(im)


# frames shown for each action: Sit mid-breath, Eat at the bite, Work mid-wipe
SHOW = {"Sit": 13, "Eat": 16, "Work": 8}


def seat_matrix():
    """Character at the origin facing -Y; the table_set placed so its seat_1
    (which faces the table) is the character's origin."""
    return Matrix.Identity(4)


def set_for(action):
    """Scratch scene with the right prop under a character standing at the origin."""
    if action in ("Sit", "Eat"):
        root, socks = append_prop("props", "table_set")
        place_on_socket(root, socks["seat_1"], Matrix.Identity(4))
        return -0.5
    root, socks = append_prop("props", "service_counter")
    place_on_socket(root, socks["staff"], Matrix.Identity(4))
    return 0.0


def poses(cid):
    paths = []
    for action in ("Sit", "Eat", "Work"):
        scene()
        floor = set_for(action)
        cam = lights(ground_z=floor)
        rig = character(cid, action, SHOW[action])
        pose_all([rig], lambda r: r["frame"])
        if action == "Work":
            aim(cam, (0, -0.25, 0.85), 125, 16, 4.6, lens=50)
        else:
            aim(cam, (0, -0.25, 0.25), 110, 14, 4.6, lens=50)
        paths.append(render(os.path.join(TMP, f"{cid}_poses_{action}.png"), 480, 560, samples=32))
    out = os.path.join(L.PREVIEW_DIR, f"{cid}_poses.png")
    hstrip(paths, out)
    print("WROTE", out)


def side(cid):
    """Scratch: each action from the side, the front and the game angle, at 3 frames."""
    for action, frames in (("Sit", (1, 13, 25)), ("Eat", (1, 10, 16, 22)), ("Work", (1, 8, 15))):
        for view, (az, el, dist) in (("side", (90, 4, 4.2)), ("front", (20, 12, 4.4)), ("game", (40, 40, 7.0))):
            paths = []
            for f in frames:
                scene()
                floor = set_for(action)
                cam = lights(ground_z=floor)
                rig = character(cid, action, f)
                pose_all([rig], lambda r: r["frame"])
                tz = 0.85 if action == "Work" else 0.2
                aim(cam, (0, -0.2, tz), az, el, dist, lens=50)
                paths.append(render(os.path.join(TMP, f"_{cid}_{action}_{view}_{f}.png"), 360, 420, samples=16))
            hstrip(paths, os.path.join(TMP, f"{cid}_{action}_{view}.png"))


def diner():
    scene()
    cam = lights(ground_z=0.0)
    rigs = []
    # floor tiles under the set for context
    troot, tsock = append_prop("props", "table_set")
    troot.location = (0.8, -0.3, 0.0)
    croot, csock = append_prop("props", "service_counter")
    croot.location = (-1.6, 0.9, 0.0)
    sroot, ssock = append_prop("props", "sofa")
    sroot.location = (1.2, 1.9, 0.0)
    bpy.context.view_layer.update()
    cast = [("axolotl", "seat_1", "Eat", 16, tsock), ("lizard", "seat_2", "Sit", 7, tsock),
            ("bruiser", "seat_3", "Eat", 30, tsock), ("toad", "seat_4", "Sit", 20, tsock),
            ("octopod", "seat_1", "Sit", 1, ssock), ("shaggy", "staff", "Work", 6, csock)]
    for cid, sname, action, frame, socks in cast:
        m = socks[sname].matrix_world.copy()
        m = Matrix.Translation(m.to_translation()) @ m.to_quaternion().to_matrix().to_4x4()
        rigs.append(character(cid, action, frame, m))
    pose_all(rigs, lambda r: r["frame"])
    aim(cam, (-0.25, 0.55, 0.5), 28, 40, 11.0, lens=50)
    out = os.path.join(L.PREVIEW_DIR, "pass3_diner.png")
    render(out, 1280, 800, samples=64)
    print("WROTE", out)
    aim(cam, (0.3, 0.6, 0.6), 75, 14, 7.5, lens=50)
    render(os.path.join(TMP, "pass3_diner_side.png"), 1280, 800, samples=32)
    aim(cam, (0.3, 0.9, 0.6), -40, 30, 8.5, lens=50)
    render(os.path.join(TMP, "pass3_diner_left.png"), 1280, 800, samples=32)


if __name__ == "__main__":
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    mode, ids = argv[0], argv[1:]
    if mode == "poses":
        for cid in ids:
            poses(cid)
    elif mode == "side":
        for cid in ids:
            side(cid)
    elif mode == "diner":
        diner()
