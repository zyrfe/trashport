# ONE-TIME BOOTSTRAP GENERATOR for assets/blend/characters/axolotl.blend.
# Re-running this script OVERWRITES axolotl.blend and destroys any manual edits
# made to it in Blender. The .blend is the source of truth; this is kept only
# for reference.
#
#   Blender -b --python characters_axolotl.py
#
# Pink axolotl clerk: wide grinning head, three gill stalks per side, tail,
# teal shirt, cream apron, dark trousers, rust boots. ~1.5 m tall.

import math
import os
import sys

from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import characters_lib as L  # noqa: E402
from characters_lib import (cs, sn, ellipsoid, tube, torus, decal, band_decal, grin2d,  # noqa: E402
                            ellipse2d, eye, surface_point, ellipsoid_normal, chain_weights, aim)

CID = "axolotl"

MATS = {
    "skin": ("#F28DB2", {"rough": 0.55}),
    "skin_light": ("#F9C6D6", {"rough": 0.6}),
    "gill": ("#EA5F93", {"rough": 0.5}),
    "gill_tip": ("#B82A60", {"rough": 0.5}),
    "blush": ("#EE6A97", {"rough": 0.6}),
    "mouth": ("#5A1C38", {"rough": 0.4}),
    "tongue": ("#FF8AA8", {"rough": 0.45}),
    "eye_white": ("#FAF7F2", {"rough": 0.25}),
    "pupil": ("#17121C", {"rough": 0.15}),
    "highlight": ("#FFFFFF", {"rough": 0.1}),
    "shirt": (L.PALETTE["teal"], {"rough": 0.7}),
    "apron": (L.PALETTE["cream"], {"rough": 0.75}),
    "trousers": (L.PALETTE["metal"], {"rough": 0.8}),
    "boots": (L.PALETTE["rust"], {"rough": 0.6}),
    "sole": ("#2E3036", {"rough": 0.8}),
    "rag": (L.PALETTE["neon_red"], {"rough": 0.7}),
}

# key joints (left side; mirrored)
HIP = Vector((0.1, 0.0, 0.56))
KNEE = Vector((0.105, -0.01, 0.31))
ANKLE = Vector((0.11, 0.0, 0.1))
SHO = Vector((0.205, 0.01, 0.97))
ELB = Vector((0.275, 0.02, 0.77))
WRI = Vector((0.3, -0.02, 0.58))

HEAD_C = Vector((0.0, -0.03, 1.215))
HEAD_R = (0.3, 0.24, 0.188)
TORSO_C = Vector((0.0, 0.0, 0.83))
TORSO_R = (0.195, 0.155, 0.25)

# gill stalks: (root direction from head centre, stalk direction, length)
GILLS = [
    ((0.80, 0.45, 0.55), (0.50, 0.42, 0.75), 0.25),
    ((0.92, 0.45, 0.12), (0.78, 0.55, 0.22), 0.25),
    ((0.88, 0.42, -0.30), (0.78, 0.52, -0.28), 0.2),
]

TAIL_PTS = [(0, 0.10, 0.56), (0.0, 0.24, 0.46), (0.04, 0.35, 0.31), (0.11, 0.41, 0.17), (0.2, 0.43, 0.1)]


def gill_root(i):
    d, _, _ = GILLS[i]
    return surface_point(HEAD_C, HEAD_R, d) - Vector(d).normalized() * 0.02


def gill_path(i):
    d, sd, ln = GILLS[i]
    r0 = gill_root(i)
    sd = Vector(sd).normalized()
    up = Vector((0, 0, 1))
    pts = [r0, r0 + sd * ln * 0.35, r0 + sd * ln * 0.7 + up * ln * 0.06, r0 + sd * ln + up * ln * 0.16]
    return pts


def geometry(B):
    # ---------------- legs / boots ----------------
    B.add_sym(tube([HIP + Vector((0, 0, 0.02)), KNEE], [0.088, 0.074], seg=10), "trousers", "upper_leg.L",
              label="leg")
    B.add_sym(tube([KNEE, ANKLE + Vector((0, 0, 0.06))], [0.074, 0.068], seg=10), "trousers", "lower_leg.L",
              label="leg")
    B.add_sym(tube([(ANKLE.x, 0.0, 0.08), (ANKLE.x, 0.0, 0.19)], [0.066, 0.064], seg=10,
                   caps=("flat", "flat")), "boots", "lower_leg.L", label="boot")
    B.add_sym(ellipsoid((ANKLE.x + 0.005, -0.045, 0.07), (0.078, 0.13, 0.062), seg=(12, 8), e=(0.7, 0.8),
                        deform=lambda v: v + Vector((0, 0, 0.02 * max(0, -v.y / 0.13)))),
              "boots", "foot.L", label="boot")
    B.add_sym(ellipsoid((ANKLE.x + 0.005, -0.045, 0.017), (0.084, 0.136, 0.018), seg=(12, 4), e=(0.4, 0.7)),
              "sole", "foot.L", label="sole")

    # ---------------- pelvis / torso ----------------
    B.add(ellipsoid((0, 0.01, 0.6), (0.19, 0.155, 0.13), seg=(14, 8)), "trousers", "hips", label="pelvis")
    B.add(ellipsoid(TORSO_C, TORSO_R, seg=(16, 10)), "shirt", "spine", label="torso")
    # apron bib on the chest (conforms to torso)
    bib = [(-0.115, 0.67), (0.0, 0.66), (0.115, 0.67), (0.125, 0.86), (0.105, 0.96), (0.0, 0.965), (-0.105, 0.96), (-0.125, 0.86)]
    bib = [(x, z - TORSO_C.z) for x, z in bib]
    B.add(decal(TORSO_C, TORSO_R, [(x, z) for x, z in bib], rings=3, out=0.006, depth=0.03, max_edge=0.05), "apron", "spine",
          label="bib")
    # apron straps over the shoulders
    for sx in (1, -1):
        B.add(tube([(sx * 0.1, -0.13, 0.95), (sx * 0.12, -0.07, 1.06), (sx * 0.13, 0.08, 1.05),
                    (sx * 0.11, 0.15, 0.92)], [0.018], seg=5, smooth=2, up=(0, -1, 0)), "apron", "spine",
              label="strap")
    # waist tie
    B.add(torus((0, 0.0, 0.66), 0.19, 0.022, seg=(20, 4), scale=(1.03, 0.85, 1.0), e=0.7), "apron", "hips",
          label="tie")
    B.add(ellipsoid((0.0, 0.15, 0.66), (0.05, 0.03, 0.035), seg=(10, 6)), "apron", "hips", label="bow")
    # apron skirt (hangs from waist, flares forward)
    def skirt_def(v):
        v = v.copy()
        h = (0.14 - v.z) / 0.28  # 0 at top, 1 at bottom
        v.y += 3.2 * v.x * v.x - 0.05 * h
        v.x *= 1.0 + 0.12 * h
        return v
    B.add(ellipsoid((0, -0.165, 0.52), (0.2, 0.02, 0.14), seg=(16, 8), e=(0.25, 0.3), deform=skirt_def),
          "apron", "hips", label="skirt")
    # pocket
    B.add(ellipsoid((0.0, -0.215, 0.5), (0.075, 0.012, 0.05), seg=(10, 6), e=(0.3, 0.3),
                    deform=lambda v: v + Vector((0, 3.0 * v.x * v.x, 0))), "apron", "hips", label="pocket")
    # rag tucked in the tie at the right hip
    B.add(ellipsoid((-0.205, 0.0, 0.57), (0.02, 0.065, 0.11), seg=(8, 6), rot=(0, 6, 8)),
          "rag", "hips", label="rag")

    # ---------------- arms ----------------
    B.add_sym(tube([SHO, ELB], [0.072, 0.066], seg=10), "shirt", "upper_arm.L", label="arm")
    d = (ELB - SHO).normalized()
    B.add_sym(torus(ELB - d * 0.035, 0.062, 0.022, seg=(12, 4), rot=aim(d)), "shirt", "upper_arm.L", label="cuff")
    B.add_sym(tube([ELB, WRI], [0.05, 0.044], seg=10), "skin", "lower_arm.L", label="forearm")
    hand_c = WRI + Vector((0.005, -0.01, -0.05))
    B.add_sym(ellipsoid(hand_c, (0.05, 0.042, 0.062), seg=(10, 6), rot=(0, -8, 0)), "skin", "lower_arm.L",
              label="hand")
    B.add_sym(ellipsoid(hand_c + Vector((-0.03, -0.035, 0.012)), (0.02, 0.02, 0.034), seg=(6, 5), rot=(-25, 30, 0)),
              "skin", "lower_arm.L", label="thumb")
    for k, dx in enumerate((-0.025, 0.0, 0.025)):
        B.add_sym(ellipsoid(hand_c + Vector((dx + 0.008, -0.012, -0.055)), (0.016, 0.018, 0.025), seg=(6, 4)),
                  "skin", "lower_arm.L", label="finger")

    # ---------------- head ----------------
    B.add(ellipsoid(HEAD_C, HEAD_R, seg=(22, 14)), "skin", "head", label="head")
    # lighter chin / throat
    B.add(decal(HEAD_C, HEAD_R, ellipse2d(0, -0.14, 0.18, 0.075, n=14), view=(0, -0.35, -1), rings=2,
                out=0.002, depth=0.02), "skin_light", "head", label="chin")
    # grin
    hz = 1.165 - HEAD_C.z
    B.add(decal(HEAD_C, HEAD_R, grin2d(0, hz, 0.16, 0.08, corner_lift=0.02, n=12, top_sag=0.006),
                rings=2, out=0.004, depth=0.03), "mouth", "head", label="mouth")
    B.add(decal(HEAD_C, HEAD_R, ellipse2d(0, hz - 0.055, 0.07, 0.028, n=12), rings=2, out=0.0065, depth=0.01),
          "tongue", "head", label="tongue")
    # cheeks
    for sx in (1, -1):
        B.add(decal(HEAD_C, HEAD_R, ellipse2d(sx * 0.205, 1.175 - HEAD_C.z, 0.042, 0.026, n=12),
                    view=(sx * 0.55, -1, 0), rings=1, out=0.003, depth=0.015), "blush", "head", label="blush")
    # eyes
    for sx in (1, -1):
        dirn = Vector((sx * 0.62, -0.75, 0.32))
        p = surface_point(HEAD_C, HEAD_R, dirn)
        nrm = ellipsoid_normal(HEAD_C, HEAD_R, p)
        look = (nrm + Vector((-sx * 0.35, -0.6, 0.05))).normalized()
        eye(B, p - nrm * 0.019, 0.051, look, "head", pupil=0.78, flat=0.5, hl_size=0.24, hl_side=sx)

    # ---------------- gills ----------------
    for i in range(3):
        pts = gill_path(i)
        bone = f"gill.L.{i + 1}"
        # core rib
        B.add_sym(tube(pts, [0.026, 0.02, 0.014, 0.009], seg=5, smooth=2, cap_rings=1), "gill_tip", bone,
                  label="gill")
        # flat scalloped frond around the rib, broad side facing up/out
        path = L.catmull(pts, 5)
        n = len(path)
        tng = (path[-1] - path[0]).normalized()
        face_n = Vector((0.15, -0.25, 1.0)).normalized()
        wide = face_n.cross(tng).normalized()
        radii = []
        for k in range(n):
            t = k / (n - 1)
            env = 0.02 + 0.056 * math.sin(math.pi * min(1.0, t * 1.12)) ** 0.8
            scal = 0.6 + 0.4 * abs(math.sin(math.pi * 3.5 * t)) ** 0.7
            radii.append((env * scal, 0.015))
        B.add_sym(tube(path, radii, seg=6, up=wide, cap_rings=1), "gill", bone, label="frond")

    # ---------------- tail ----------------
    tw = chain_weights(["tail.1", "tail.2"], overlap=0.25)
    B.add(tube(TAIL_PTS, [(0.10, 0.075), (0.105, 0.06), (0.085, 0.042), (0.055, 0.025), (0.02, 0.01)],
               seg=10, smooth=3, up=(0, 0, 1)), "skin", wfn=tw, label="tail")


BONES = [
    ("root", (0, 0, 0), (0, 0.25, 0), None),
    ("hips", (0, 0, 0.56), (0, 0, 0.72), "root"),
    ("spine", (0, 0, 0.68), (0, 0, 1.0), "hips"),
    ("head", (0, 0, 1.03), (0, 0, 1.38), "spine"),
    ("tail.1", TAIL_PTS[0], TAIL_PTS[2], "hips"),
    ("tail.2", TAIL_PTS[2], TAIL_PTS[4], "tail.1"),
]
for side, sx in (("L", 1), ("R", -1)):
    m = lambda v: (sx * v[0], v[1], v[2])
    BONES += [
        (f"upper_arm.{side}", m(SHO), m(ELB), "spine"),
        (f"lower_arm.{side}", m(ELB), m(WRI), f"upper_arm.{side}"),
        (f"upper_leg.{side}", m(HIP), m(KNEE), "hips"),
        (f"lower_leg.{side}", m(KNEE), m(ANKLE), f"upper_leg.{side}"),
        (f"foot.{side}", m(ANKLE), m(ANKLE + Vector((0, -0.14, -0.05))), f"lower_leg.{side}"),
    ]
    for i in range(3):
        pts = gill_path(i)
        BONES.append((f"gill.{side}.{i + 1}", m(pts[0]), m(pts[0] + (pts[2] - pts[0]) * 0.8), "head"))


def gill_flap(i, side):
    # +Y world tips a +X-pointing stalk down; mirror for the right side
    return 1 if side == "L" else -1


L1 = (KNEE - HIP).length
L2 = (ANKLE - KNEE).length


def idle(p):
    P = {}
    breath = sn(p)
    sway = 1.8 * sn(p, 1, 0.1)
    P["hips"] = {"loc": (0, 0, 0.004 * (1 + breath)), "rot": (0, sway, 0)}
    for s, sx in (("L", 1), ("R", -1)):
        P[f"upper_leg.{s}"] = {"rot": (0, -sway, 0)}
    P["spine"] = {"rot": (-1.5 * breath, -1.0 * sn(p, 1, 0.1), 1.5 * sn(p, 1, 0.3))}
    P["head"] = {"rot": (2.0 * sn(p, 1, 0.6), 3.5 * sn(p, 1, 0.35), -3.0 * sn(p, 1, 0.15))}
    for s, sx in (("L", 1), ("R", -1)):
        P[f"upper_arm.{s}"] = {"rot": (2.5 * sn(p, 1, 0.2), sx * -2.0 * (0.5 + 0.5 * breath), 0)}
        P[f"lower_arm.{s}"] = {"rot": (-6 - 3 * sn(p, 1, 0.3), 0, 0)}
        for i in range(3):
            f = gill_flap(i, s)
            P[f"gill.{s}.{i + 1}"] = {"rot": (6 * sn(p, 3, 0.18 * i), f * 9 * sn(p, 3, 0.18 * i + 0.1),
                                              sx * 4 * sn(p, 3, 0.18 * i + 0.3))}
    P["tail.1"] = {"rot": (2 * breath, 0, 7 * sn(p))}
    P["tail.2"] = {"rot": (3 * sn(p, 1, -0.1), 0, 10 * sn(p, 1, -0.15))}
    return P


def walk(p):
    P = {}
    amp = 28.0
    legs = {}
    for s, sgn in (("L", 1), ("R", -1)):
        c = sgn * cs(p)                  # +1 when this leg is fully forward
        swing = max(0.0, -sgn * sn(p))   # 0..1 during this leg's swing phase
        a1 = -amp * c - 6 * swing
        a2 = 6 + 58 * swing ** 1.3
        legs[s] = (a1, a2, c, swing)
    bob = L.planted_bob([(v[0], v[1]) for v in legs.values()], L1, L2) + 0.01 * max(0.0, -cs(p, 2))
    roll = 3.0 * sn(p)
    P["hips"] = {"loc": (0, 0, bob), "rot": (0, roll, -7 * cs(p))}
    P["spine"] = {"rot": (5 + 2 * cs(p, 2), -2.0 * sn(p), 9 * cs(p))}
    P["head"] = {"rot": (-4 - 2.5 * cs(p, 2, 0.08), 0, -3 * cs(p))}
    for s, sgn in (("L", 1), ("R", -1)):
        a1, a2, c, swing = legs[s]
        P[f"upper_leg.{s}"] = {"rot": (a1, -roll, 0)}
        P[f"lower_leg.{s}"] = {"rot": (a2, 0, 0)}
        # keep the boot level in stance, toe hangs in swing, toe lifts before heel strike
        P[f"foot.{s}"] = {"rot": (-(a1 + a2) + 14 * swing - 10 * max(0.0, c) ** 2, 0, 0)}
        P[f"upper_arm.{s}"] = {"rot": (24 * c, -sgn * 4, 0)}
        P[f"lower_arm.{s}"] = {"rot": (-16 - 18 * max(0.0, -c), 0, 0)}
        for i in range(3):
            f = gill_flap(i, s)
            P[f"gill.{s}.{i + 1}"] = {"rot": (4 * cs(p, 2, 0.15 + 0.1 * i), f * 10 * cs(p, 2, 0.2 + 0.12 * i), 0)}
    P["tail.1"] = {"rot": (3 * cs(p, 2, 0.1), 0, 10 * sn(p))}
    P["tail.2"] = {"rot": (4 * cs(p, 2, 0.2), 0, 14 * sn(p, 1, -0.12))}
    return P


if __name__ == "__main__":
    L.build_character(CID, geometry, BONES, idle, walk, MATS)
