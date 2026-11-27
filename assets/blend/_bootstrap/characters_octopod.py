# ONE-TIME BOOTSTRAP GENERATOR for assets/blend/characters/octopod.blend.
# Re-running this script OVERWRITES octopod.blend and destroys any manual edits
# made to it in Blender. The .blend is the source of truth; this is kept only
# for reference.
#
#   Blender -b --python characters_octopod.py
#
# Purple octopus traveller in a glass dome helmet, riding on a skirt of six
# tentacles, two tentacle arms, utility harness with an air tank. ~1.3 m.
# No leg bones: it shuffles on its tentacles.

import math
import os
import sys

from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import characters_lib as L  # noqa: E402
from characters_lib import (cs, sn, ellipsoid, tube, torus, decal, band_decal, ellipse2d, eye,  # noqa: E402
                            surface_point, ellipsoid_normal, aim, chain_weights, grin2d)

CID = "octopod"

MATS = {
    "skin": ("#9A62CF", {"rough": 0.45}),
    "skin_light": ("#D2B0F0", {"rough": 0.5}),
    "mouth": ("#3B1D4F", {"rough": 0.4}),
    "eye_white": ("#FAF8F5", {"rough": 0.2}),
    "pupil": ("#141018", {"rough": 0.15}),
    "highlight": ("#FFFFFF", {"rough": 0.1}),
    "glass": (L.PALETTE["glass"], {"rough": 0.05, "alpha": 0.22}),
    "glint": ("#FFFFFF", {"rough": 0.1, "alpha": 0.75}),
    "metal": (L.PALETTE["metal"], {"rough": 0.4, "metal": 0.6}),
    "hazard": (L.PALETTE["hazard"], {"rough": 0.45}),
    "harness": (L.PALETTE["cream"], {"rough": 0.7}),
    "belt": (L.PALETTE["sand"], {"rough": 0.65}),
    "pouch": (L.PALETTE["rust"], {"rough": 0.7}),
    "hose": (L.PALETTE["teal"], {"rough": 0.5}),
    "light": (L.PALETTE["neon_red"], {"rough": 0.3, "emission": L.PALETTE["neon_red"], "emission_strength": 3.0}),
}

BODY_C = Vector((0, 0.0, 0.56))
BODY_R = (0.25, 0.23, 0.22)
HEAD_C = Vector((0, 0.02, 1.0))
HEAD_R = (0.23, 0.22, 0.245)
DOME_C = Vector((0, 0.0, 0.99))
DOME_R = 0.31
COLLAR_Z = 0.775

# lower tentacles: name, angle (degrees CCW from +X; 270 = front)
TENTACLES = [
    ("tentacle.front", 270),
    ("tentacle.front.L", 330),
    ("tentacle.back.L", 30),
    ("tentacle.back", 90),
    ("tentacle.back.R", 150),
    ("tentacle.front.R", 210),
]
SHO = Vector((0.22, -0.02, 0.66))


def tdir(ang):
    a = math.radians(ang)
    return Vector((math.cos(a), math.sin(a), 0.0))


def tentacle_path(ang):
    d = tdir(ang)
    z = Vector((0, 0, 1))
    return [d * 0.1 + z * 0.42, d * 0.2 + z * 0.27, d * 0.3 + z * 0.085, d * 0.38 + z * 0.03,
            d * 0.43 + z * 0.075, d * 0.415 + z * 0.13]


def arm_path(sx):
    return [Vector((sx * SHO.x, SHO.y, SHO.z)), Vector((sx * 0.31, -0.03, 0.56)), Vector((sx * 0.35, -0.06, 0.42)),
            Vector((sx * 0.34, -0.11, 0.32)), Vector((sx * 0.3, -0.13, 0.31))]


def geometry(B):
    # ---------------- tentacle skirt ----------------
    for name, ang in TENTACLES:
        pts = tentacle_path(ang)
        w = chain_weights([name + ".1", name + ".2"], overlap=0.3)
        radii = [(0.075, 0.095), (0.07, 0.085), (0.055, 0.065), (0.042, 0.05), (0.03, 0.033), (0.015, 0.016)]
        B.add(tube(pts, radii, seg=9, smooth=2, up=(0, 0, 1)), "skin", wfn=w, label="tentacle")
        d = tdir(ang)
        # suckers on the outside of the curled tip
        for k, (t, sz) in enumerate(((0.83, 0.024), (0.93, 0.017))):
            path = L.catmull(pts, 2)
            p = path[int(t * (len(path) - 1))]
            outward = (d * 0.9 + Vector((0, 0, -0.2))).normalized()
            B.add(ellipsoid(p + outward * (0.04 - 0.012 * k), (sz, sz, sz * 0.45), seg=(6, 3), rot=aim(outward)),
                  "skin_light", name + ".2", label="sucker")

    # ---------------- body + harness ----------------
    B.add(ellipsoid(BODY_C, BODY_R, seg=(18, 10)), "skin", "spine", label="body")
    B.add(ellipsoid((0, 0, 0.42), (0.2, 0.2, 0.1), seg=(14, 6)), "skin", "hips", label="skirt")
    # cross straps on the chest
    for sx in (1, -1):
        pts = [(sx * 0.17, 0.17), (-sx * 0.15, -0.12)]
        B.add(band_decal(BODY_C, BODY_R, pts, 0.022, out=0.007, depth=0.02, taper=1.0, max_edge=0.03), "harness",
              "spine", label="strap")
    B.add(ellipsoid(surface_point(BODY_C, BODY_R, (0, -1, 0.05)), (0.035, 0.015, 0.035), seg=(8, 4),
                    e=(0.5, 0.5)), "hazard", "spine", label="buckle")
    # belt with pouches
    B.add(torus((0, 0, 0.46), 0.225, 0.03, seg=(20, 4), scale=(1.0, 0.95, 1.0), e=0.6), "belt", "hips",
          label="belt")
    for ang in (-35, 35, 180 + 40):
        a = math.radians(ang - 90)
        d = Vector((math.cos(a), math.sin(a), 0))
        B.add(ellipsoid(Vector((0, 0, 0.44)) + d * 0.25, (0.05, 0.035, 0.055), seg=(8, 5), e=(0.45, 0.45),
                        rot=aim(d, (0, -1, 0))), "pouch", "hips", label="pouch")
    # air tank on the back, hose to the collar
    tank = Vector((0, 0.27, 0.62))
    B.add(tube([tank + Vector((0, 0, -0.13)), tank + Vector((0, 0, 0.13))], [0.085], seg=12), "metal", "spine",
          label="tank")
    B.add(torus(tank + Vector((0, 0, 0.03)), 0.087, 0.014, seg=(12, 4)), "hazard", "spine", label="tank")
    B.add(ellipsoid(tank + Vector((0, 0, 0.22)), (0.018, 0.018, 0.018), seg=(6, 4)), "light", "spine",
          label="light")
    B.add(tube([tank + Vector((0, 0, 0.2)), tank + Vector((0, 0.0, 0.215))], [0.008], seg=5, caps=("flat", "flat")),
          "metal", "spine", label="tank")
    B.add(tube([tank + Vector((0.05, -0.02, 0.12)), Vector((0.14, 0.24, 0.8)), Vector((0.2, 0.12, COLLAR_Z + 0.02))],
               [0.018], seg=6, smooth=3), "hose", "spine", label="hose")

    # ---------------- collar + dome ----------------
    B.add(torus((0, 0, COLLAR_Z), 0.235, 0.045, seg=(22, 6), e=0.7), "metal", "spine", label="collar")
    B.add(torus((0, 0, COLLAR_Z + 0.03), 0.225, 0.016, seg=(22, 4)), "hazard", "spine", label="collar")
    flat = COLLAR_Z + 0.015 - DOME_C.z

    def dome_def(v):
        v = v.copy()
        if v.z < flat:
            v.z = flat
        return v
    B.add(ellipsoid(DOME_C, (DOME_R, DOME_R, DOME_R), seg=(22, 12), deform=dome_def), "glass", "spine",
          label="dome")
    # glint on the dome
    gpts = [(-0.06 + 0.1 * math.cos(a), 0.06 + 0.12 * math.sin(a)) for a in
            [math.radians(100 + 12 * i) for i in range(7)]]
    B.add(band_decal(DOME_C, (DOME_R,) * 3, gpts, 0.012, view=(-0.4, -1, 0.35), out=0.004, depth=0.002,
                     taper=0.3), "glint", "spine", label="glint")

    # ---------------- head ----------------
    def mantle(v):
        v = v.copy()
        if v.z > 0:
            v.y += 0.06 * (v.z / HEAD_R[2]) ** 2
        return v
    B.add(ellipsoid(HEAD_C, HEAD_R, seg=(20, 14), deform=mantle), "skin", "head", label="head")
    for sx in (1, -1):
        dirn = Vector((sx * 0.42, -0.88, -0.08))
        p = surface_point(HEAD_C, HEAD_R, dirn)
        n = ellipsoid_normal(HEAD_C, HEAD_R, p)
        eye(B, p - n * 0.02, 0.062, (n + Vector((-sx * 0.3, -0.5, 0.1))).normalized(), "head", pupil=0.66,
            flat=0.5, hl_size=0.24, hl_side=sx)
        # little brow bump above each eye
        B.add(ellipsoid(p + n * 0.01 + Vector((0, 0, 0.065)), (0.045, 0.02, 0.016), seg=(8, 4),
                        rot=(0, sx * -12, 0)), "skin", "head", label="brow")
    hz = 0.875 - HEAD_C.z
    B.add(decal(HEAD_C, HEAD_R, grin2d(0, hz, 0.06, 0.035, corner_lift=0.012, n=10, top_sag=0.004), rings=2,
                out=0.004, depth=0.02), "mouth", "head", label="mouth")
    # cheek spots
    for sx in (1, -1):
        B.add(decal(HEAD_C, HEAD_R, ellipse2d(sx * 0.14, 0.885 - HEAD_C.z, 0.025, 0.016, n=10),
                    view=(sx * 0.6, -1, 0), rings=1, out=0.003, depth=0.01), "skin_light", "head", label="spot")
    # spots on the mantle
    for k, (dx, dy, dz, r) in enumerate(((0.3, -0.3, 0.8, 0.03), (-0.45, -0.1, 0.7, 0.025),
                                        (0.6, 0.3, 0.6, 0.028), (-0.2, 0.5, 0.75, 0.032),
                                        (0.05, 0.1, 1.0, 0.026), (-0.65, 0.35, 0.4, 0.022))):
        p = surface_point(HEAD_C, HEAD_R, (dx, dy, dz))
        p = mantle(p - HEAD_C) + HEAD_C
        B.add(ellipsoid(p, (r, r, r * 0.4), seg=(6, 3), rot=aim(p - HEAD_C)), "skin_light", "head", label="spot")

    # ---------------- tentacle arms ----------------
    for sx in (1,):
        pts = arm_path(sx)
        w = chain_weights(["upper_arm.L", "lower_arm.L"], overlap=0.3)
        g = tube(pts, [0.065, 0.055, 0.045, 0.032, 0.016], seg=8, smooth=2)
        B.add_sym(g, "skin", wfn=w, label="arm")
        B.add_sym(ellipsoid(pts[3] + Vector((sx * 0.025, -0.02, -0.02)), (0.016, 0.016, 0.007), seg=(6, 3),
                            rot=aim((1, -0.5, -0.6))), "skin_light", "lower_arm.L", label="sucker")


BONES = [
    ("root", (0, 0, 0), (0, 0.25, 0), None),
    ("hips", (0, 0, 0.36), (0, 0, 0.5), "root"),
    ("spine", (0, 0, 0.48), (0, 0, 0.76), "hips"),
    ("head", (0, 0.0, 0.78), (0, 0.02, 1.2), "spine"),
]
for name, ang in TENTACLES:
    pts = tentacle_path(ang)
    BONES.append((name + ".1", tuple(pts[0]), tuple(pts[2]), "hips"))
    BONES.append((name + ".2", tuple(pts[2]), tuple(pts[5]), name + ".1"))
for side, sx in (("L", 1), ("R", -1)):
    pts = arm_path(sx)
    BONES.append((f"upper_arm.{side}", tuple(pts[0]), tuple(pts[2]), "spine"))
    BONES.append((f"lower_arm.{side}", tuple(pts[2]), tuple(pts[4]), f"upper_arm.{side}"))


def lift_axis(ang):
    """World axis about which a positive rotation lifts this tentacle's tip."""
    d = tdir(ang)
    return tuple(d.cross(Vector((0, 0, 1))))


def idle(p):
    P = {}
    breath = sn(p)
    P["hips"] = {"loc": (0, 0, 0.003 * (1 + breath))}
    P["spine"] = {"rot": (-1.2 * breath, 1.5 * sn(p, 1, 0.2), 0)}
    # mantle breathing inside the dome
    P["head"] = {"rot": (2 * sn(p, 1, 0.5), -3 * sn(p, 1, 0.25), 4 * sn(p, 1, 0.1)),
                 "scale": (1 + 0.035 * (0.5 + 0.5 * breath), 1 + 0.03 * (0.5 + 0.5 * breath),
                           1 + 0.05 * (0.5 + 0.5 * breath))}
    for i, (name, ang) in enumerate(TENTACLES):
        ax = lift_axis(ang)
        P[name + ".1"] = {"rot": [(ax, 1.5 * (0.5 + 0.5 * sn(p, 1, i / 6))), ((0, 0, 1), 3 * sn(p, 1, i / 6 + 0.3))]}
        curl = 6 * sn(p, 2, i / 6)
        if name == "tentacle.front.L":
            # the species touch: this tip curls up and taps, twice
            curl = 10 + 38 * max(0.0, sn(p, 2, 0.05)) ** 1.5
        P[name + ".2"] = {"rot": [(ax, curl)]}
    for s, sx in (("L", 1), ("R", -1)):
        P[f"upper_arm.{s}"] = {"rot": (3 * sn(p, 1, 0.2 + 0.5 * (sx < 0)), -sx * 3 * sn(p, 1, 0.1), 0)}
        P[f"lower_arm.{s}"] = {"rot": (-6 - 6 * sn(p, 1, 0.35 + 0.5 * (sx < 0)), -sx * 4 * sn(p, 2, 0.2), 0)}
    return P


def walk(p):
    P = {}
    # two shuffle waves per second ripple round the skirt
    P["hips"] = {"loc": (0, 0, 0.012 * (0.5 + 0.5 * sn(p, 2, 0.15))), "rot": (3, 3.5 * sn(p), 4 * cs(p))}
    P["spine"] = {"rot": (3 + 2 * cs(p, 2, 0.1), -2.5 * sn(p, 1, 0.08), -3 * cs(p))}
    P["head"] = {"rot": (-3 - 2.5 * cs(p, 2, 0.2), 3 * sn(p, 1, 0.15), -3 * cs(p, 1, 0.1)),
                 "scale": (1.0, 1.0, 1 + 0.025 * cs(p, 2, 0.25))}
    for i, (name, ang) in enumerate(TENTACLES):
        d = tdir(ang)
        ax = lift_axis(ang)
        ph = 2 * p + i / 6.0
        step = math.sin(math.pi * (ph % 1.0) / 0.45) if (ph % 1.0) < 0.45 else 0.0
        lift = 20 * step ** 1.2
        # side tentacles swing forward while lifted and push back while planted
        fwd = -1 if d.x > 0.1 else (1 if d.x < -0.1 else 0)
        sweep = fwd * 9 * math.cos(2 * math.pi * ((ph % 1.0) - 0.22))
        P[name + ".1"] = {"rot": [(ax, lift), ((0, 0, 1), sweep)]}
        P[name + ".2"] = {"rot": [(ax, 6 + 26 * step)]}
    for s, sgn in (("L", 1), ("R", -1)):
        c = sgn * cs(p)
        P[f"upper_arm.{s}"] = {"rot": (22 * c, -sgn * 6, 0)}
        P[f"lower_arm.{s}"] = {"rot": (-12 - 22 * max(0.0, -c), sgn * 8 * sn(p, 1, 0.2), 0)}
    return P


if __name__ == "__main__":
    L.build_character(CID, geometry, BONES, idle, walk, MATS)
