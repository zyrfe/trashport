# ONE-TIME BOOTSTRAP GENERATOR for assets/blend/characters/scuttler.blend.
# Re-running this script OVERWRITES scuttler.blend and destroys any manual
# edits made to it in Blender. The .blend is the source of truth; this is kept
# only for reference.
#
#   Blender -b --python mess_scuttler.py
#
# The vermin: a small scavenging trash-crab wearing a dented red bottle cap as
# its shell, six stubby legs, two goggly eye stalks and tiny pincers. Fits in
# 0.5 x 0.5 m, about 0.3 m tall. One armature, rigid weighting, two looping
# actions: Idle (2 s: eye stalks swivel, the right pincer snips) and Walk
# (0.5 s scuttle in place, legs in alternating tripods). Also renders
# scuttler.png, scuttler_game.png and scuttler_walk.png.

import math
import os
import sys

import bpy
from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import characters_lib as L  # noqa: E402
import characters_preview as CP  # noqa: E402
from characters_lib import Geom, band_decal, cs, ellipsoid, eye, sn, torus, tube  # noqa: E402

CID = "scuttler"
TMP = os.environ.get("MESS_TMP", "/tmp/trashport_mess")
os.makedirs(TMP, exist_ok=True)

MATS = {
    "shell": ("#E8453A", {"rough": 0.35, "metal": 0.35}),
    "shell_rim": ("#B8342B", {"rough": 0.4, "metal": 0.35}),
    "cap_ring": (L.PALETTE["cream"], {"rough": 0.5}),
    "skin": ("#9AA36B", {"rough": 0.6}),
    "skin_dark": ("#6E7548", {"rough": 0.7}),
    "tip": ("#3E3A2E", {"rough": 0.5}),
    "mouth": ("#2E2420", {"rough": 0.5}),
    "eye_white": ("#FAF7EC", {"rough": 0.25}),
    "pupil": ("#141210", {"rough": 0.15}),
    "highlight": ("#FFFFFF", {"rough": 0.1}),
}

BODY_C = Vector((0.0, 0.01, 0.1))
BODY_R = (0.1, 0.09, 0.062)
CAP_C = Vector((0.0, 0.02, 0.122))
CAP_ROT = (-9.0, 4.0, 0.0)          # tipped back and a touch to one side
CAP_H = 0.056
HIP_X, HIP_Z = 0.075, 0.09
# legs: (name, hip y, plan angle in degrees from +X toward the front)
LEGS = [("f", -0.04, 38.0), ("m", 0.012, 2.0), ("b", 0.06, -36.0)]
SHO = Vector((0.06, -0.065, 0.085))
ELB = Vector((0.115, -0.115, 0.07))
WRI = Vector((0.122, -0.155, 0.078))
EYE_BASE = Vector((0.03, -0.055, 0.13))
EYE_C = Vector((0.05, -0.088, 0.262))
EYE_R = 0.033


def leg_points(side, y, ang):
    a = math.radians(ang)
    d = Vector((side * math.cos(a), -math.sin(a), 0.0))
    hip = Vector((side * HIP_X, y, HIP_Z))
    knee = hip + d * 0.075 + Vector((0, 0, 0.06))
    foot = hip + d * 0.15
    foot.z = 0.013
    return hip, knee, foot


def bottle_cap():
    """Crimped bottle cap, opening down, local origin at the rim centre."""
    n = 32
    verts, faces = [], []

    def ring(r_fn, z):
        start = len(verts)
        for i in range(n):
            t = 2 * math.pi * i / n
            r = r_fn(t)
            verts.append(Vector((r * math.cos(t), r * math.sin(t), z)))
        return start

    def crimp(t):
        return 0.136 * (1 + 0.05 * math.cos(16 * t))

    verts.append(Vector((0, 0, CAP_H)))
    a = ring(lambda t: 0.116, CAP_H)
    b = ring(lambda t: 0.13, CAP_H - 0.009)
    c = ring(crimp, 0.006)
    d = ring(lambda t: crimp(t) - 0.014, 0.0)
    verts.append(Vector((0, 0, 0.012)))
    bot = len(verts) - 1
    for i in range(n):
        j = (i + 1) % n
        faces.append((0, a + i, a + j))
        for (r0, r1) in ((a, b), (b, c), (c, d)):
            faces.append((r0 + i, r1 + i, r1 + j, r0 + j))
        faces.append((d + i, bot, d + j))
    g = Geom(verts, faces, [0.0] * len(verts))

    def dent(v):
        dd = ((v.x - 0.055) ** 2 + (v.y + 0.035) ** 2) ** 0.5
        if v.z > CAP_H - 0.012 and dd < 0.05:
            v.z -= 0.014 * (1 - dd / 0.05) ** 2
        return v
    g.deform(dent)
    return g


def geometry(B):
    # ---------------- shell: the bottle cap, with a cream ring printed on top
    cap = bottle_cap().xform(CAP_C, CAP_ROT)
    B.add(cap, "shell", "shell", label="cap")
    ring = torus((0, 0, CAP_H + 0.001), R=0.08, r=0.016, rz=0.0025, seg=(20, 4), e=0.4)
    B.add(ring.xform(CAP_C, CAP_ROT), "cap_ring", "shell", label="cap_ring")
    dot = ellipsoid((0, 0, CAP_H + 0.002), (0.035, 0.035, 0.004), seg=(10, 3))
    B.add(dot.xform(CAP_C, CAP_ROT), "shell_rim", "shell", label="cap_dot")

    # ---------------- body, mouth
    B.add(ellipsoid(BODY_C, BODY_R, seg=(12, 7)), "skin", "body", label="body")
    B.add(ellipsoid(BODY_C + Vector((0, 0, -0.014)), (0.085, 0.075, 0.05), seg=(10, 4)), "skin_dark", "body",
          label="belly")
    pts = [(u * 0.032, -0.028 + 0.012 * u * u) for u in [-1 + 2 * i / 8 for i in range(9)]]
    B.add(band_decal(BODY_C, BODY_R, pts, 0.0045, out=0.002, depth=0.012, taper=0.4), "mouth", "body",
          label="mouth")

    for side, s in (("L", 1), ("R", -1)):
        def m(v):
            return Vector((s * v.x, v.y, v.z))
        # ---------------- eye stalks
        B.add(tube([m(EYE_BASE), m(EYE_BASE + Vector((0.004, -0.01, 0.06))), m(EYE_C + Vector((0, 0.004, -0.028)))],
                   [0.013, 0.009], seg=5, caps=("flat", "flat")), "skin", f"eye.{side}", label="stalk")
        eye(B, m(EYE_C), EYE_R, (s * 0.35, -1.0, 0.2), f"eye.{side}", pupil=0.5, flat=0.5, seg=(9, 6),
            hl_size=0.22, hl_side=s)
        # ---------------- pincer arm and claw
        B.add(tube([m(SHO), m(ELB), m(WRI)], [0.014, 0.011], seg=5, cap_rings=1), "skin", f"arm.{side}",
              label="arm")
        claw_c = WRI + Vector((0.003, -0.033, 0.01))
        B.add(ellipsoid(m(claw_c), (0.021, 0.037, 0.016), seg=(8, 5), rot=(-10, 0, 0)), "skin", f"claw.{side}",
              label="claw")
        B.add(ellipsoid(m(claw_c + Vector((0, -0.033, -0.003))), (0.011, 0.015, 0.01), seg=(6, 3)), "tip",
              f"claw.{side}", label="claw_tip")
        jaw_c = WRI + Vector((0.003, -0.03, -0.012))
        B.add(ellipsoid(m(jaw_c), (0.014, 0.03, 0.009), seg=(6, 4), rot=(8, 0, 0)), "skin_dark", f"jaw.{side}",
              label="jaw")
        # ---------------- legs
        for (nm, y, ang) in LEGS:
            hip, knee, foot = leg_points(s, y, ang)
            B.add(tube([hip - (knee - hip).normalized() * 0.01, knee], [0.015, 0.013], seg=6, caps=("flat", "flat")),
                  "skin", f"leg_{nm}_up.{side}", label="leg")
            B.add(ellipsoid(knee, (0.017,) * 3, seg=(6, 4)), "skin_dark", f"leg_{nm}_up.{side}", label="knee")
            B.add(tube([knee, foot + Vector((0, 0, 0.008))], [0.012, 0.008], seg=6, caps=("flat", "flat")), "skin",
                  f"leg_{nm}_lo.{side}", label="leg")
            B.add(ellipsoid(foot, (0.012, 0.012, 0.013), seg=(6, 3)), "tip", f"leg_{nm}_lo.{side}", label="foot")


BONES = [
    ("root", (0, 0, 0), (0, 0.1, 0), None),
    ("body", (0, 0.01, 0.06), (0, 0.01, 0.15), "root"),
    ("shell", (0, 0.02, 0.14), (0, 0.02, 0.22), "body"),
]
for _side, _s in (("L", 1), ("R", -1)):
    def _m(v, s=_s):
        return (s * v[0], v[1], v[2])
    BONES += [
        (f"eye.{_side}", _m(EYE_BASE), _m(EYE_C), "body"),
        (f"arm.{_side}", _m(SHO), _m(WRI), "body"),
        (f"claw.{_side}", _m(WRI), _m(WRI + Vector((0, -0.07, 0.01))), f"arm.{_side}"),
        (f"jaw.{_side}", _m(WRI + Vector((0, 0, -0.008))), _m(WRI + Vector((0, -0.06, -0.02))), f"claw.{_side}"),
    ]
    for (_nm, _y, _ang) in LEGS:
        _hip, _knee, _foot = leg_points(_s, _y, _ang)
        BONES += [
            (f"leg_{_nm}_up.{_side}", tuple(_hip), tuple(_knee), "root"),
            (f"leg_{_nm}_lo.{_side}", tuple(_knee), tuple(_foot), f"leg_{_nm}_up.{_side}"),
        ]

TRIPOD_A = {("f", "L"), ("m", "R"), ("b", "L")}


def idle(p):
    P = {}
    breath = sn(p, 2)
    P["body"] = {"loc": (0, 0, 0.0025 * breath), "rot": (1.5 * sn(p, 1, 0.1), 2.0 * sn(p, 1, 0.35), 0)}
    P["shell"] = {"rot": (-1.5 * sn(p, 2, 0.15), 1.5 * sn(p, 1, 0.5), 0)}
    # eye stalks swivel independently, looking around
    P["eye.L"] = {"rot": [((0, 0, 1), 30 * sn(p, 1)), ((1, 0, 0), 6 * sn(p, 2, 0.2))]}
    P["eye.R"] = {"rot": [((0, 0, 1), -28 * sn(p, 1, 0.3)), ((1, 0, 0), 6 * sn(p, 2, 0.45))]}
    # the right pincer comes up and snips twice in the second half of the loop
    lift = max(0.0, -sn(p, 1)) ** 0.6           # 0 in the first half, up in the second
    snip = max(0.0, sn(p, 4)) * lift if p >= 0.5 else 0.0
    P["arm.R"] = {"rot": (-22 * lift, 0, -10 * lift)}
    P["claw.R"] = {"rot": (-14 * snip, 0, 0)}
    P["jaw.R"] = {"rot": (34 * snip, 0, 0)}
    P["arm.L"] = {"rot": (-4 * sn(p, 1, 0.25), 0, 3 * sn(p, 2))}
    P["claw.L"] = {"rot": (0, 0, 0)}
    P["jaw.L"] = {"rot": (6 * max(0.0, sn(p, 2, 0.6)), 0, 0)}
    # a little foot tap from the front left leg
    tap = max(0.0, sn(p, 2, 0.1)) ** 2 if p < 0.5 else 0.0
    P["leg_f_up.L"] = {"rot": [((0, 1, 0), -14 * tap)]}
    return P


SW, LF = 20.0, 26.0


def walk(p):
    P = {}
    # body bobs twice a cycle (once per tripod) and rocks side to side
    P["body"] = {"loc": (0, 0, 0.005 * max(0.0, cs(p, 2))), "rot": (2.0 * sn(p, 2, 0.25), 4.0 * sn(p), 0)}
    P["shell"] = {"rot": (-3.0 * sn(p, 2, 0.1), -3.0 * sn(p, 1, 0.1), 0)}
    P["eye.L"] = {"rot": [((1, 0, 0), 10 * sn(p, 2, 0.35)), ((0, 0, 1), -6 * sn(p))]}
    P["eye.R"] = {"rot": [((1, 0, 0), 10 * sn(p, 2, 0.4)), ((0, 0, 1), -6 * sn(p, 1, 0.05))]}
    for side, s in (("L", 1), ("R", -1)):
        P[f"arm.{side}"] = {"rot": (-14 + 6 * sn(p, 2, 0.3), 0, 0)}
        P[f"claw.{side}"] = {"rot": (-4 * max(0.0, sn(p, 2, 0.2)), 0, 0)}
        P[f"jaw.{side}"] = {"rot": (10 * max(0.0, sn(p, 2, 0.2)), 0, 0)}
        for (nm, _y, _a) in LEGS:
            q = p if (nm, side) in TRIPOD_A else p + 0.5
            sweep = -cs(q)                         # -1 back .. +1 forward; forward while lifted
            lift = max(0.0, sn(q))
            P[f"leg_{nm}_up.{side}"] = {"rot": [((0, 0, 1), -s * SW * sweep), ((0, 1, 0), -s * LF * lift)]}
            P[f"leg_{nm}_lo.{side}"] = {"rot": [((0, 1, 0), s * 12 * lift)]}
    return P


# ------------------------------------------------------------------ previews

def set_action(rig, name):
    ad = rig.animation_data
    act = bpy.data.actions[name]
    ad.action = act
    ad.action_slot = act.slots[0]


def strip(rig, cam, name, frames, az, el, dist, target, out, w=300, h=300):
    set_action(rig, name)
    paths = []
    for f in frames:
        bpy.context.scene.frame_set(f)
        CP.place_camera(cam, target, az, el, dist, lens=50)
        pth = os.path.join(TMP, f"{CID}_{name}_{az:.0f}_{f:02d}.png")
        CP.render(pth, w, h, samples=16)
        paths.append(pth)
    CP.hstrip(paths, out)


def previews():
    sc = bpy.context.scene
    cam = sc.camera
    exp = bpy.data.collections["Export"]
    rig = next(o for o in exp.all_objects if o.type == "ARMATURE")
    H = 0.3
    # close three-quarter
    set_action(rig, "Idle")
    sc.frame_set(1)
    CP.place_camera(cam, (0, -0.01, H * 0.45), 32, 22, H * 3.3, lens=50)
    CP.render(os.path.join(L.PREVIEW_DIR, CID + ".png"), 640, 640)
    # walk strip from the side, and a top view to check the tripods (scratch)
    strip(rig, cam, "Walk", [1, 3, 5, 7, 9, 11], 75, 18, H * 3.4, (0, -0.01, H * 0.4),
          os.path.join(L.PREVIEW_DIR, CID + "_walk.png"))
    strip(rig, cam, "Walk", [1, 4, 7, 10], 0, 89, H * 3.4, (0, 0, 0), os.path.join(TMP, CID + "_walk_top.png"))
    strip(rig, cam, "Idle", [1, 9, 17, 29, 33, 41], 20, 15, H * 3.3, (0, -0.02, H * 0.45),
          os.path.join(TMP, CID + "_idle.png"))
    # game distance: a few scuttlers around a toad for scale
    with bpy.data.libraries.load(os.path.join(L.CHAR_DIR, "toad.blend"), link=False) as (src, dst):
        dst.collections = ["Export"]
    toad = dst.collections[0]
    toad.name = "ref_toad"
    sc.collection.children.link(toad)
    trig = next(o for o in toad.all_objects if o.type == "ARMATURE")
    trig.location = (-0.9, 0.5, 0)
    tw = next(t.strips[0].action for t in trig.animation_data.nla_tracks if t.name == "Walk")
    trig.animation_data.action = tw
    trig.animation_data.action_slot = tw.slots[0]
    mesh = next(o for o in exp.all_objects if o.type == "MESH")
    set_action(rig, "Walk")
    for i, (x, y, rz) in enumerate(((0.7, -0.3, 30), (0.4, 0.6, -60), (1.1, 0.3, 120))):
        r2 = rig.copy()
        r2.location = (x, y, 0)
        r2.rotation_euler = (0, 0, math.radians(rz))
        m2 = mesh.copy()
        m2.parent = r2
        m2.modifiers["Armature"].object = r2
        bpy.data.collections["Preview"].objects.link(r2)
        bpy.data.collections["Preview"].objects.link(m2)
    sc.frame_set(4)
    CP.place_camera(cam, (0.1, 0.1, 0.3), 40, 40, 14.0, lens=50)
    CP.render(os.path.join(L.PREVIEW_DIR, CID + "_game.png"), 720, 480)


if __name__ == "__main__":
    L.build_character(CID, geometry, BONES, idle, walk, MATS, idle_frames=48, walk_frames=12, idle_keys=24,
                      walk_keys=12)
    previews()   # renders only; the .blend was saved above and is not saved again
