# Renders preview PNGs for character .blend files into assets/blend/_previews/.
# Read-only with respect to the .blend files (never saves them).
#
#   Blender -b --python characters_preview.py -- axolotl [toad ...]
#
# Produces <id>.png (front three-quarter close-up), <id>_game.png (game-like
# camera, ~40 degrees down, several metres away) and <id>_walk.png (strip of
# Walk frames side by side).

import math
import os
import sys

import bpy
from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import characters_lib as L  # noqa: E402

TMP = os.environ.get("CHAR_TMP", "/tmp")


def find_rig():
    exp = bpy.data.collections["Export"]
    rig = next(o for o in exp.all_objects if o.type == "ARMATURE")
    mesh = next(o for o in exp.all_objects if o.type == "MESH")
    return rig, mesh


def set_action(rig, name):
    ad = rig.animation_data
    act = bpy.data.actions[name]
    ad.action = act
    ad.action_slot = act.slots[0]


def place_camera(cam, target, az, el, dist, lens=50.0, ortho=None):
    t = Vector(target)
    d = Vector((math.cos(math.radians(el)) * math.sin(math.radians(az)),
                -math.cos(math.radians(el)) * math.cos(math.radians(az)),
                math.sin(math.radians(el))))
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


def render(path, w, h, samples=24):
    sc = bpy.context.scene
    sc.render.engine = "BLENDER_EEVEE"
    sc.render.resolution_x = w
    sc.render.resolution_y = h
    sc.render.resolution_percentage = 100
    sc.render.film_transparent = False
    sc.render.image_settings.file_format = "PNG"
    sc.render.image_settings.color_mode = "RGB"
    try:
        sc.eevee.taa_render_samples = samples
    except Exception:
        pass
    sc.render.filepath = path
    bpy.ops.render.render(write_still=True)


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
    h = imgs[0].shape[0]
    strip = np.concatenate(imgs, axis=1)
    W = strip.shape[1]
    im = bpy.data.images.new("strip", W, h, alpha=False)
    im.pixels.foreach_set(strip.ravel())
    im.filepath_raw = out
    im.file_format = "PNG"
    im.save()
    bpy.data.images.remove(im)


def run(cid, views):
    bpy.ops.wm.open_mainfile(filepath=os.path.join(L.CHAR_DIR, cid + ".blend"))
    sc = bpy.context.scene
    cam = sc.camera
    rig, mesh = find_rig()
    # bounds at rest
    zs = [(mesh.matrix_world @ v.co).z for v in mesh.data.vertices]
    height = max(zs)
    os.makedirs(L.PREVIEW_DIR, exist_ok=True)
    if "close" in views:
        set_action(rig, "Idle")
        sc.frame_set(1)
        place_camera(cam, (0, 0, height * 0.52), 32, 12, height * 2.55, lens=50)
        render(os.path.join(L.PREVIEW_DIR, cid + ".png"), 640, 760)
    if "game" in views:
        set_action(rig, "Walk")
        sc.frame_set(5)
        place_camera(cam, (0, 0, 0.6), 40, 40, 14.0, lens=50)
        render(os.path.join(L.PREVIEW_DIR, cid + "_game.png"), 720, 480)
    if "walk" in views:
        set_action(rig, "Walk")
        frames = [1, 5, 9, 13, 17, 21]
        paths = []
        for f in frames:
            sc.frame_set(f)
            place_camera(cam, (0, 0, height * 0.5), 78, 6, height * 2.7, lens=50)
            p = os.path.join(TMP, f"{cid}_walk_{f:02d}.png")
            render(p, 300, 440, samples=16)
            paths.append(p)
        hstrip(paths, os.path.join(L.PREVIEW_DIR, cid + "_walk.png"))
    if "front" in views:
        set_action(rig, "Walk")
        frames = [1, 7, 13, 19]
        paths = []
        for f in frames:
            sc.frame_set(f)
            place_camera(cam, (0, 0, height * 0.5), 0, 8, height * 2.7, lens=50)
            p = os.path.join(TMP, f"{cid}_front_{f:02d}.png")
            render(p, 300, 440, samples=16)
            paths.append(p)
        hstrip(paths, os.path.join(TMP, cid + "_walkfront.png"))
    if "idle" in views:
        set_action(rig, "Idle")
        frames = [1, 13, 25, 37]
        paths = []
        for f in frames:
            sc.frame_set(f)
            place_camera(cam, (0, 0, height * 0.55), 25, 10, height * 2.3, lens=50)
            p = os.path.join(TMP, f"{cid}_idle_{f:02d}.png")
            render(p, 300, 440, samples=16)
            paths.append(p)
        hstrip(paths, os.path.join(TMP, cid + "_idle.png"))
    if "back" in views:
        set_action(rig, "Idle")
        sc.frame_set(1)
        place_camera(cam, (0, 0, height * 0.52), 150, 15, height * 2.55, lens=50)
        render(os.path.join(TMP, cid + "_back.png"), 500, 600)


if __name__ == "__main__":
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    views = {"close", "game", "walk"}
    ids = []
    for a in argv:
        if a.startswith("views="):
            views = set(a[6:].split(","))
        else:
            ids.append(a)
    for cid in ids:
        run(cid, views)
