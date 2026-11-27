# Adds Sit, Eat and Work actions to the EXISTING character .blend files.
#
#   Blender -b --python pass3_char_actions.py -- axolotl [toad bruiser ...] [--dry]
#
# Opens assets/blend/characters/<id>.blend, adds three actions (stored like
# Idle and Walk: one slot, fake user, manual frame range, Cycles modifiers,
# one muted NLA track each, no active action) and saves the file in place.
# It does not regenerate or edit the mesh, armature, weights, materials, Idle
# or Walk. Re-running replaces only the actions this script added before.
# --dry solves and reports without saving.
#
#   Sit   48 frames (2.0 s)  seated on a 0.5 m seat; the origin is the seat
#                            socket, so the bum rests at z = 0 and the feet
#                            reach down toward the floor at z = -0.5
#   Eat   36 frames (1.5 s)  the same seat, right hand to the mouth and back
#   Work  28 frames (1.17 s) standing, both hands busy at counter height
#                            (0.95 m) just beyond the counter's near edge
#
# Seat and counter numbers come from props/table_set (seat_N at z 0.5, table
# top 0.76, edge 0.24 from the seat centre) and props/service_counter (top
# 0.95, near edge 0.42 in front of socket.staff).

import math
import os
import sys

import bpy
import numpy as np
from mathutils import Vector

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pass3_char_lib as PL  # noqa: E402
from pass3_char_lib import I3, Rx, Ry, Rz, Rax, sn, cs, smooth, two_bone, aim  # noqa: E402

NEW_ACTIONS = ("Sit", "Eat", "Work")
SIT_FRAMES, SIT_KEYS = 48, 24
EAT_FRAMES, EAT_KEYS = 36, 18
WORK_FRAMES, WORK_KEYS = 28, 14

SEAT_CONTACT = -0.012      # the bum settles 1 cm into the cushion
FLOOR = -0.5               # floor under a 0.5 m seat, in seat space
CUSHION_R = 0.215          # table_set stool cushion radius (with its chrome band)
TABLE_Z = 0.262            # table top above the seat
TABLE_EDGE = -0.24         # near edge of the table, in front of the seat
COUNTER_Z = 0.95           # service_counter top
COUNTER_EDGE = -0.42       # its near edge, in front of socket.staff

# Per character: torso chain with lean weights, head chain, where the arms
# hang from, pelvis tilt when seated (degrees back; tips an apron or a belly
# up onto the lap), seated torso lean, work lean, tails, contact exclusions,
# and preferences for the seat solve.
#   work_y / work_x: where the hands work, in front of socket.staff (the
#   till sits between them at x = -0.25..0.25, 0.58 m ahead)
#   work_head: extra head pitch looking down at the hands
CFG = {
    "axolotl": dict(torso=[("spine", 1.0)], heads=[("head", 1.0)], arm_parent="spine",
                    tilt=32, sit_lean=6, work_lean=12, tails=["tail.1", "tail.2"],
                    loose=["apron", "rag"], hy_pref=-0.03, work_y=-0.47, work_head=12),
    "toad": dict(torso=[("spine", 1.0)], heads=[("head", 1.0)], arm_parent="spine",
                 tilt=18, sit_lean=4, work_lean=5, tails=[], loose=[], hy_pref=0.0, work_y=-0.43,
                 work_head=-3, eat_lean=(1, 2), tau_max=27),
    "bruiser": dict(torso=[("spine", 0.45), ("chest", 0.55)], heads=[("head", 1.0)], arm_parent="chest",
                    tilt=22, sit_lean=8, work_lean=14, tails=[], loose=["towel"], hy_pref=0.0, work_y=-0.49,
                    work_head=10),
    "octopod": dict(torso=[("spine", 1.0)], heads=[("head", 1.0)], arm_parent="spine",
                    tilt=0, sit_lean=4, work_lean=12, tails=[], loose=[], hy_pref=0.04, work_y=-0.43,
                    work_head=6, eat_pole_z=0.8),
    "lizard": dict(torso=[("spine", 1.0)], heads=[("neck", 0.35), ("head", 0.65)], arm_parent="spine",
                   tilt=26, sit_lean=6, work_lean=12, tails=["tail.1", "tail.2", "tail.3"],
                   loose=[], hy_pref=-0.02, work_y=-0.49, work_head=12),
    "shaggy": dict(torso=[("spine", 0.55), ("chest", 0.45)], heads=[("head", 1.0)], arm_parent="chest",
                   tilt=10, sit_lean=6, work_lean=12, tails=[], loose=[], hy_pref=0.0, work_y=-0.49,
                   work_head=10, tau_max=18),
}
WORK_X = (-0.34, 0.32)      # right hand wipes left of the till, left hand presses right of it

TENTACLES = [("tentacle.front", 270), ("tentacle.front.L", 330), ("tentacle.back.L", 30),
             ("tentacle.back", 90), ("tentacle.back.R", 150), ("tentacle.front.R", 210)]
SIDES = (("L", 1), ("R", -1))


def V(*a):
    return Vector(a)


class Character:
    def __init__(self, cid, rig):
        self.cid = cid
        self.rig = rig
        self.C = CFG[cid]
        self.octo = cid == "octopod"
        self.report = {}
        r = rig
        # rest hand centres and sizes (the hand is the far end of lower_arm)
        self.hand = {}
        self.hand_r = {}
        self.m_hand = {}
        for s, sx in SIDES:
            b = f"lower_arm.{s}"
            h, t = r.head[b], r.tail[b]
            d = (t - h)
            ln = d.length
            d.normalize()
            mk = r.dominant([b], 0.5)
            tt = (r.rest - np.array(h)) @ np.array(d) / ln
            hm = mk & (tt > (0.7 if self.octo else 0.9))
            c = r.centroid(hm)
            self.m_hand[s] = hm
            self.hand[s] = c
            self.hand_r[s] = float(np.percentile(np.linalg.norm(r.rest[hm] - np.array(c), axis=1), 90))
        mm = r.vmat == "mouth"
        self.mouth = r.centroid(mm)
        self.mouth.y = float(r.rest[mm][:, 1].min())        # front surface of the mouth
        self.legs = not self.octo
        if self.legs:
            th = "upper_leg.L"
            mk = r.dominant([th], 0.5)
            a, b = np.array(r.head[th]), np.array(r.tail[th])
            ab = b - a
            t = np.clip(((r.rest[mk] - a) @ ab) / (ab @ ab), 0, 1)
            dist = np.linalg.norm(r.rest[mk] - (a + t[:, None] * ab), axis=1)
            self.thigh_r = float(np.percentile(dist, 85))
        # masks
        names = r.names
        legb = [n for n in names if n.startswith(("lower_leg", "foot"))]
        self.m_feet = r.dominant(legb, 0.5)
        self.m_legs = r.dominant([n for n in names if n.startswith(("upper_leg", "lower_leg", "foot"))], 0.5)
        self.m_tail = r.dominant(self.C["tails"], 0.5) if self.C["tails"] else np.zeros(len(r.rest), bool)
        self.m_arms = r.dominant([n for n in names if "_arm." in n], 0.5)
        loose = np.isin(r.vmat, self.C["loose"])
        self.m_contact = ~(self.m_feet | self.m_arms | self.m_tail | loose)
        if self.octo:
            self.m_tent2 = r.dominant([n + ".2" for n, _ in TENTACLES], 0.5)
            self.m_tent = r.dominant([n + suf for n, _ in TENTACLES for suf in (".1", ".2")], 0.5)
            self.m_contact = ~(self.m_arms | self.m_tent2)

    # ------------------------------------------------------------------ body
    def body(self, pose, hips_loc, hips_R, lean, twist=0.0, side=0.0, head_pitch=0.0, head_yaw=0.0,
             head_roll=0.0):
        """Hips, torso chain and head. `lean` is the torso's forward pitch from
        vertical (the torso counter-rotates the pelvis tilt)."""
        pose["hips"] = {"loc": hips_loc, "R": hips_R}
        # torso: undo the pelvis rotation, then lean
        D, _ = self.rig.fk(pose)
        torso = self.C["torso"]
        first = True
        for b, w in torso:
            R = Rz(twist * w) @ Ry(side * w) @ Rx(lean * w)
            if first:
                R = D["hips"].inverted() @ R
                first = False
            pose[b] = {"R": R}
        for b, w in self.C["heads"]:
            pose[b] = {"R": Rz(head_yaw * w) @ Rx(head_pitch * w) @ Ry(head_roll * w)}
        return pose

    def arm(self, pose, side, target, pole):
        r = self.rig
        ua, la = f"upper_arm.{side}", f"lower_arm.{side}"
        D, H = r.fk(pose)
        S = H[ua]
        l1 = r.length(ua)
        v2 = self.hand[side] - r.head[la]
        E, T = two_bone(S, target, l1, v2.length, pole)
        pose[ua] = {"R": aim(r, D, ua, E - S)}
        D, H = r.fk(pose)
        pose[la] = {"R": aim(r, D, la, T - H[la], rest_vec=v2)}
        return (T - Vector(target)).length

    def arm_on(self, pose, side, target, pole, surface_z, lift=0.0):
        """IK the hand to `target`, then slide it up or down so the lowest
        point of the hand rests on a surface at surface_z (plus `lift`)."""
        t = Vector(target)
        miss = 0.0
        for _ in range(3):
            miss = self.arm(pose, side, t, pole)
            low = self.rig.deform(pose)[self.m_hand[side], 2].min()
            dz = surface_z + 0.004 + lift - low
            if abs(dz) < 0.002:
                break
            t = t + V(0, 0, dz)
        return miss

    def legs_seated(self, pose, s, phi, tau, splay=0.06, swing=(0.0, 0.0), out=8.0):
        r = self.rig
        for (side, sx), sw in zip(SIDES, swing):
            th, sh, ft = f"upper_leg.{side}", f"lower_leg.{side}", f"foot.{side}"
            D, H = r.fk(pose)
            d1 = V(sx * splay, -math.cos(math.radians(s)), -math.sin(math.radians(s)))
            pose[th] = {"R": aim(r, D, th, d1)}
            D, H = r.fk(pose)
            a = math.radians(phi + sw)
            d2 = V(sx * splay * 0.6, -math.sin(a), -math.cos(a))
            pose[sh] = {"R": aim(r, D, sh, d2)}
            D, H = r.fk(pose)
            pose[ft] = {"R": D[sh].inverted() @ Rz(sx * out) @ Rx(tau + 0.5 * sw)}
        return pose

    def legs_planted(self, pose):
        """Two-bone IK keeping each ankle at rest, foot at its rest attitude."""
        r = self.rig
        for side, sx in SIDES:
            th, sh, ft = f"upper_leg.{side}", f"lower_leg.{side}", f"foot.{side}"
            hr, kr, ar = r.head[th], r.head[sh], r.head[ft]
            u = (ar - hr).normalized()
            pole = (kr - hr) - u * (kr - hr).dot(u)
            pole = pole.normalized() * 0.5 + V(0, -1, 0) if pole.length > 1e-4 else V(0, -1, 0)
            D, H = r.fk(pose)
            K, A = two_bone(H[th], ar, r.length(th), (ar - kr).length, D["hips"] @ pole)
            pose[th] = {"R": aim(r, D, th, K - H[th], rest_vec=kr - hr)}
            D, H = r.fk(pose)
            pose[sh] = {"R": aim(r, D, sh, A - H[sh], rest_vec=ar - kr)}
            D, H = r.fk(pose)
            pose[ft] = {"R": D[sh].inverted()}
        return pose

    # ------------------------------------------------------------------ seat solve
    def seat_pose(self, hy, s, phi, tau, hz=0.0, swing=(0.0, 0.0)):
        C = self.C
        pose = {}
        self.body(pose, V(0, hy, hz), Rx(-C["tilt"]), C["sit_lean"])
        self.legs_seated(pose, s, phi, tau, swing=swing)
        return pose

    def solve_seat(self):
        r = self.rig
        best = None
        rxy_c = None
        for hy in np.arange(-0.12, 0.081, 0.02):
            for s in range(0, 41, 5):
                for phi in range(-10, 26, 5):
                    for tau in range(0, self.C.get("tau_max", 45) + 1, 9):
                        pose = self.seat_pose(hy, s, phi, tau)
                        Vt = r.deform(pose)
                        rxy = np.hypot(Vt[:, 0], Vt[:, 1])
                        cm = self.m_contact & (rxy < 0.2)
                        if not cm.any():
                            continue
                        hz = SEAT_CONTACT - Vt[cm, 2].min()
                        z = Vt[:, 2] + hz
                        feet = z[self.m_feet].min()
                        # leg parts inside the cushion (between its top and its chrome band)
                        inside = self.m_legs & (rxy < CUSHION_R) & (z < -0.022) & (z > -0.095)
                        pen = float(np.sum(np.minimum(-0.022 - z[inside], 0.05)))
                        gap = max(0.0, feet - (FLOOR + 0.01))
                        sink = max(0.0, FLOOR - 0.005 - feet)
                        Vz = Vt.copy()
                        Vz[:, 2] = z
                        tclip = table_clip(Vz[~self.m_arms], margin=0.02)
                        score = (4.0 * gap + 60.0 * sink + 0.4 * pen + 0.003 * s + 0.0025 * tau
                                 + 0.002 * abs(phi - 5) + 1.0 * abs(hy - C_pref(self)) + 0.05 * tclip)
                        if best is None or score < best[0]:
                            best = (score, float(hy), s, phi, tau, float(hz), float(feet), pen)
        _, hy, s, phi, tau, hz, feet, pen = best
        self.seat = dict(hy=hy, s=s, phi=phi, tau=tau, hz=hz, feet=feet, pen=pen)
        self.report["seat"] = {k: round(v, 3) if isinstance(v, float) else v for k, v in self.seat.items()}
        self.dangling = feet > FLOOR + 0.06

    def solve_seat_octo(self):
        """The octopod settles onto its tentacles: they splay over the seat
        and droop over its edge."""
        r = self.rig
        best = None
        for sig in range(0, 46, 3):
            for droop in range(40, 91, 10):
                pose = self.octo_seat_pose(sig, droop, 0.0)
                Vt = r.deform(pose)
                rxy = np.hypot(Vt[:, 0], Vt[:, 1])
                cm = self.m_contact & (rxy < 0.2)
                hz = SEAT_CONTACT - Vt[cm, 2].min()
                z = Vt[:, 2] + hz
                inside = self.m_tent & (rxy < CUSHION_R) & (rxy > 0.12) & (z < -0.022) & (z > -0.095)
                pen = float(np.sum(np.minimum(-0.022 - z[inside], 0.05)))
                low = z.min()
                score = 0.4 * pen + 2.0 * max(0.0, hz + 0.32) + 0.004 * abs(sig - 20) + 60 * max(0.0, -0.5 - low)
                if best is None or score < best[0]:
                    best = (score, sig, droop, float(hz), pen, float(low))
        _, sig, droop, hz, pen, low = best
        self.seat = dict(sig=sig, droop=droop, hz=hz, pen=pen, low=low)
        self.report["seat"] = {k: round(v, 3) if isinstance(v, float) else v for k, v in self.seat.items()}
        self.dangling = False

    def octo_seat_pose(self, sig, droop, hz, wave=0.0, p=0.0):
        pose = {}
        self.body(pose, V(0, self.C["hy_pref"], hz), I3, self.C["sit_lean"])
        self.octo_tentacles(pose, sig, droop, wave, p)
        return pose

    def octo_tentacles(self, pose, sig, droop, wave=0.0, p=0.0, per=None):
        r = self.rig
        for i, (name, ang) in enumerate(TENTACLES):
            a = math.radians(ang)
            d = V(math.cos(a), math.sin(a), 0)
            sg = per[i] if per is not None else sig
            w = wave * sn(p, 1, i / 6)
            D, H = r.fk(pose)
            d1 = d * math.cos(math.radians(sg + w)) - V(0, 0, 1) * math.sin(math.radians(sg + w))
            pose[name + ".1"] = {"R": aim(r, D, name + ".1", d1)}
            if droop is None:
                pose[name + ".2"] = {"R": Rax(d.cross(V(0, 0, 1)), 1.5 * w)}
            else:
                D, H = r.fk(pose)
                dd = math.radians(droop + 2 * w)
                d2 = d * math.cos(dd) - V(0, 0, 1) * math.sin(dd)
                pose[name + ".2"] = {"R": aim(r, D, name + ".2", d2)}
        return pose

    # ------------------------------------------------------------------ extras
    def extras(self, pose, mode, p):
        r = self.rig
        cid = self.cid
        if cid == "axolotl":
            amp = {"sit": 0.6, "eat": 0.5, "work": 0.8}[mode]
            cyc = {"sit": 3, "eat": 2, "work": 2}[mode]
            for s, sx in SIDES:
                f = 1 if s == "L" else -1
                for i in range(3):
                    pose[f"gill.{s}.{i + 1}"] = {"R": Rz(sx * amp * 4 * sn(p, cyc, 0.18 * i + 0.3))
                                                 @ Ry(f * amp * 9 * sn(p, cyc, 0.18 * i + 0.1))
                                                 @ Rx(amp * 6 * sn(p, cyc, 0.18 * i))}
        if cid == "toad":
            if mode == "sit":
                puff = max(0.0, sn(p, 1, 0.1)) ** 1.5
            elif mode == "eat":
                puff = math.exp(-((p - 0.62) / 0.08) ** 2)       # a big gulp after the bite
            else:
                puff = 0.3 * max(0.0, sn(p, 2)) ** 2
            pose["throat"] = {"scale": (1 + 0.3 * puff, 1 + 0.16 * puff, 1 + 0.3 * puff)}
        if cid == "octopod":
            br = 0.5 + 0.5 * sn(p)
            pose["head"]["scale"] = (1 + 0.03 * br, 1 + 0.025 * br, 1 + 0.04 * br)
        tails = self.C["tails"]
        if tails:
            if mode in ("sit", "eat"):
                self.seated_tail(pose, p)
            else:
                sway = sn(p)
                for k, b in enumerate(tails):
                    pose[b] = {"R": Rz((5 + 3 * k) * sn(p, 1, -0.1 * k)) @ Rx(2 * cs(p, 2, 0.1 * k))}
        return pose

    def seated_tail(self, pose, p):
        """Tail laid back over the seat and hanging off its back edge."""
        r = self.rig
        tails = self.C["tails"]
        sway = sn(p, 1, 0.1)
        D, H = r.fk(pose)
        if self.cid == "axolotl":
            dirs = [V(0.25 + 0.05 * sway, 1, -0.02), V(0.5 + 0.1 * sway, 0.55, -1)]
        else:   # lizard: long tail over the back, down, then along the floor
            dirs = [V(0.18 + 0.04 * sway, 1, -0.12), V(0.35 + 0.08 * sway, 0.35, -1),
                    V(0.9 + 0.1 * sway, 0.2, -0.05)]
        for b, d in zip(tails, dirs):
            pose[b] = {"R": aim(r, D, b, d)}
            D, H = r.fk(pose)

    # ------------------------------------------------------------------ actions
    def sit(self, p):
        st = self.seat
        if self.octo:
            pose = {}
            breath = sn(p)
            self.body(pose, V(0, self.C["hy_pref"], st["hz"] + 0.004 * breath), I3, self.C["sit_lean"] + 1.2 * breath,
                      head_yaw=7 * sn(p, 1, 0.15), head_pitch=2 * sn(p, 1, 0.55), head_roll=2 * sn(p, 1, 0.35))
            self.octo_tentacles(pose, st["sig"], st["droop"], wave=2.5, p=p)
            for s, sx in SIDES:
                tgt = V(sx * 0.2, -0.24, 0.14 + 0.01 * breath)
                self.arm(pose, s, tgt, V(sx, 0.2, 0.3))
            return self.extras(pose, "sit", p)
        pose = {}
        breath = sn(p)
        sw = 5.0 if self.dangling else 1.0      # dangling feet swing gently, out of step
        self.body(pose, V(0, st["hy"], st["hz"]), Rx(-self.C["tilt"]), self.C["sit_lean"] + 1.5 * breath,
                  twist=1.5 * sn(p, 1, 0.3), side=1.0 * sn(p, 1, 0.1),
                  head_pitch=-2 + 2.5 * sn(p, 1, 0.55), head_yaw=9 * sn(p, 1, 0.15) ** 3,
                  head_roll=2.5 * sn(p, 1, 0.35))
        self.legs_seated(pose, st["s"], st["phi"], st["tau"], swing=(sw * sn(p), -sw * sn(p, 1, 0.12)))
        self.hands_on_lap(pose, p)
        return self.extras(pose, "sit", p)

    def hands_on_lap(self, pose, p):
        r = self.rig
        D, H = r.fk(pose)
        for s, sx in SIDES:
            th, sh = f"upper_leg.{s}", f"lower_leg.{s}"
            hp, kp = H[th], H[sh]
            up = V(0, 0, 1)
            tgt = hp + (kp - hp) * 0.66 + up * (self.thigh_r + self.hand_r[s] * 0.75) + V(sx * 0.01, 0, 0)
            self.arm(pose, s, tgt, V(sx, 0.6, -0.1))

    def eat_hand_path(self, p):
        """0 at the plate, 1 at the mouth. Up quickly, a bite, back down,
        a little scoop at the plate."""
        if p < 0.08:
            return 0.0
        if p < 0.34:
            return smooth((p - 0.08) / 0.26)
        if p < 0.56:
            return 1.0
        if p < 0.84:
            return 1.0 - smooth((p - 0.56) / 0.28)
        return 0.0

    def eat(self, p):
        st = self.seat
        k = self.eat_hand_path(p)
        bite = math.exp(-((p - 0.42) / 0.05) ** 2)
        chew = (math.sin(2 * math.pi * 3 * (p - 0.4)) if 0.4 < p < 0.95 else 0.0) * (1 - smooth((p - 0.8) / 0.15))
        pose = {}
        if self.octo:
            self.body(pose, V(0, self.C["hy_pref"], st["hz"]), I3, self.C["sit_lean"] + 3 + 4 * k,
                      head_pitch=4 * k + 2 * chew, head_yaw=-4 * k)
            self.octo_tentacles(pose, st["sig"], st["droop"], wave=1.5, p=p)
        else:
            el0, el1 = self.C.get("eat_lean", (4, 5))
            self.body(pose, V(0, st["hy"], st["hz"]), Rx(-self.C["tilt"]), self.C["sit_lean"] + el0 + el1 * k,
                      twist=-4 * k, head_pitch=-1 + 7 * k + 2.5 * chew, head_yaw=-3 * k)
            sw = 2.0 if self.dangling else 0.0
            self.legs_seated(pose, st["s"], st["phi"], st["tau"], swing=(sw * sn(p), -sw * sn(p, 1, 0.2)))
        r = self.rig
        D, H = r.fk(pose)
        mouth = r.point(D, H, "head", self.mouth)
        hr = self.hand_r["R"]
        # left hand steadies the bowl/plate at the table's edge
        pz = self.C.get("eat_pole_z", -0.7)
        self.arm_on(pose, "L", V(0.12, -0.3, TABLE_Z + 0.05), V(1, 0.3, pz), TABLE_Z)
        # right hand: at the plate (resting on the table), up to the mouth, back
        q = (p - 0.84) % 1.0
        scoop = 0.015 * math.sin(math.pi * q / 0.24) if q < 0.24 else 0.0
        p0 = V(-0.09 + 0.02 * sn(p, 2), -0.31, TABLE_Z + 0.05)
        if k <= 0.0:
            self.arm_on(pose, "R", p0, V(-1, 0.4, pz), TABLE_Z, lift=scoop)
        else:
            # the plate position, settled on the table, is where the lift starts
            probe = dict(pose)
            self.arm_on(probe, "R", p0, V(-1, 0.4, pz), TABLE_Z)
            D0, H0 = r.fk(probe)
            p0s = r.point(D0, H0, "lower_arm.R", self.hand["R"])
            p1 = mouth + V(-0.02, -(hr + 0.045), -0.015) + V(0, -0.015 * bite, 0.01 * bite)
            tgt = p0s.lerp(p1, k) + V(-0.06, -0.04, 0.05) * math.sin(math.pi * k)
            self.arm(pose, "R", tgt, V(-1, 0.4, pz))
        return self.extras(pose, "eat", p)

    def work(self, p):
        C = self.C
        r = self.rig
        bob = 0.5 - 0.5 * cs(p, 2)                 # two dips per loop
        pose = {}
        if self.octo:
            lift = self.work_lift
            self.body(pose, V(0, -0.02, lift - 0.01 * bob), Rz(3 * sn(p)), C["work_lean"] + 2 * bob,
                      twist=4 * sn(p), head_pitch=C["work_head"] + 3 * sn(p, 2, 0.1), head_yaw=4 * sn(p, 1, 0.2))
            self.octo_tentacles(pose, None, None, wave=0.0, p=p, per=self.work_sig(lift - 0.01 * bob))
        else:
            self.body(pose, V(0, -0.01, -0.016 * bob), Rz(3 * sn(p)) @ Ry(1.5 * sn(p, 1, 0.25)),
                      C["work_lean"] + 2.5 * bob, twist=5 * sn(p), side=1.5 * sn(p, 1, 0.25),
                      head_pitch=C["work_head"] + 3 * sn(p, 2, 0.1), head_yaw=5 * sn(p, 1, 0.2))
            self.legs_planted(pose)
        y = C["work_y"]
        xr, xl = WORK_X
        # right hand: one wiping circle per loop, flat on the counter
        rt = V(xr + 0.07 * cs(p), y + 0.03 * sn(p), COUNTER_Z + 0.06)
        # left hand: two presses (till keys, a spatula flip, a hammer tap)
        tap = max(0.0, sn(p, 2, 0.1)) ** 1.5
        lt = V(xl, y + 0.01, COUNTER_Z + 0.06)
        miss_r = self.arm_on(pose, "R", rt, V(-1, 0.6, -0.9), COUNTER_Z)
        miss_l = self.arm_on(pose, "L", lt, V(1, 0.6, -0.9), COUNTER_Z, lift=0.075 * tap)
        self.work_miss = max(getattr(self, "work_miss", 0.0), miss_r, miss_l)
        return self.extras(pose, "work", p)

    # octopod: rise on the tentacles to reach the counter, as far as they allow
    def prep_work_octo(self):
        self._sig_cache = {}
        r = self.rig
        self.work_lift = 0.0
        for k in range(16, -1, -1):
            lift = k * 0.01
            pose = {}
            self.body(pose, V(0, 0, lift), I3, 0.0)
            self.octo_tentacles(pose, 75.0, None)
            if r.deform(pose)[self.m_tent2, 2].min() <= 0.0:
                self.work_lift = lift
                break
        self.report["work_lift"] = self.work_lift

    def work_sig(self, hz):
        key = round(hz, 4)
        if key in self._sig_cache:
            return self._sig_cache[key]
        r = self.rig
        lo, hi = 0.0, 89.0
        for _ in range(22):
            mid = (lo + hi) / 2
            pose = {}
            self.body(pose, V(0, 0, hz), I3, 0.0)
            self.octo_tentacles(pose, mid, None)
            z = r.deform(pose)[self.m_tent2, 2].min()
            if z > 0.0:
                lo = mid
            else:
                hi = mid
        res = [lo] * 6
        self._sig_cache[key] = res
        return res


def C_pref(ch):
    return ch.C["hy_pref"]


# --------------------------------------------------------------------------
# checks on the solved poses (numpy skinning; the Blender-side check is in
# pass3_char_check.py)
# --------------------------------------------------------------------------

def table_clip(Vt, margin=0.0):
    """Vertices inside table_set's top slab, seat space (table centre 0.71 ahead)."""
    d = np.hypot(Vt[:, 0], Vt[:, 1] + 0.71)
    return int(np.sum((d < 0.475 + margin) & (Vt[:, 2] > 0.205 - margin) & (Vt[:, 2] < TABLE_Z - 0.004)))


def counter_clip(Vt):
    """Vertices inside service_counter's top slab or body, socket.staff space."""
    inside = (Vt[:, 1] < COUNTER_EDGE) & (Vt[:, 2] < COUNTER_Z - 0.004) & (np.abs(Vt[:, 0]) < 0.97)
    till = (Vt[:, 1] < -0.6) & (np.abs(Vt[:, 0]) < 0.23) & (Vt[:, 2] < COUNTER_Z + 0.27)
    return int(np.sum(inside)), int(np.sum(till))


def run(cid, dry=False):
    path = os.path.join(PL.CHAR_DIR, cid + ".blend")
    bpy.ops.wm.open_mainfile(filepath=path)
    arm, mesh = PL.find_rig()
    PL.remove_actions(arm, NEW_ACTIONS)
    rig = PL.Rig(arm, mesh)
    ch = Character(cid, rig)
    if ch.octo:
        ch.solve_seat_octo()
        ch.prep_work_octo()
    else:
        ch.solve_seat()
    rep = ch.report
    # numeric sweep of each action
    for name, nf, fn in (("Sit", SIT_FRAMES, ch.sit), ("Eat", EAT_FRAMES, ch.eat), ("Work", WORK_FRAMES, ch.work)):
        lows, tclip, cclip = [], 0, (0, 0)
        for k in range(12):
            Vt = rig.deform(fn(k / 12))
            lows.append(float(Vt[:, 2].min()))
            if name != "Work":
                tclip = max(tclip, table_clip(Vt))
            else:
                c = counter_clip(Vt)
                cclip = (max(cclip[0], c[0]), max(cclip[1], c[1]))
        rep[name] = {"min_z": round(min(lows), 3), "max_min_z": round(max(lows), 3)}
        if name != "Work":
            rep[name]["table_clip_verts"] = tclip
        else:
            rep[name]["counter_clip_verts"] = cclip
    rep["work_reach_miss"] = round(getattr(ch, "work_miss", 0.0), 3)
    rep["hand_r"] = {s: round(v, 3) for s, v in ch.hand_r.items()}
    print("SOLVE", cid, rep)
    if dry:
        return ch
    acts, extra = PL.add_actions(rig, [("Sit", SIT_FRAMES, SIT_KEYS, ch.sit),
                                       ("Eat", EAT_FRAMES, EAT_KEYS, ch.eat),
                                       ("Work", WORK_FRAMES, WORK_KEYS, ch.work)])
    print("ADDED", cid, [a.name for a in acts], "extra channels beyond Idle/Walk:", sorted(extra))
    PL.save_in_place()
    print("SAVED", path)
    return ch


if __name__ == "__main__":
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    dry = "--dry" in argv
    for cid in [a for a in argv if not a.startswith("--")]:
        run(cid, dry)
