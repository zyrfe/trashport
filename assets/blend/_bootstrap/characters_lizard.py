# ONE-TIME BOOTSTRAP GENERATOR for assets/blend/characters/lizard.blend.
# Re-running this script OVERWRITES lizard.blend and destroys any manual edits
# made to it in Blender. The .blend is the source of truth; this is kept only
# for reference.
#
#   Blender -b --python characters_lizard.py
#
# Lanky green lizard pilot: long snout, side eyes, red head crest, goggles
# pushed up on the forehead, puffy rust bomber jacket with a fleece collar,
# sand cargo trousers, long tail. ~1.65 m.

import math
import os
import sys

from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import characters_lib as L  # noqa: E402
from characters_lib import (cs, sn, ellipsoid, tube, torus, decal, band_decal, ellipse2d, eye,  # noqa: E402
                            surface_point, ellipsoid_normal, aim, chain_weights)

CID = "lizard"

MATS = {
    "skin": ("#4DAF5C", {"rough": 0.5}),
    "skin_light": ("#C9E27E", {"rough": 0.55}),
    "crest": ("#E2583A", {"rough": 0.5}),
    "mouth": ("#24412A", {"rough": 0.5}),
    "eye_white": ("#FBF8EE", {"rough": 0.2}),
    "iris": ("#E8B22A", {"rough": 0.3}),
    "pupil": ("#121212", {"rough": 0.15}),
    "highlight": ("#FFFFFF", {"rough": 0.1}),
    "jacket": (L.PALETTE["rust"], {"rough": 0.55}),
    "rib": (L.PALETTE["metal"], {"rough": 0.8}),
    "fleece": (L.PALETTE["cream"], {"rough": 0.9}),
    "patch": (L.PALETTE["sand"], {"rough": 0.7}),
    "trousers": (L.PALETTE["sand"], {"rough": 0.8}),
    "boots": (L.PALETTE["metal"], {"rough": 0.6}),
    "lens": (L.PALETTE["glass"], {"rough": 0.05, "metal": 0.2}),
    "rim": ("#8A8F99", {"rough": 0.35, "metal": 0.8}),
}

HIP = Vector((0.1, 0.02, 0.8))
KNEE = Vector((0.11, -0.03, 0.46))
ANKLE = Vector((0.115, 0.02, 0.11))
SHO = Vector((0.2, 0.03, 1.24))
ELB = Vector((0.255, 0.05, 0.98))
WRI = Vector((0.275, -0.01, 0.74))

TORSO_C = Vector((0, 0.02, 1.07))
TORSO_R = (0.2, 0.165, 0.26)
HEAD_C = Vector((0, -0.08, 1.52))
HEAD_R = (0.175, 0.19, 0.155)
SNOUT_C = Vector((0, -0.27, 1.475))
SNOUT_R = (0.115, 0.165, 0.09)
TAIL_PTS = [(0, 0.1, 0.78), (0, 0.24, 0.56), (0.03, 0.34, 0.33), (0.12, 0.4, 0.15), (0.26, 0.39, 0.07),
            (0.37, 0.3, 0.06)]


def geometry(B):
    # ---------------- legs ----------------
    B.add_sym(tube([HIP + Vector((0, 0, 0.03)), KNEE], [0.085, 0.074], seg=10), "trousers", "upper_leg.L",
              label="leg")
    B.add_sym(tube([KNEE, ANKLE + Vector((0, 0, 0.1))], [0.073, 0.068], seg=10), "trousers", "lower_leg.L",
              label="leg")
    # cargo pockets
    B.add_sym(ellipsoid(HIP + (KNEE - HIP) * 0.55 + Vector((0.06, -0.005, 0)), (0.02, 0.05, 0.06), seg=(8, 5),
                        e=(0.4, 0.4)), "trousers", "upper_leg.L", label="pocket")
    B.add_sym(tube([(ANKLE.x, 0.0, 0.07), (ANKLE.x, 0.0, 0.21)], [0.07, 0.068], seg=10, caps=("flat", "flat")),
              "boots", "lower_leg.L", label="boot")
    B.add_sym(ellipsoid((ANKLE.x + 0.005, -0.05, 0.065), (0.08, 0.15, 0.065), seg=(12, 7), e=(0.6, 0.8)),
              "boots", "foot.L", label="boot")

    # ---------------- torso / jacket ----------------
    B.add(ellipsoid((0, 0.02, 0.83), (0.16, 0.13, 0.12), seg=(14, 8)), "trousers", "hips", label="pelvis")
    B.add(ellipsoid(TORSO_C, TORSO_R, seg=(18, 12)), "jacket", "spine", label="jacket")
    B.add(torus((0, 0.02, 0.86), 0.165, 0.035, seg=(18, 5), scale=(1.0, 0.83, 1.0)), "rib", "spine", label="rib")
    B.add(torus((0, 0.0, 1.29), 0.105, 0.05, seg=(16, 6), scale=(1.0, 1.0, 1.0)), "fleece", "spine",
          label="collar")
    # zip + chest pocket
    B.add(band_decal(TORSO_C, TORSO_R, [(0.0, 0.17), (0.0, -0.21)], 0.008, out=0.005, depth=0.02, taper=1.0,
                     max_edge=0.04), "rib", "spine", label="zip")
    B.add(decal(TORSO_C, TORSO_R, [(0.05, 0.02), (0.13, 0.03), (0.13, 0.1), (0.05, 0.09)], rings=2, out=0.006,
                depth=0.02, max_edge=0.03), "rib", "spine", label="pocket")
    # round patch on the back
    B.add(decal(TORSO_C, TORSO_R, ellipse2d(0, 0.05, 0.09, 0.09, n=16), view=(0, 1, 0), rings=2, out=0.005,
                depth=0.02), "patch", "spine", label="patch")
    B.add(decal(TORSO_C, TORSO_R, ellipse2d(0, 0.05, 0.045, 0.045, n=12), view=(0, 1, 0), rings=2, out=0.008,
                depth=0.01), "crest", "spine", label="patch")
    B.add(band_decal(TORSO_C, TORSO_R, [(-0.08, 0.02), (0.0, 0.04), (0.08, 0.08)], 0.008, view=(0, 1, 0),
                     out=0.009, depth=0.01, taper=0.4, max_edge=0.03), "jacket", "spine", label="patch")

    # ---------------- arms ----------------
    B.add_sym(tube([SHO, ELB], [0.088, 0.078], seg=10), "jacket", "upper_arm.L", label="sleeve")
    B.add_sym(tube([ELB, WRI + Vector((0, 0, 0.03))], [0.078, 0.07], seg=10), "jacket", "lower_arm.L",
              label="sleeve")
    wd = (WRI - ELB).normalized()
    B.add_sym(torus(WRI + wd * 0.0, 0.064, 0.022, seg=(12, 4), rot=aim(wd)), "rib", "lower_arm.L", label="cuff")
    hand = WRI + Vector((0.005, -0.01, -0.06))
    B.add_sym(ellipsoid(hand, (0.042, 0.04, 0.056), seg=(8, 6)), "skin", "lower_arm.L", label="hand")
    for k, ang in enumerate((-30, 0, 30)):
        a = math.radians(ang)
        d = Vector((math.sin(a) * 0.5, -0.35 + 0.0 * k, -math.cos(a))).normalized()
        B.add_sym(tube([hand + d * 0.02, hand + d * 0.085], [0.017, 0.014], seg=5, cap_rings=1), "skin",
                  "lower_arm.L", label="finger")
    B.add_sym(ellipsoid(hand + Vector((-0.03, -0.025, 0.0)), (0.013, 0.013, 0.03), seg=(6, 4), rot=(-20, 30, 0)),
              "skin", "lower_arm.L", label="finger")

    # ---------------- neck / head ----------------
    B.add(tube([(0, 0.01, 1.26), (0, -0.03, 1.38), (0, -0.06, 1.46)], [0.065, 0.06], seg=8), "skin", "neck",
          label="neck")
    B.add(ellipsoid(HEAD_C, HEAD_R, seg=(16, 10)), "skin", "head", label="head")
    B.add(ellipsoid(SNOUT_C, SNOUT_R, seg=(14, 8)), "skin", "head", label="snout")
    B.add(decal(SNOUT_C, SNOUT_R, ellipse2d(0, -0.02, 0.07, 0.1, n=12), view=(0, 0, -1), up=(0, -1, 0),
                rings=2, out=0.002, depth=0.02), "skin_light", "head", label="chin")
    # long grin along each side of the snout
    for sx in (1, -1):
        pts = [(y, -0.016 + 0.04 * ((y + 0.14) / 0.26) ** 2) for y in [-0.14 + 0.032 * i for i in range(9)]]
        pts = [(sx * -y, z) for y, z in pts]
        B.add(band_decal(SNOUT_C, SNOUT_R, pts, 0.008, view=(sx, 0, 0), out=0.003, depth=0.015, taper=0.4),
              "mouth", "head", label="mouth")
        B.add(decal(SNOUT_C, SNOUT_R, ellipse2d(sx * 0.034, 0.055, 0.011, 0.008, n=6), view=(0, -1, 0.6), rings=1,
                    out=0.003, depth=0.008), "mouth", "head", label="nostril")
        # side eyes
        p = surface_point(HEAD_C, HEAD_R, (sx * 0.8, -0.5, 0.35))
        n = ellipsoid_normal(HEAD_C, HEAD_R, p)
        eye(B, p - n * 0.015, 0.064, (n + Vector((0, -0.7, 0))).normalized(), "head", pupil=0.5, flat=0.5,
            iris="iris", iris_size=1.45, hl_size=0.22, hl_side=sx)
        B.add(ellipsoid(p + n * 0.012 + Vector((0, 0.005, 0.052)), (0.045, 0.064, 0.02), seg=(8, 4),
                        rot=(0, sx * -25, 0)), "skin", "head", label="brow")
    # crest spines
    for k, (y, h, lean) in enumerate(((-0.02, 0.16, 0.05), (0.06, 0.135, 0.07), (0.13, 0.1, 0.07))):
        base = surface_point(HEAD_C, HEAD_R, (0, y * 6 + 0.1, 1)) - Vector((0, 0, 0.02))
        B.add(tube([base, base + Vector((0, lean, h * 0.6)), base + Vector((0, lean * 2.2, h))],
                   [(0.038, 0.014), (0.025, 0.01), (0.005, 0.004)], seg=6, up=(1, 0, 0), smooth=2, cap_rings=1),
              "crest", "head", label="crest")
    # goggles pushed up on the forehead
    B.add(torus(HEAD_C + Vector((0, 0.0, 0.06)), 0.18, 0.014, seg=(18, 4), scale=(1.0, 1.12, 1.0),
                rot=(-28, 0, 0), e=0.6), "rib", "head", label="strap")
    for sx in (1, -1):
        gp = surface_point(HEAD_C, HEAD_R, (sx * 0.42, -0.75, 0.62))
        gn = ellipsoid_normal(HEAD_C, HEAD_R, gp)
        B.add(tube([gp - gn * 0.01, gp + gn * 0.035], [0.054, 0.05], seg=12, caps=("flat", "flat")), "rim", "head",
              label="goggle")
        B.add(ellipsoid(gp + gn * 0.035, (0.043, 0.043, 0.014), seg=(12, 4), rot=aim(gn)), "lens", "head",
              label="goggle")

    # ---------------- tail ----------------
    tw = chain_weights(["tail.1", "tail.2", "tail.3"], overlap=0.3)
    B.add(tube(TAIL_PTS, [(0.095, 0.085), (0.075, 0.068), (0.055, 0.05), (0.04, 0.037), (0.025, 0.024),
                          (0.01, 0.01)], seg=10, smooth=3), "skin", wfn=tw, label="tail")


BONES = [
    ("root", (0, 0, 0), (0, 0.25, 0), None),
    ("hips", (0, 0.02, 0.8), (0, 0.02, 0.96), "root"),
    ("spine", (0, 0.02, 0.9), (0, 0.01, 1.26), "hips"),
    ("neck", (0, 0.01, 1.26), (0, -0.05, 1.44), "spine"),
    ("head", (0, -0.05, 1.42), (0, -0.08, 1.74), "neck"),
    ("tail.1", TAIL_PTS[0], TAIL_PTS[2], "hips"),
    ("tail.2", TAIL_PTS[2], TAIL_PTS[4], "tail.1"),
    ("tail.3", TAIL_PTS[4], TAIL_PTS[5], "tail.2"),
]
for side, sx in (("L", 1), ("R", -1)):
    m = lambda v: (sx * v[0], v[1], v[2])
    BONES += [
        (f"upper_arm.{side}", m(SHO), m(ELB), "spine"),
        (f"lower_arm.{side}", m(ELB), m(WRI), f"upper_arm.{side}"),
        (f"upper_leg.{side}", m(HIP), m(KNEE), "hips"),
        (f"lower_leg.{side}", m(KNEE), m(ANKLE), f"upper_leg.{side}"),
        (f"foot.{side}", m(ANKLE), m(ANKLE + Vector((0, -0.16, -0.05))), f"lower_leg.{side}"),
    ]

L1 = (KNEE - HIP).length
L2 = (ANKLE - KNEE).length


def snap(x):
    """Smoothstep-ish 0..1 ease used for snappy lizard head turns."""
    x = max(0.0, min(1.0, x))
    return x * x * (3 - 2 * x)


def idle(p):
    P = {}
    breath = sn(p)
    P["hips"] = {"loc": (0, 0, 0.004 * (1 + breath)), "rot": (0, 1.5 * sn(p, 1, 0.1), 0)}
    for s in ("L", "R"):
        P[f"upper_leg.{s}"] = {"rot": (0, -1.5 * sn(p, 1, 0.1), 0)}
    P["spine"] = {"rot": (-1.5 * breath, 0, 2 * sn(p, 1, 0.3))}
    # quick look left, hold, quick look right, hold, back
    yaw = 28 * (snap((p - 0.05) / 0.06) - snap((p - 0.38) / 0.06) * 2 + snap((p - 0.72) / 0.06))
    P["neck"] = {"rot": (2 * breath, 0, yaw * 0.35)}
    P["head"] = {"rot": (-3 + 2 * sn(p, 2, 0.2), 4 * sn(p, 1, 0.4), yaw * 0.65)}
    for s, sx in (("L", 1), ("R", -1)):
        P[f"upper_arm.{s}"] = {"rot": (2 * sn(p, 1, 0.2), -sx * 2 * (0.5 + 0.5 * breath), 0)}
        P[f"lower_arm.{s}"] = {"rot": (-10 - 3 * sn(p, 1, 0.3), 0, 0)}
    flick = math.exp(-((p - 0.55) / 0.05) ** 2)
    P["tail.1"] = {"rot": (0, 0, 5 * sn(p))}
    P["tail.2"] = {"rot": (0, 0, 7 * sn(p, 1, -0.12))}
    P["tail.3"] = {"rot": (-25 * flick, 0, 10 * sn(p, 1, -0.25) + 25 * flick)}
    return P


def walk(p):
    P = {}
    amp = 30.0
    legs = {}
    for s, sgn in (("L", 1), ("R", -1)):
        c = sgn * cs(p)
        swing = max(0.0, -sgn * sn(p))
        a1 = -amp * c - 8 * swing
        a2 = 6 + 62 * swing ** 1.3
        legs[s] = (a1, a2, c, swing)
    bob = L.planted_bob([(v[0], v[1]) for v in legs.values()], L1, L2) + 0.018 * max(0.0, -cs(p, 2))
    roll = 3.0 * sn(p)
    P["hips"] = {"loc": (0, 0, bob), "rot": (0, roll, -9 * cs(p))}
    P["spine"] = {"rot": (6 + 2 * cs(p, 2), -2 * sn(p), 14 * cs(p))}       # swagger
    P["neck"] = {"rot": (6 * cs(p, 2, 0.05), 0, -4 * cs(p))}                # head-bob, lizard style
    P["head"] = {"rot": (-8 - 6 * cs(p, 2, 0.05), 0, -3 * cs(p))}
    for s, sgn in (("L", 1), ("R", -1)):
        a1, a2, c, swing = legs[s]
        P[f"upper_leg.{s}"] = {"rot": (a1, -roll, 0)}
        P[f"lower_leg.{s}"] = {"rot": (a2, 0, 0)}
        P[f"foot.{s}"] = {"rot": (-(a1 + a2) + 14 * swing - 10 * max(0.0, c) ** 2, 0, 0)}
        P[f"upper_arm.{s}"] = {"rot": (30 * c, -sgn * 5, 0)}
        P[f"lower_arm.{s}"] = {"rot": (-14 - 26 * max(0.0, -c), 0, 0)}
    P["tail.1"] = {"rot": (2 * cs(p, 2), 0, 9 * sn(p))}
    P["tail.2"] = {"rot": (0, 0, 13 * sn(p, 1, -0.1))}
    P["tail.3"] = {"rot": (0, 0, 16 * sn(p, 1, -0.2))}
    return P


if __name__ == "__main__":
    L.build_character(CID, geometry, BONES, idle, walk, MATS)
