# ONE-TIME BOOTSTRAP GENERATOR for assets/blend/characters/bruiser.blend.
# Re-running this script OVERWRITES bruiser.blend and destroys any manual edits
# made to it in Blender. The .blend is the source of truth; this is kept only
# for reference.
#
#   Blender -b --python characters_bruiser.py
#
# Hulking blue-grey horned hauler: small head low on huge hunched shoulders,
# short legs, big forearms, open rust work vest, towel over one shoulder.
# ~2.1 m to the horn tips. Stomps.

import math
import os
import random
import sys

from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import characters_lib as L  # noqa: E402
from characters_lib import (cs, sn, ellipsoid, tube, torus, decal, band_decal, ellipse2d, eye,  # noqa: E402
                            surface_point, ellipsoid_normal, aim, ellipsoid_patch, solidify)

CID = "bruiser"

MATS = {
    "skin": ("#6F86A8", {"rough": 0.65}),
    "skin_light": ("#B3C0D4", {"rough": 0.65}),
    "spots": ("#58698A", {"rough": 0.7}),
    "horn": ("#EADFC3", {"rough": 0.45}),
    "mouth": ("#2C3140", {"rough": 0.5}),
    "eye_white": ("#FAF7F0", {"rough": 0.25}),
    "pupil": ("#121318", {"rough": 0.15}),
    "highlight": ("#FFFFFF", {"rough": 0.1}),
    "vest": (L.PALETTE["rust"], {"rough": 0.75}),
    "trousers": (L.PALETTE["metal"], {"rough": 0.8}),
    "belt": (L.PALETTE["sand"], {"rough": 0.6}),
    "buckle": (L.PALETTE["hazard"], {"rough": 0.3, "metal": 0.7}),
    "towel": (L.PALETTE["cream"], {"rough": 0.85}),
}

HIP = Vector((0.19, 0.02, 0.66))
KNEE = Vector((0.21, -0.03, 0.39))
ANKLE = Vector((0.22, 0.0, 0.13))
SHO = Vector((0.39, 0.04, 1.5))
ELB = Vector((0.47, 0.06, 1.18))
WRI = Vector((0.5, -0.03, 0.88))

TORSO_C = Vector((0.0, 0.02, 1.2))
TORSO_R = (0.38, 0.29, 0.44)
HEAD_C = Vector((0.0, -0.24, 1.77))
HEAD_R = (0.165, 0.18, 0.15)
SNOUT_C = Vector((0.0, -0.38, 1.705))
SNOUT_R = (0.135, 0.13, 0.1)


def torso_shape(v):
    """Hunch: push the upper back out and widen the shoulders."""
    v = v.copy()
    zr = v.z / TORSO_R[2]
    up = max(0.0, zr)
    v.x *= 1.0 + 0.18 * up - 0.06 * max(0.0, -zr)
    if v.y > 0:
        v.y *= 1.0 + 0.45 * up * up
    else:
        v.y *= 1.0 + 0.12 * (1 - zr * zr)
    return v


def geometry(B):
    rnd = random.Random(3)
    # ---------------- legs / feet ----------------
    B.add_sym(tube([HIP + Vector((0, 0, 0.04)), KNEE], [0.15, 0.13], seg=12), "trousers", "upper_leg.L",
              label="leg")
    B.add_sym(tube([KNEE, ANKLE + Vector((0, 0, 0.1))], [0.13, 0.125], seg=12, caps=("round", "flat")),
              "trousers", "lower_leg.L", label="leg")
    B.add_sym(torus(ANKLE + Vector((0, 0, 0.1)), 0.12, 0.03, seg=(14, 4)), "trousers", "lower_leg.L", label="cuff")
    B.add_sym(tube([ANKLE + Vector((0, 0, 0.12)), ANKLE + Vector((0, -0.01, -0.015))], [0.105, 0.115], seg=10),
              "skin", "lower_leg.L", label="ankle")
    fc = Vector((ANKLE.x + 0.01, ANKLE.y - 0.05, 0.075))
    B.add_sym(ellipsoid(fc, (0.135, 0.17, 0.075), seg=(14, 8), e=(0.8, 1.0)), "skin", "foot.L", label="foot")
    for k, dx in enumerate((-0.075, 0.0, 0.075)):
        p = fc + Vector((dx, -0.15 + abs(dx) * 0.35, -0.03))
        B.add_sym(ellipsoid(p, (0.035, 0.03, 0.03), seg=(6, 4)), "horn", "foot.L", label="nail")

    # ---------------- pelvis / torso ----------------
    B.add(ellipsoid((0, 0.03, 0.78), (0.33, 0.27, 0.2), seg=(16, 8)), "trousers", "hips", label="pelvis")
    B.add(ellipsoid(TORSO_C, TORSO_R, seg=(18, 12), deform=torso_shape), "skin", "chest", label="torso")
    # belly (lighter) bulging through the vest opening
    def belly_span(phi):
        u = (phi - (-0.35)) / 0.62
        half = 0.62 * math.sqrt(max(0.0, 1 - u * u)) + 0.02
        return (-half, half)
    belly = ellipsoid_patch(TORSO_R, -0.97, 0.27, belly_span, nu=10, nv=8, deform=torso_shape, scale=1.012)
    B.add(solidify(belly, 0.012).xform(TORSO_C), "skin_light", "chest", label="belly")
    # open vest: torso-shaped shell, front opening + neck + hem cut away, given thickness
    def vest_span(phi):
        # front opening: narrow at the hem, a deep V towards the collar
        k = (phi + 0.95) / 1.75
        half = 0.34 + 0.55 * max(0.0, k) ** 1.6
        return (half, 2 * math.pi - half)
    vest = ellipsoid_patch(TORSO_R, -0.95, 0.8, vest_span, nu=18, nv=7, deform=torso_shape, scale=1.055)
    B.add(solidify(vest, 0.025).xform(TORSO_C), "vest", "chest", label="vest")

    # belt + buckle + pouch
    B.add(torus((0, 0.02, 0.9), 0.335, 0.035, seg=(22, 4), scale=(1.0, 0.86, 1.0), e=0.6), "belt", "hips",
          label="belt")
    B.add(ellipsoid((0, -0.275, 0.9), (0.06, 0.025, 0.045), seg=(8, 5), e=(0.4, 0.4)), "buckle", "hips",
          label="buckle")
    B.add(ellipsoid((-0.28, -0.17, 0.82), (0.07, 0.05, 0.08), seg=(8, 6), e=(0.45, 0.45), rot=(0, 0, 35)),
          "belt", "hips", label="pouch")
    # towel over the left shoulder
    tp = []
    for a in range(-40, 236, 23):
        ar = math.radians(a)
        d = Vector((0.62, -math.cos(ar), math.sin(ar)))
        q = Vector(torso_shape(surface_point((0, 0, 0), TORSO_R, d)))
        tp.append(q * 1.11 + TORSO_C + Vector((0, 0, 0.012)))
    B.add(tube(tp, [(0.075, 0.014)], seg=6, smooth=1, up=(1, 0, 0)), "towel", "chest", label="towel")
    # neck / trapezius mass that seats the head low between the shoulders
    B.add(ellipsoid((0, -0.13, 1.64), (0.2, 0.17, 0.14), seg=(14, 8)), "skin", "chest", label="neck")
    # spots on the back/shoulders
    for k in range(6):
        d = Vector((rnd.uniform(-1, 1), rnd.uniform(0.3, 1.0), rnd.uniform(0.2, 0.9)))
        p = torso_shape(Vector(surface_point((0, 0, 0), TORSO_R, d))) + TORSO_C
        r = rnd.uniform(0.03, 0.05)
        B.add(ellipsoid(p, (r, r, r * 0.4), seg=(6, 3), rot=aim(p - TORSO_C)), "spots", "chest", label="spot")

    # ---------------- arms ----------------
    B.add_sym(ellipsoid(SHO + Vector((0.0, 0.0, 0.02)), (0.19, 0.18, 0.17), seg=(14, 8)), "skin", "upper_arm.L",
              label="deltoid")
    B.add_sym(tube([SHO, ELB], [0.13, 0.11], seg=12), "skin", "upper_arm.L", label="arm")
    B.add_sym(tube([ELB, ELB + (WRI - ELB) * 0.55, WRI], [0.115, 0.15, 0.13], seg=12), "skin", "lower_arm.L",
              label="forearm")
    fist = WRI + Vector((0.0, -0.02, -0.09))
    B.add_sym(ellipsoid(fist, (0.11, 0.1, 0.11), seg=(12, 8), e=(0.8, 0.85)), "skin", "lower_arm.L", label="fist")
    B.add_sym(ellipsoid(fist + Vector((-0.06, -0.07, 0.03)), (0.035, 0.035, 0.05), seg=(8, 5), rot=(-20, 25, 0)),
              "skin", "lower_arm.L", label="thumb")
    for sx in (1, -1):
        d = Vector((rnd.uniform(0.2, 1.0), rnd.uniform(-0.2, 0.6), rnd.uniform(0.0, 0.8)))
    # spots on forearms
    for k, (t, ang) in enumerate(((0.35, 40), (0.6, 120), (0.5, 200))):
        p = ELB + (WRI - ELB) * t
        a = math.radians(ang)
        dirn = Vector((math.cos(a), math.sin(a) * 0.6 + 0.4, 0.0)).normalized()
        B.add_sym(ellipsoid(p + dirn * 0.135, (0.035, 0.035, 0.012), seg=(6, 3), rot=aim(dirn)), "spots",
                  "lower_arm.L", label="spot")

    # ---------------- head ----------------
    B.add(ellipsoid(HEAD_C, HEAD_R, seg=(16, 10)), "skin", "head", label="head")
    B.add(ellipsoid(SNOUT_C, SNOUT_R, seg=(16, 10)), "skin_light", "head", label="snout")
    B.add(ellipsoid((0, -0.325, 1.825), (0.15, 0.07, 0.045), seg=(12, 6), rot=(-12, 0, 0)), "skin", "head",
          label="brow")
    # mouth: a contented line on the snout
    pts = [(u * 0.1, -0.035 + 0.02 * u * u) for u in [(-1 + 2 * i / 10) for i in range(11)]]
    B.add(band_decal(SNOUT_C, SNOUT_R, pts, 0.008, out=0.003, depth=0.02), "mouth", "head", label="mouth")
    for sx in (1, -1):
        B.add(decal(SNOUT_C, SNOUT_R, ellipse2d(sx * 0.045, 0.035, 0.016, 0.011, n=8), view=(0, -1, 0.3),
                    rings=1, out=0.003, depth=0.01), "mouth", "head", label="nostril")
        ec = Vector((sx * 0.1, -0.34, 1.785))
        eye(B, ec, 0.036, (sx * 0.35, -1, 0.05), "head", pupil=0.62, flat=0.5, hl_size=0.24, hl_side=sx)
        # ears
        B.add(ellipsoid((sx * 0.165, -0.17, 1.85), (0.03, 0.05, 0.07), seg=(8, 5), rot=(20, sx * 30, sx * -35)),
              "skin", "head", label="ear")
        # head horns: up and out, curving back
        base = Vector((sx * 0.08, -0.2, 1.88))
        B.add(tube([base, base + Vector((sx * 0.04, 0.0, 0.09)), base + Vector((sx * 0.08, 0.05, 0.16)),
                    base + Vector((sx * 0.09, 0.1, 0.19))], [0.045, 0.034, 0.02, 0.006], seg=8, smooth=2,
                   cap_rings=1), "horn", "head", label="horn")
    # nose horn
    nb = Vector((0, -0.44, 1.76))
    B.add(tube([nb, nb + Vector((0, -0.03, 0.08)), nb + Vector((0, -0.02, 0.15)), nb + Vector((0, 0.02, 0.19))],
               [0.055, 0.04, 0.022, 0.006], seg=9, smooth=2, cap_rings=1), "horn", "head", label="horn")
    B.add(ellipsoid((0, -0.42, 1.92), (0.03, 0.025, 0.04), seg=(8, 5), rot=(-20, 0, 0)), "horn", "head",
          label="horn")


BONES = [
    ("root", (0, 0, 0), (0, 0.3, 0), None),
    ("hips", (0, 0.02, 0.66), (0, 0.02, 0.86), "root"),
    ("spine", (0, 0.02, 0.84), (0, 0.02, 1.1), "hips"),
    ("chest", (0, 0.02, 1.1), (0, 0.04, 1.58), "spine"),
    ("head", (0, -0.15, 1.6), (0, -0.22, 1.95), "chest"),
]
for side, sx in (("L", 1), ("R", -1)):
    m = lambda v: (sx * v[0], v[1], v[2])
    BONES += [
        (f"upper_arm.{side}", m(SHO), m(ELB), "chest"),
        (f"lower_arm.{side}", m(ELB), m(WRI), f"upper_arm.{side}"),
        (f"upper_leg.{side}", m(HIP), m(KNEE), "hips"),
        (f"lower_leg.{side}", m(KNEE), m(ANKLE), f"upper_leg.{side}"),
        (f"foot.{side}", m(ANKLE), m(ANKLE + Vector((0.01, -0.2, -0.05))), f"lower_leg.{side}"),
    ]

L1 = (KNEE - HIP).length
L2 = (ANKLE - KNEE).length


def idle(p):
    P = {}
    breath = sn(p)
    heave = 0.5 + 0.5 * breath
    P["hips"] = {"loc": (0, 0, 0.006 * heave), "rot": (0, 1.2 * sn(p, 1, 0.3), 0)}
    for s in ("L", "R"):
        P[f"upper_leg.{s}"] = {"rot": (0, -1.2 * sn(p, 1, 0.3), 0)}
    P["spine"] = {"rot": (-1.5 * breath, 0, 0)}
    P["chest"] = {"rot": (-2.5 * breath, 0, 1.5 * sn(p, 1, 0.2))}
    # slow look around plus a little snort-nod
    snort = math.exp(-((p - 0.62) / 0.04) ** 2)
    P["head"] = {"rot": (1.5 * breath - 7 * snort, 0, 9 * sn(p, 1, 0.1))}
    for s, sx in (("L", 1), ("R", -1)):
        P[f"upper_arm.{s}"] = {"rot": (1.5 * sn(p, 1, 0.2), -sx * 3.0 * heave, 0)}
        P[f"lower_arm.{s}"] = {"rot": (-8 - 3 * heave, 0, 0)}
    return P


def walk(p):
    P = {}
    amp = 21.0
    legs = {}
    for s, sgn in (("L", 1), ("R", -1)):
        c = sgn * cs(p)
        swing = max(0.0, -sgn * sn(p))
        a1 = -amp * c - 14 * swing          # knee lifts high
        a2 = 5 + 62 * swing ** 1.1
        legs[s] = (a1, a2, c, swing)
    bob = L.planted_bob([(v[0], v[1]) for v in legs.values()], L1, L2)
    # stomp: a quick extra dip right after each foot lands
    for contact in (0.0, 0.5, 1.0):
        dp = p - contact - 0.05
        bob -= 0.035 * math.exp(-(dp / 0.06) ** 2)
    sway = 6.0 * sn(p)
    bob += HIP.x * math.sin(math.radians(abs(sway)))
    P["hips"] = {"loc": (0, 0, bob), "rot": (0, sway, -6 * cs(p))}
    P["spine"] = {"rot": (3, -2.5 * sn(p, 1, 0.06), 3 * cs(p))}
    imp = sum(math.exp(-((p - c - 0.07) / 0.07) ** 2) for c in (0.0, 0.5, 1.0))
    P["chest"] = {"rot": (6 + 3 * imp, -2.0 * sn(p, 1, 0.1), 7 * cs(p))}
    P["head"] = {"rot": (-6 - 3 * imp, 2.5 * sn(p, 1, 0.12), -5 * cs(p))}
    for s, sgn in (("L", 1), ("R", -1)):
        a1, a2, c, swing = legs[s]
        P[f"upper_leg.{s}"] = {"rot": (a1, -sway, 0)}
        P[f"lower_leg.{s}"] = {"rot": (a2, 0, 0)}
        P[f"foot.{s}"] = {"rot": (-(a1 + a2) + 10 * swing - 6 * max(0.0, c) ** 2, 0, 0)}
        P[f"upper_arm.{s}"] = {"rot": (17 * c, -sgn * (3 + 2 * imp), 0)}
        P[f"lower_arm.{s}"] = {"rot": (-20 - 14 * max(0.0, -c), 0, 0)}
    return P


if __name__ == "__main__":
    L.build_character(CID, geometry, BONES, idle, walk, MATS)
