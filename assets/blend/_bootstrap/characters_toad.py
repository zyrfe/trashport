# ONE-TIME BOOTSTRAP GENERATOR for assets/blend/characters/toad.blend.
# Re-running this script OVERWRITES toad.blend and destroys any manual edits
# made to it in Blender. The .blend is the source of truth; this is kept only
# for reference.
#
#   Blender -b --python characters_toad.py
#
# Squat, wide, warty olive toad: no neck, huge mouth, bulging eyes on top of
# the head, throat pouch, bowed legs, big webbed feet, overalls. ~1.3 m tall.

import math
import os
import random
import sys

from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import characters_lib as L  # noqa: E402
from characters_lib import (cs, sn, ellipsoid, tube, torus, decal, band_decal, ellipse2d, eye,  # noqa: E402
                            surface_point, ellipsoid_normal, aim)

CID = "toad"

MATS = {
    "skin": ("#8C9C45", {"rough": 0.6}),
    "wart": ("#6B7E33", {"rough": 0.7}),
    "belly": ("#E7DCA3", {"rough": 0.6}),
    "mouth": ("#3E2A22", {"rough": 0.5}),
    "eye_white": ("#FAF7EC", {"rough": 0.25}),
    "iris": ("#E0A92E", {"rough": 0.3}),
    "pupil": ("#141210", {"rough": 0.15}),
    "highlight": ("#FFFFFF", {"rough": 0.1}),
    "overalls": (L.PALETTE["metal"], {"rough": 0.8}),
    "shirt": (L.PALETTE["rust"], {"rough": 0.7}),
    "button": (L.PALETTE["hazard"], {"rough": 0.35, "metal": 0.6}),
    "pocket": ("#5B606B", {"rough": 0.8}),
}

HIP = Vector((0.15, 0.02, 0.36))
KNEE = Vector((0.23, -0.05, 0.21))
ANKLE = Vector((0.24, -0.03, 0.075))
SHO = Vector((0.29, 0.0, 0.76))
ELB = Vector((0.37, -0.05, 0.6))
WRI = Vector((0.39, -0.1, 0.46))

BODY_C = Vector((0.0, 0.02, 0.6))
BODY_R = (0.33, 0.28, 0.33)
HEAD_C = Vector((0.0, -0.05, 0.97))
HEAD_R = (0.31, 0.27, 0.18)
EYE_SOCKET = Vector((0.15, -0.1, 1.1))


def geometry(B):
    rnd = random.Random(7)
    # ---------------- legs / feet ----------------
    kd = (KNEE - HIP).normalized()
    B.add_sym(tube([HIP, KNEE + kd * 0.045], [0.1, 0.1], seg=10, caps=("round", "flat")), "overalls",
              "upper_leg.L", label="leg")
    B.add_sym(torus(KNEE + kd * 0.03, 0.088, 0.022, seg=(12, 4), rot=aim(kd)), "overalls", "upper_leg.L",
              label="cuff")
    B.add_sym(tube([KNEE, ANKLE + Vector((0, 0, 0.03))], [0.07, 0.062], seg=10), "skin", "lower_leg.L",
              label="leg")
    # big flat webbed foot: pad + three toes splayed forward/outward
    fc = Vector((ANKLE.x + 0.02, ANKLE.y - 0.06, 0.03))
    B.add_sym(ellipsoid(fc, (0.1, 0.12, 0.03), seg=(12, 6)), "skin", "foot.L", label="foot")
    for k, ang in enumerate((-28, 0, 28)):
        a = math.radians(ang + 8)
        d = Vector((math.sin(a), -math.cos(a), 0.0))
        p0 = fc + d * 0.04 + Vector((0, 0, 0.0))
        p1 = fc + d * 0.15 + Vector((0, 0, -0.005))
        B.add_sym(tube([p0, p1], [(0.024, 0.02), (0.02, 0.018)], seg=5, up=(0, 0, 1), cap_rings=1), "skin",
                  "foot.L", label="toe")
        B.add_sym(ellipsoid(p1 + d * 0.012 + Vector((0, 0, 0.003)), (0.03, 0.03, 0.022), seg=(6, 4)), "skin",
                  "foot.L", label="toe")

    # ---------------- body ----------------
    B.add(ellipsoid(BODY_C, BODY_R, seg=(18, 10)), "skin", "spine", label="body")
    # belly patch (shows above the overalls bib)
    B.add(decal(BODY_C, BODY_R, ellipse2d(0, 0.05, 0.2, 0.2, n=16), rings=3, out=0.003, depth=0.03,
                max_edge=0.06), "belly", "spine", label="belly")
    # overalls trousers: a shell around the lower body, cut flat at the waist
    def pants(v):
        v = v.copy()
        if v.z > -0.04:
            v.z = -0.04
        return v
    B.add(ellipsoid(BODY_C + Vector((0, 0, -0.03)), (0.345, 0.295, 0.34), seg=(20, 10), deform=pants),
          "overalls", "hips", label="pants")
    # bib + straps + buttons
    bib = [(-0.15, -0.08), (0.15, -0.08), (0.14, 0.1), (0.12, 0.17), (-0.12, 0.17), (-0.14, 0.1)]
    B.add(decal(BODY_C, BODY_R, bib, rings=3, out=0.012, depth=0.03, max_edge=0.05), "overalls", "spine",
          label="bib")
    B.add(decal(BODY_C, BODY_R, [(x * 0.5, y * 0.55 - 0.0) for x, y in bib], rings=2, out=0.016, depth=0.01,
                max_edge=0.05), "pocket", "spine", label="pocket")
    for sx in (1, -1):
        top = surface_point(BODY_C, BODY_R, (sx * 0.38, -0.75, 0.62))
        B.add(tube([top + Vector((0, -0.01, 0)), Vector((sx * 0.16, -0.12, 0.93)), Vector((sx * 0.17, 0.12, 0.92)),
                    Vector((sx * 0.13, 0.26, 0.7))], [0.03], seg=5, smooth=2, up=(0, 0, 1)), "overalls", "spine",
              label="strap")
        B.add(ellipsoid(top + Vector((0, -0.02, -0.005)), (0.024, 0.014, 0.024), seg=(8, 5), rot=(15, 0, 0)),
              "button", "spine", label="button")
    # short-sleeved shirt shoulders
    for sx in (1, -1):
        pass

    # ---------------- arms ----------------
    B.add_sym(tube([SHO, ELB], [0.085, 0.075], seg=10), "skin", "upper_arm.L", label="arm")
    B.add_sym(tube([SHO + (SHO - ELB).normalized() * 0.01, SHO + (ELB - SHO) * 0.55], [0.112, 0.104], seg=10,
                   caps=("round", "flat")), "shirt", "upper_arm.L", label="sleeve")
    B.add_sym(tube([ELB, WRI], [0.07, 0.06], seg=10), "skin", "lower_arm.L", label="forearm")
    hand = WRI + Vector((0.01, -0.03, -0.045))
    B.add_sym(ellipsoid(hand, (0.06, 0.05, 0.05), seg=(10, 6)), "skin", "lower_arm.L", label="hand")
    for k, ang in enumerate((-35, 0, 35)):
        a = math.radians(ang)
        d = Vector((math.sin(a) * 0.6, -0.35, -math.cos(a))).normalized()
        tip = hand + d * 0.075
        B.add_sym(tube([hand + d * 0.02, tip], [0.02, 0.018], seg=5, cap_rings=1), "skin", "lower_arm.L",
                  label="finger")
        B.add_sym(ellipsoid(tip, (0.024, 0.024, 0.02), seg=(6, 4)), "skin", "lower_arm.L", label="finger")
    B.add_sym(ellipsoid(hand + Vector((-0.04, -0.035, 0.01)), (0.022, 0.022, 0.035), seg=(8, 5), rot=(-30, 30, 0)),
              "skin", "lower_arm.L", label="thumb")

    # ---------------- head ----------------
    B.add(ellipsoid(HEAD_C, HEAD_R, seg=(22, 14)), "skin", "head", label="head")
    # pale jaw under the mouth
    B.add(decal(HEAD_C, HEAD_R, ellipse2d(0, -0.12, 0.24, 0.07, n=18), view=(0, -0.45, -1), rings=2,
                out=0.002, depth=0.03, max_edge=0.05), "belly", "head", label="jaw")
    # huge mouth line, slight smirk
    pts = []
    for i in range(15):
        u = -1 + 2 * i / 14
        pts.append((u * 0.27, -0.035 + 0.035 * u * u + 0.006 * u))
    B.add(band_decal(HEAD_C, HEAD_R, pts, 0.011, out=0.004, depth=0.03, taper=0.5), "mouth", "head",
          label="mouth")
    # nostrils
    for sx in (1, -1):
        B.add(decal(HEAD_C, HEAD_R, ellipse2d(sx * 0.045, 0.045, 0.012, 0.008, n=8), view=(0, -1, 0.5),
                    rings=1, out=0.003, depth=0.01), "mouth", "head", label="nostril")
    # throat pouch (own bone, pulses in Idle)
    B.add(ellipsoid((0, -0.16, 0.86), (0.17, 0.12, 0.085), seg=(14, 8)), "belly", "throat", label="pouch")
    # eye turrets with heavy lids
    for sx in (1, -1):
        sock = Vector((sx * EYE_SOCKET.x, EYE_SOCKET.y, EYE_SOCKET.z))
        B.add(ellipsoid(sock + Vector((0, 0.02, -0.03)), (0.1, 0.1, 0.085), seg=(10, 6)), "skin", "head",
              label="turret")
        ec = sock + Vector((sx * 0.01, -0.03, 0.02))
        er = 0.082
        look = Vector((sx * 0.25, -1.0, 0.15))
        eye(B, ec, er, look, "head", pupil=0.5, flat=0.5, pupil_shape=(1.35, 0.75), iris="iris", iris_size=1.4,
            hl_size=0.2, hl_side=sx)
        # upper lid: a skin cap over the top of the eyeball
        def lid(v):
            v = v.copy()
            if v.z < 0.0:
                v.z *= 0.15
            return v
        B.add(ellipsoid(ec + Vector((0, 0.005, 0.012)), (er * 1.1, er * 1.1, er * 1.0), seg=(10, 6),
                        rot=(-26, 0, 0), deform=lid), "skin", "head", label="lid")
    # warts on head top/back and shoulders
    for k in range(13):
        th = rnd.uniform(0, 2 * math.pi)
        z = rnd.uniform(0.15, 0.85)
        d = Vector((math.cos(th) * math.sqrt(1 - z * z), abs(math.sin(th)) * math.sqrt(1 - z * z) * 0.9 + 0.1, z))
        if abs(d.x) < 0.12 and d.y < 0.2:
            continue
        p = surface_point(HEAD_C, HEAD_R, d)
        n = ellipsoid_normal(HEAD_C, HEAD_R, p)
        r = rnd.uniform(0.018, 0.03)
        B.add(ellipsoid(p, (r, r, r * 0.6), seg=(6, 3), rot=aim(n)), "wart", "head", label="wart")
    for k in range(10):
        th = rnd.uniform(-0.2, math.pi + 0.2)
        z = rnd.uniform(0.25, 0.7)
        d = Vector((math.cos(th) * math.sqrt(1 - z * z), abs(math.sin(th)) * math.sqrt(1 - z * z) + 0.2, z))
        p = surface_point(BODY_C, BODY_R, d)
        n = ellipsoid_normal(BODY_C, BODY_R, p)
        r = rnd.uniform(0.02, 0.032)
        B.add(ellipsoid(p, (r, r, r * 0.6), seg=(6, 3), rot=aim(n)), "wart", "spine", label="wart")
    for sx in (1, -1):
        for k in range(2):
            p = surface_point(HEAD_C, HEAD_R, (sx * 0.9, -0.3 + 0.25 * k, 0.15 + 0.1 * k))
            n = ellipsoid_normal(HEAD_C, HEAD_R, p)
            B.add(ellipsoid(p, (0.02, 0.02, 0.012), seg=(6, 3), rot=aim(n)), "wart", "head", label="wart")


BONES = [
    ("root", (0, 0, 0), (0, 0.25, 0), None),
    ("hips", (0, 0, 0.36), (0, 0, 0.52), "root"),
    ("spine", (0, 0, 0.45), (0, 0, 0.84), "hips"),
    ("head", (0, -0.02, 0.86), (0, -0.02, 1.18), "spine"),
    ("throat", (0, -0.1, 0.9), (0, -0.2, 0.83), "head"),
]
for side, sx in (("L", 1), ("R", -1)):
    m = lambda v: (sx * v[0], v[1], v[2])
    BONES += [
        (f"upper_arm.{side}", m(SHO), m(ELB), "spine"),
        (f"lower_arm.{side}", m(ELB), m(WRI), f"upper_arm.{side}"),
        (f"upper_leg.{side}", m(HIP), m(KNEE), "hips"),
        (f"lower_leg.{side}", m(KNEE), m(ANKLE), f"upper_leg.{side}"),
        (f"foot.{side}", m(ANKLE), m(ANKLE + Vector((0.02, -0.16, -0.04))), f"lower_leg.{side}"),
    ]

L1 = (KNEE - HIP).length
L2 = (ANKLE - KNEE).length


def idle(p):
    P = {}
    breath = sn(p)
    P["hips"] = {"loc": (0, 0, 0.003 * (1 + breath)), "rot": (0, 1.2 * sn(p, 1, 0.2), 0)}
    for s in ("L", "R"):
        P[f"upper_leg.{s}"] = {"rot": (0, -1.2 * sn(p, 1, 0.2), 0)}
    P["spine"] = {"rot": (-2.0 * breath, 0, 1.5 * sn(p, 1, 0.4))}
    P["head"] = {"rot": (1.5 * sn(p, 1, 0.55), -2.5 * sn(p, 1, 0.3), -2.0 * sn(p, 1, 0.1))}
    # throat pouch: two quick gulps per loop
    puff = max(0.0, sn(p, 2)) ** 1.5
    P["throat"] = {"scale": (1 + 0.32 * puff, 1 + 0.18 * puff, 1 + 0.32 * puff)}
    for s, sx in (("L", 1), ("R", -1)):
        P[f"upper_arm.{s}"] = {"rot": (2 * sn(p, 1, 0.25), -sx * 2.5 * (0.5 + 0.5 * breath), 0)}
        P[f"lower_arm.{s}"] = {"rot": (-10 - 4 * sn(p, 1, 0.35), 0, 0)}
    return P


def walk(p):
    P = {}
    amp = 20.0
    legs = {}
    for s, sgn in (("L", 1), ("R", -1)):
        c = sgn * cs(p)
        swing = max(0.0, -sgn * sn(p))
        a1 = -amp * c - 8 * swing
        a2 = 6 + 50 * swing ** 1.2
        legs[s] = (a1, a2, c, swing)
    bob = L.planted_bob([(v[0], v[1]) for v in legs.values()], L1, L2) + 0.012 * max(0.0, -cs(p, 2))
    rock = 9.0 * sn(p)            # lean over the stance leg: the waddle
    bob += HIP.x * math.sin(math.radians(abs(rock)))   # rocking pivots over the stance hip
    P["hips"] = {"loc": (0, 0, bob), "rot": (0, rock, -9 * cs(p))}
    P["spine"] = {"rot": (3 + 1.5 * cs(p, 2), 2.0 * sn(p, 1, 0.05), 5 * cs(p))}
    P["head"] = {"rot": (-2 - 2 * cs(p, 2, 0.1), -4.0 * sn(p, 1, 0.08), 0)}
    P["throat"] = {"scale": (1 + 0.04 * max(0.0, cs(p, 2)), 1.0, 1 + 0.06 * max(0.0, cs(p, 2)))}
    for s, sgn in (("L", 1), ("R", -1)):
        a1, a2, c, swing = legs[s]
        out = -sgn * 9 * swing     # swing leg kicks outward a little
        P[f"upper_leg.{s}"] = {"rot": (a1, -rock + out, 0)}
        P[f"lower_leg.{s}"] = {"rot": (a2, 0, 0)}
        P[f"foot.{s}"] = {"rot": (-(a1 + a2) + 12 * swing - 6 * max(0.0, c) ** 2, -out, 0)}
        P[f"upper_arm.{s}"] = {"rot": (18 * c, -sgn * (10 + 6 * max(0.0, sgn * sn(p))), 0)}
        P[f"lower_arm.{s}"] = {"rot": (-18 - 12 * max(0.0, -c), 0, 0)}
    return P


if __name__ == "__main__":
    L.build_character(CID, geometry, BONES, idle, walk, MATS, scale=1.07)
