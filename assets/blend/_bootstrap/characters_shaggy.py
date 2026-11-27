# ONE-TIME BOOTSTRAP GENERATOR for assets/blend/characters/shaggy.blend.
# Re-running this script OVERWRITES shaggy.blend and destroys any manual edits
# made to it in Blender. The .blend is the source of truth; this is kept only
# for reference.
#
#   Blender -b --python characters_shaggy.py
#
# Tall, shaggy tan creature: a fur-covered pear with no neck, big goggles over
# the eyes, a toothy grin peeking out, long furry arms, big flat feet, a teal
# satchel strap. ~1.8 m.

import math
import os
import random
import sys

from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import characters_lib as L  # noqa: E402
from characters_lib import (cs, sn, ellipsoid, tube, torus, decal, band_decal, ellipse2d, grin2d,  # noqa: E402
                            surface_point, ellipsoid_normal, aim)

CID = "shaggy"

MATS = {
    "fur": ("#C9A46C", {"rough": 0.85}),
    "fur_dark": ("#A9844F", {"rough": 0.9}),
    "fur_light": ("#E2C796", {"rough": 0.85}),
    "skin": ("#7A5A3E", {"rough": 0.6}),
    "mouth": ("#3A2418", {"rough": 0.5}),
    "teeth": ("#F6F0DE", {"rough": 0.3}),
    "lens": (L.PALETTE["glass"], {"rough": 0.05, "metal": 0.25}),
    "rim": (L.PALETTE["hazard"], {"rough": 0.35, "metal": 0.6}),
    "strap": (L.PALETTE["metal"], {"rough": 0.6}),
    "highlight": ("#FFFFFF", {"rough": 0.1}),
    "satchel": (L.PALETTE["teal"], {"rough": 0.7}),
    "buckle": (L.PALETTE["neon_red"], {"rough": 0.5}),
}

HIP = Vector((0.13, 0.02, 0.5))
KNEE = Vector((0.14, -0.02, 0.29))
ANKLE = Vector((0.15, 0.0, 0.1))
SHO = Vector((0.3, 0.02, 1.25))
ELB = Vector((0.38, 0.04, 0.95))
WRI = Vector((0.41, -0.02, 0.66))

BODY_C = Vector((0, 0.02, 1.08))
BODY_R = (0.32, 0.28, 0.62)


def body_shape(v):
    """Pear: wide bottom, rounded top that forms the head."""
    v = v.copy()
    zr = v.z / BODY_R[2]
    k = 1.0 + 0.12 * max(0.0, -zr) - 0.12 * max(0.0, zr) ** 2
    v.x *= k
    v.y *= k
    return v


def body_point(d):
    return body_shape(Vector(surface_point((0, 0, 0), BODY_R, d))) + BODY_C


def tuft(B, root, normal, length, width, bone, mat, droop=0.6, seg=6):
    """A flat, soft fur clump lying over the surface and drooping down."""
    n = Vector(normal).normalized()
    down = Vector((0, 0, -1))
    d = (n * (1 - droop) + down * droop).normalized()
    tip = root + d * length
    mid = root + n * length * 0.18 + d * length * 0.5
    th = width * 0.32
    B.add(tube([root - n * 0.03, mid, tip], [(th, width * 0.8), (th * 0.9, width), (th * 0.55, width * 0.45)],
               seg=seg, cap_rings=1, caps=("flat", "round"), up=n), mat, bone, label="tuft")


def geometry(B):
    rnd = random.Random(11)
    # ---------------- legs / feet ----------------
    B.add_sym(tube([HIP, KNEE], [0.085, 0.075], seg=8), "fur_dark", "upper_leg.L", label="leg")
    B.add_sym(tube([KNEE, ANKLE + Vector((0, 0, 0.03))], [0.075, 0.07], seg=8), "fur_dark", "lower_leg.L",
              label="leg")
    # fur spat over the ankle
    for k in range(5):
        a = 2 * math.pi * k / 5 + 0.3
        nrm = Vector((math.cos(a), math.sin(a), 0.0))
        tuft(B, Vector((HIP.x, 0, 0.3)) + nrm * 0.07, nrm, 0.17, 0.08, "lower_leg.L", "fur", droop=0.9)
    fc = Vector((ANKLE.x + 0.02, -0.06, 0.045))
    B.add_sym(ellipsoid(fc, (0.105, 0.16, 0.045), seg=(12, 6), e=(0.8, 0.9)), "skin", "foot.L", label="foot")
    for dx in (-0.055, 0.0, 0.055):
        B.add_sym(ellipsoid(fc + Vector((dx, -0.14 + abs(dx) * 0.4, -0.005)), (0.03, 0.035, 0.03), seg=(6, 4)),
                  "skin", "foot.L", label="toe")

    # ---------------- body ----------------
    B.add(ellipsoid(BODY_C, BODY_R, seg=(20, 14), deform=body_shape), "fur", "spine", label="body")
    # rings of drooping tufts (skip the face window)
    rings = [(-0.78, 10, 0.26, 0.12, "hips"), (-0.45, 11, 0.28, 0.12, "spine"), (-0.1, 11, 0.28, 0.12, "spine"),
             (0.25, 10, 0.26, 0.115, "chest"), (0.55, 9, 0.22, 0.11, "head"), (0.8, 7, 0.2, 0.11, "head"), (0.95, 5, 0.17, 0.11, "head")]
    for ri, (zr, n, ln, w, bone) in enumerate(rings):
        for k in range(n):
            a = 2 * math.pi * (k + 0.5 * (ri % 2)) / n + rnd.uniform(-0.08, 0.08)
            dirn = Vector((math.cos(a), math.sin(a), 0.0)) * math.sqrt(max(0.0, 1 - zr * zr)) + Vector((0, 0, zr))
            front = -dirn.y > 0.5 * dirn.length and abs(dirn.x) < 0.45
            if bone in ("head", "chest") and zr > 0.4 and zr < 0.7 and front:
                continue   # leave the face clear
            p = body_point(dirn)
            nrm = (p - BODY_C)
            nrm.z *= (BODY_R[0] / BODY_R[2]) ** 2
            mat = "fur_light" if (ri + k) % 5 == 0 else ("fur_dark" if (ri + k) % 4 == 0 else "fur")
            tuft(B, p, nrm, ln * rnd.uniform(0.9, 1.1), w * rnd.uniform(0.9, 1.1), bone, mat,
                 droop=(0.7 + 0.1 * (zr < 0)) if zr < 0.75 else 0.45)
    # top-knot
    for k, a in enumerate((-0.4, 0.4, math.pi - 0.3, math.pi + 0.3)):
        a = a - math.pi / 2
        root = body_point((0.2 * math.cos(a), 0.2 * math.sin(a), 1))
        d = Vector((0.6 * math.cos(a), 0.6 * math.sin(a), 1.0))
        tuft(B, root, d, 0.16, 0.09, "head", "fur_light", droop=0.15)

    # ---------------- face ----------------
    FACE_Z = 1.5
    face_p = body_point((0, -1, (FACE_Z - BODY_C.z) / BODY_R[2]))
    # muzzle
    MZ_C = face_p + Vector((0, 0.03, -0.1))
    MZ_R = (0.16, 0.1, 0.095)
    B.add(ellipsoid(MZ_C, MZ_R, seg=(14, 8)), "fur_light", "head", label="muzzle")
    B.add(ellipsoid(MZ_C + Vector((0, -0.08, 0.05)), (0.04, 0.03, 0.028), seg=(8, 5)), "skin", "head",
          label="nose")
    B.add(decal(MZ_C, MZ_R, grin2d(0, -0.025, 0.09, 0.045, corner_lift=0.015, n=10, top_sag=0.003), rings=2,
                out=0.004, depth=0.02), "mouth", "head", label="mouth")
    for sx in (1, -1):
        B.add(decal(MZ_C, MZ_R, [(sx * 0.02, -0.024), (sx * 0.05, -0.022), (sx * 0.045, -0.045),
                                 (sx * 0.025, -0.046)], rings=1, out=0.0065, depth=0.006), "teeth", "head",
              label="tooth")
    # goggles: two big rimmed lenses over the eyes + strap
    for sx in (1, -1):
        gp = body_point((sx * 0.4, -0.92, (FACE_Z + 0.05 - BODY_C.z) / BODY_R[2]))
        gn = (gp - BODY_C)
        gn.z = 0.0
        gn = (gn.normalized() + Vector((0, -0.6, 0.1))).normalized()
        B.add(tube([gp - gn * 0.02, gp + gn * 0.045], [0.083, 0.078], seg=14, caps=("flat", "flat")), "rim",
              "head", label="goggle")
        B.add(ellipsoid(gp + gn * 0.045, (0.068, 0.068, 0.025), seg=(14, 5), rot=aim(gn)), "lens", "head",
              label="goggle")
        # visible eye behind the lens: pupil + highlight
        B.add(ellipsoid(gp + gn * 0.05 + Vector((-sx * 0.01, 0, -0.005)), (0.028, 0.028, 0.012), seg=(10, 4),
                        rot=aim(gn)), "mouth", "head", label="eye")
        B.add(ellipsoid(gp + gn * 0.072 + Vector((sx * 0.02, 0, 0.03)), (0.012, 0.012, 0.006), seg=(6, 3),
                        rot=aim(gn)), "highlight", "head", label="glint")
        # fur brow over each goggle
        tuft(B, gp + Vector((0, 0.01, 0.07)), gn + Vector((0, 0, 0.8)), 0.13, 0.1, "head", "fur_light",
             droop=0.4)
    zr = (FACE_Z + 0.05 - BODY_C.z) / BODY_R[2]
    rx = body_point((1, 0, zr * 1.0 / max(1e-3, math.sqrt(1 - zr * zr)))).x
    sx_ = (body_point((1, 0, 0)) - BODY_C).x
    pz = body_point((0, -1, 0))
    # strap: hug the body cross-section at goggle height
    ring = []
    for k in range(20):
        a = 2 * math.pi * k / 20
        q = body_point((math.cos(a) * math.sqrt(1 - zr * zr), math.sin(a) * math.sqrt(1 - zr * zr), zr))
        ring.append(q + (q - Vector((BODY_C.x, BODY_C.y, q.z))).normalized() * 0.012)
    ring.append(ring[0])
    B.add(tube(ring, [(0.016, 0.022)], seg=4, caps=("flat", "flat"), up=(0, 0, 1)), "strap", "head",
          label="strap")

    # ---------------- arms ----------------
    B.add_sym(tube([SHO, ELB], [0.095, 0.085], seg=8), "fur", "upper_arm.L", label="arm")
    B.add_sym(tube([ELB, WRI], [0.085, 0.07], seg=8), "fur", "lower_arm.L", label="arm")
    for t, bone in ((0.3, "upper_arm.L"), (0.8, "upper_arm.L"), (0.6, "lower_arm.L")):
        a, b = (SHO, ELB) if bone == "upper_arm.L" else (ELB, WRI)
        c = a + (b - a) * t
        for k in range(4):
            ang = 2 * math.pi * k / 4 + 0.5 * t
            nrm = Vector((math.cos(ang), math.sin(ang), 0.0))
            mat = "fur_dark" if k % 2 else "fur"
            tuft(B, c + nrm * 0.075, nrm, 0.2, 0.09, bone, mat, droop=0.85)
    hand = WRI + Vector((0.0, -0.02, -0.07))
    B.add_sym(ellipsoid(hand, (0.06, 0.05, 0.075), seg=(10, 6)), "skin", "lower_arm.L", label="hand")
    for dx in (-0.03, 0.0, 0.03):
        B.add_sym(ellipsoid(hand + Vector((dx, -0.01, -0.07)), (0.02, 0.022, 0.035), seg=(6, 4)), "skin",
                  "lower_arm.L", label="finger")

    # ---------------- satchel ----------------
    bag = body_point((-0.85, -0.45, -0.2))
    B.add(ellipsoid(bag + Vector((-0.13, -0.05, 0)), (0.06, 0.14, 0.12), seg=(10, 6), e=(0.5, 0.5),
                    rot=(0, 0, 25)), "satchel", "hips", label="satchel")
    B.add(ellipsoid(bag + Vector((-0.195, -0.08, 0.04)), (0.014, 0.035, 0.03), seg=(6, 4), rot=(0, 0, 25)),
          "buckle", "hips", label="satchel")



BONES = [
    ("root", (0, 0, 0), (0, 0.25, 0), None),
    ("hips", (0, 0.02, 0.5), (0, 0.02, 0.75), "root"),
    ("spine", (0, 0.02, 0.72), (0, 0.02, 1.08), "hips"),
    ("chest", (0, 0.02, 1.08), (0, 0.02, 1.36), "spine"),
    ("head", (0, 0.02, 1.36), (0, 0.02, 1.75), "chest"),
]
for side, sx in (("L", 1), ("R", -1)):
    m = lambda v: (sx * v[0], v[1], v[2])
    BONES += [
        (f"upper_arm.{side}", m(SHO), m(ELB), "chest"),
        (f"lower_arm.{side}", m(ELB), m(WRI), f"upper_arm.{side}"),
        (f"upper_leg.{side}", m(HIP), m(KNEE), "hips"),
        (f"lower_leg.{side}", m(KNEE), m(ANKLE), f"upper_leg.{side}"),
        (f"foot.{side}", m(ANKLE), m(ANKLE + Vector((0.02, -0.18, -0.05))), f"lower_leg.{side}"),
    ]

L1 = (KNEE - HIP).length
L2 = (ANKLE - KNEE).length


def idle(p):
    P = {}
    breath = sn(p)
    P["hips"] = {"loc": (0, 0, 0.004 * (1 + breath)), "rot": (0, 2 * sn(p, 1, 0.1), 0)}
    for s in ("L", "R"):
        P[f"upper_leg.{s}"] = {"rot": (0, -2 * sn(p, 1, 0.1), 0)}
    P["spine"] = {"rot": (-1.5 * breath, 0, 2 * sn(p, 1, 0.25))}
    P["chest"] = {"rot": (-1.5 * breath, -1.5 * sn(p, 1, 0.1), 0),
                  "scale": (1 + 0.02 * (0.5 + 0.5 * breath), 1 + 0.02 * (0.5 + 0.5 * breath), 1.0)}
    # the species touch: a big contented head shake that ruffles the fur
    shake = math.exp(-((p - 0.6) / 0.07) ** 2)
    P["head"] = {"rot": (2 * sn(p, 1, 0.5), 0, 14 * shake * math.sin(TAU * 6 * (p - 0.6)) + 3 * sn(p, 1, 0.2))}
    for s, sx in (("L", 1), ("R", -1)):
        P[f"upper_arm.{s}"] = {"rot": (3 * sn(p, 1, 0.2 + 0.5 * (sx < 0)), -sx * 2 * (0.5 + 0.5 * breath), 0)}
        P[f"lower_arm.{s}"] = {"rot": (-8 - 4 * sn(p, 1, 0.35), 0, 0)}
    return P


TAU = 2 * math.pi


def walk(p):
    P = {}
    amp = 26.0
    legs = {}
    for s, sgn in (("L", 1), ("R", -1)):
        c = sgn * cs(p)
        swing = max(0.0, -sgn * sn(p))
        a1 = -amp * c - 8 * swing
        a2 = 6 + 60 * swing ** 1.2
        legs[s] = (a1, a2, c, swing)
    bob = L.planted_bob([(v[0], v[1]) for v in legs.values()], L1, L2) + 0.02 * max(0.0, -cs(p, 2))
    roll = 5.0 * sn(p)
    P["hips"] = {"loc": (0, 0, bob), "rot": (0, roll, -6 * cs(p))}
    P["spine"] = {"rot": (4 + 2 * cs(p, 2), -2.5 * sn(p), 5 * cs(p))}
    P["chest"] = {"rot": (2 + 2 * cs(p, 2, 0.1), -2.0 * sn(p, 1, 0.08), 4 * cs(p))}
    P["head"] = {"rot": (-3 - 3 * cs(p, 2, 0.15), 3 * sn(p, 1, 0.12), -4 * cs(p))}
    for s, sgn in (("L", 1), ("R", -1)):
        a1, a2, c, swing = legs[s]
        P[f"upper_leg.{s}"] = {"rot": (a1, -roll, 0)}
        P[f"lower_leg.{s}"] = {"rot": (a2, 0, 0)}
        P[f"foot.{s}"] = {"rot": (-(a1 + a2) + 12 * swing - 8 * max(0.0, c) ** 2, 0, 0)}
        # long dangly arms swing big and loose
        P[f"upper_arm.{s}"] = {"rot": (28 * c, -sgn * 6, 0)}
        P[f"lower_arm.{s}"] = {"rot": (-10 - 20 * max(0.0, -cs(p, 1, 0.08) * sgn), 0, 0)}
    return P


if __name__ == "__main__":
    L.build_character(CID, geometry, BONES, idle, walk, MATS)
