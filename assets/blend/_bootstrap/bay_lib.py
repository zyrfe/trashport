# Helpers for the "bay" batch generators (bay_*.py in this folder): the shop,
# diner, restroom and lounge furniture that furnishes the concourse bays.
#
# Wraps props_lib.py and mess_lib.py without changing them, and adds what this
# batch needs on top: its support colours, one finish() that joins, places
# sockets, renders the three-quarter preview plus scratch views and saves, and
# a few shared shapes (steam puffs, bolts, stains).
#
# The generators that use this are one-time bootstrap scripts kept for
# reference. Re-running one OVERWRITES its .blend and any manual edits in it.

import math
import os
import sys

import bpy

# scratch renders (extra angles, game-distance views) go here, never into the repo
os.environ.setdefault("MESS_TMP", "/tmp/trashport_bay")

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import props_lib as L  # noqa: E402
import mess_lib as ML  # noqa: E402

TMP = ML.TMP
PREVIEW_DIR = L.PREVIEW_DIR

# Support shades for this batch: name -> (hex, roughness, metallic, emission)
BAY_MATS = {
    "porcelain": ("#F2EEE4", 0.3, 0.0, 0.0),
    "porcelain_stain": ("#CDBF95", 0.6, 0.0, 0.0),
    "sign_blue": ("#3F6FA8", 0.55, 0.05, 0.0),
    "wood": ("#A8784E", 0.75, 0.0, 0.0),
    "wood_dark": ("#7A5236", 0.8, 0.0, 0.0),
    "fabric_teal": ("#2E8C86", 0.92, 0.0, 0.0),
    "fabric_teal_dark": ("#22686A", 0.95, 0.0, 0.0),
    "fabric_rust": ("#B9532E", 0.92, 0.0, 0.0),
    "fabric_patch": ("#D9A441", 0.9, 0.0, 0.0),
    "tape": ("#9EA3A8", 0.6, 0.1, 0.0),
    "board_dark": ("#2F3A3A", 0.85, 0.0, 0.0),
    "plant_green": ("#8DBF4A", 0.6, 0.0, 0.0),
    "plant_dark": ("#4F7F3A", 0.7, 0.0, 0.0),
    "plant_purple": ("#8A4FA8", 0.55, 0.0, 0.0),
    "plant_spot": ("#C98BDB", 0.5, 0.0, 0.0),
    "plant_mouth": ("#5A1F3A", 0.6, 0.0, 0.0),
    "soil": ("#4A3626", 0.95, 0.0, 0.0),
    "fry_oil": ("#E3A73C", 0.25, 0.0, 0.0),
    "patty": ("#6B3B22", 0.7, 0.0, 0.0),
    "egg_white": ("#F6F1E4", 0.4, 0.0, 0.0),
    "yolk": ("#F2B630", 0.35, 0.0, 0.0),
    "tentacle": ("#D9728E", 0.5, 0.0, 0.0),
    "fries": ("#F0C65A", 0.6, 0.0, 0.0),
    "grease": ("#5A4A30", 0.4, 0.2, 0.0),
    "grease_stain": ("#B39058", 0.5, 0.0, 0.0),
    "steam": ("#F4F1EA", 0.9, 0.0, 0.0),
    "water": ("#8FD0EE", 0.08, 0.0, 0.0),
    "mirror": ("#C9DDE3", 0.12, 0.45, 0.0),
    "screen_green": ("#7CFFB0", 0.3, 0.0, 3.0),
    "green_glow": ("#56F27A", 0.3, 0.0, 4.0),
    "red_off": ("#7A2A24", 0.4, 0.0, 0.0),
    "heat_glow": ("#FF8A3D", 0.4, 0.0, 3.0),
    "soap_pink": ("#F08FB0", 0.35, 0.0, 0.0),
    "coin": ("#E8B22A", 0.3, 0.7, 0.0),
    "paper": ("#F7F2E6", 0.85, 0.0, 0.0),
}


def materials(*names):
    """Create the named support materials (all of them when called with none)."""
    for n in (names or BAY_MATS.keys()):
        hexv, rough, metal, emit = BAY_MATS[n]
        L.M(n, hexv, rough, metal, emit)


def start():
    """Fresh scene with Export and Preview collections."""
    L.new_scene()
    return []


def bolts(frame, pts, r=0.012, depth=0.01, mat="dark_metal", verts=6):
    """Round bolt heads drawn as short prisms in a drawing frame."""
    return L.prism([L.circle2d(x, y, r, verts) for (x, y) in pts], frame, depth, mat, name="bolts")


def puff(loc, r, mat="steam", n=3, rise=0.09, drift=(0.02, 0.0), seed=0):
    """A little column of steam: n squashed spheres getting smaller as they rise."""
    out = []
    x, y, z = loc
    for i in range(n):
        k = 1.0 - 0.22 * i
        out.append(L.sphere(r * k, (x + drift[0] * i + (0.012 if (i + seed) % 2 else -0.012),
                                   y + drift[1] * i, z + rise * i),
                            mat, seg=8, rings=5, scale=(1.0, 1.0, 0.8), name="puff"))
    return out


def cloud(loc, r, mat="steam", seed=0):
    """A soft steam cloud: three overlapping squashed spheres, one big in the
    middle and two smaller ones off to the sides and above."""
    x, y, z = loc
    s = -1 if seed % 2 else 1
    out = [L.sphere(r, (x, y, z), mat, seg=8, rings=5, scale=(1.0, 0.9, 0.75), name="cloud"),
           L.sphere(r * 0.72, (x + s * r * 0.85, y + r * 0.2, z + r * 0.35), mat, seg=7, rings=5,
                    scale=(1.0, 0.9, 0.8), name="cloud"),
           L.sphere(r * 0.6, (x - s * r * 0.7, y - r * 0.1, z + r * 0.75), mat, seg=7, rings=5,
                    scale=(1.0, 0.9, 0.8), name="cloud")]
    return out


def blob(cx, cy, r, n=9, seed=0, wob=0.18):
    """A wobbly 2D outline (for stains, puddles, patches)."""
    import random
    rnd = random.Random(seed)
    pts = []
    for i in range(n):
        a = 2 * math.pi * i / n
        rr = r * (1.0 + rnd.uniform(-wob, wob))
        pts.append((cx + rr * math.cos(a), cy + rr * math.sin(a)))
    return pts


def text(body, size, frame, depth, mat, name="text", res=2, align="CENTER"):
    """Flat text decal like props_lib.text_mesh, with a coarser curve
    resolution so lettering costs fewer triangles."""
    import bmesh
    cu = bpy.data.curves.new(name, "FONT")
    cu.body = body
    cu.size = size
    cu.extrude = 0.0
    cu.align_x = align
    cu.align_y = "CENTER"
    cu.resolution_u = res
    tmp = bpy.data.objects.new(name + "_tmp", cu)
    L.export_col().objects.link(tmp)
    dg = bpy.context.evaluated_depsgraph_get()
    me = bpy.data.meshes.new_from_object(tmp.evaluated_get(dg), depsgraph=dg)
    bpy.data.objects.remove(tmp)
    bpy.data.curves.remove(cu)
    o, u, v = frame
    nrm = u.cross(v).normalized()
    bm = bmesh.new()
    bm.from_mesh(me)
    bpy.data.meshes.remove(me)
    bmesh.ops.remove_doubles(bm, verts=bm.verts, dist=1e-5)
    res_ = bmesh.ops.extrude_face_region(bm, geom=bm.faces[:])
    for vv in [g for g in res_["geom"] if isinstance(g, bmesh.types.BMVert)]:
        vv.co.z += depth
    for vv in bm.verts:
        x, y, z = vv.co
        vv.co = o + u * x + v * y + nrm * z
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    ob = L._obj_from_bm(bm, name, mat)
    return L.finish(ob, sharp_angle=30)


def finish(asset_id, parts, sockets=(), figure=None, az=35.0, el=38.0, views=(),
           game_target=(0, 0, 0.6), game_dist=14.0, category="props", preview=None):
    """Join `parts` into one mesh named asset_id, add sockets, render, save.

    sockets: list of (name, location, face) where face is the world direction
    the socket's -Y points (the way a character on it faces).
    views: list of (tag, target, az, el, dist) scratch renders to TMP.
    """
    body = L.join(parts, asset_id)
    for name, loc, face in sockets:
        L.socket(name, loc, face=face)
    tris = L.tri_count()
    print("TRIS", asset_id, tris)
    L.setup_preview(figure=figure, az=az, el=el, **(preview or {}))
    L.render_preview(asset_id)
    cam = bpy.context.scene.camera
    keep = (cam.location.copy(), cam.rotation_euler.copy(), cam.data.lens)
    for tag, target, vaz, vel, dist in views:
        ML.aim_camera(target, vaz, vel, dist, lens=50)
        ML.render_to(os.path.join(TMP, f"{asset_id}_{tag}.png"))
    grid = ML.tile_grid()
    ML.aim_camera(game_target, 40, 40, game_dist, lens=50, res=(720, 480))
    ML.render_to(os.path.join(TMP, f"{asset_id}_game.png"))
    bpy.data.objects.remove(grid)
    sc = bpy.context.scene
    sc.render.resolution_x, sc.render.resolution_y = (768, 768)
    cam.location, cam.rotation_euler, cam.data.lens = keep
    ML.remove_refs()
    L.save(category, asset_id)
    return body, tris
