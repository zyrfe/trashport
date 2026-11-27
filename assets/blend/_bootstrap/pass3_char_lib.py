# Helpers for pass3_char_actions.py: adding new actions to EXISTING character
# .blend files without touching anything else in them.
#
# Unlike characters_lib.py (which builds a character from scratch), nothing
# here creates or edits meshes, armatures, weights or materials. It reads the
# rest pose, solves poses with a small FK/IK layer and linear-blend skinning in
# numpy (the same maths as Blender's Armature modifier), and writes actions
# stored exactly like the generators stored Idle and Walk:
#   - one layered action per pose set, one slot (OB<rig name>), fake user,
#     manual frame range, use_cyclic, a Cycles modifier on every F-curve,
#     Bezier keys with auto-clamped handles, the last key equal to the first;
#   - one muted NLA track per action, named after it, holding one strip;
#   - no active action on the rig, pose reset to rest.
#
# Rotation convention matches characters_lib: a bone's rotation is given as a
# world-axis rotation at rest (a 3x3 matrix here), composed onto its parent's.

import math
import os
import sys

import bpy
import numpy as np
from mathutils import Matrix, Quaternion, Vector

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", "..", ".."))
CHAR_DIR = os.path.join(REPO, "assets", "blend", "characters")
PREVIEW_DIR = os.path.join(REPO, "assets", "blend", "_previews")
ORIGINAL_ACTIONS = ("Idle", "Walk")

I3 = Matrix.Identity(3)


def Rx(deg):
    return Matrix.Rotation(math.radians(deg), 3, "X")


def Ry(deg):
    return Matrix.Rotation(math.radians(deg), 3, "Y")


def Rz(deg):
    return Matrix.Rotation(math.radians(deg), 3, "Z")


def Rax(axis, deg):
    return Matrix.Rotation(math.radians(deg), 3, Vector(axis).normalized())


def rot_between(a, b):
    """Minimal rotation taking direction a onto direction b (3x3)."""
    a = Vector(a).normalized()
    b = Vector(b).normalized()
    return a.rotation_difference(b).to_matrix()


def smooth(x):
    x = max(0.0, min(1.0, x))
    return x * x * (3 - 2 * x)


def sn(p, cycles=1.0, off=0.0):
    return math.sin(2 * math.pi * (p * cycles + off))


def cs(p, cycles=1.0, off=0.0):
    return math.cos(2 * math.pi * (p * cycles + off))


# --------------------------------------------------------------------------
# rig: rest data, FK and skinning
# --------------------------------------------------------------------------

class Rig:
    def __init__(self, arm, mesh):
        self.arm = arm
        self.mesh = mesh
        bones = arm.data.bones
        self.names = [b.name for b in bones]
        self.parent = {b.name: (b.parent.name if b.parent else None) for b in bones}
        self.M = {b.name: b.matrix_local.to_3x3() for b in bones}
        self.head = {b.name: b.head_local.copy() for b in bones}
        self.tail = {b.name: b.tail_local.copy() for b in bones}
        order = []
        seen = set()

        def visit(n):
            if n in seen:
                return
            if self.parent[n]:
                visit(self.parent[n])
            seen.add(n)
            order.append(n)
        for n in self.names:
            visit(n)
        self.order = order
        me = mesh.data
        n = len(me.vertices)
        co = np.empty(n * 3, dtype=np.float64)
        me.vertices.foreach_get("co", co)
        self.rest = co.reshape(n, 3)
        gname = {g.index: g.name for g in mesh.vertex_groups}
        bidx = {nm: i for i, nm in enumerate(self.names)}
        W = np.zeros((n, len(self.names)))
        for v in me.vertices:
            for g in v.groups:
                nm = gname[g.group]
                if nm in bidx:
                    W[v.index, bidx[nm]] += g.weight
        s = W.sum(axis=1, keepdims=True)
        s[s == 0] = 1.0
        self.W = W / s
        self.bidx = bidx
        # material of each vertex (first face that uses it)
        self.vmat = [None] * n
        mats = [s.material.name if s.material else None for s in mesh.material_slots]
        for p in me.polygons:
            for vi in p.vertices:
                if self.vmat[vi] is None:
                    self.vmat[vi] = mats[p.material_index]
        self.vmat = np.array([m or "" for m in self.vmat])

    def has(self, b):
        return b in self.parent

    def length(self, b):
        return (self.tail[b] - self.head[b]).length

    def dominant(self, bones, thr=0.5):
        """Mask of vertices whose summed weight to `bones` is >= thr."""
        idx = [self.bidx[b] for b in bones if b in self.bidx]
        return self.W[:, idx].sum(axis=1) >= thr

    def fk(self, pose):
        """pose: {bone: {"R": 3x3 world-axis rotation, "loc": world offset}}.
        Returns (D, H): per bone the world rotation delta from rest and the
        posed head position."""
        D, H = {}, {}
        for n in self.order:
            spec = pose.get(n, {})
            R = spec.get("R", I3)
            loc = Vector(spec.get("loc", (0, 0, 0)))
            p = self.parent[n]
            if p is None:
                D[n] = R.copy()
                H[n] = self.head[n] + loc
            else:
                D[n] = D[p] @ R
                H[n] = H[p] + D[p] @ (self.head[n] - self.head[p] + loc)
        return D, H

    def point(self, D, H, bone, rest_pt):
        """Where a rest-space point rigidly attached to `bone` ends up."""
        return H[bone] + D[bone] @ (Vector(rest_pt) - self.head[bone])

    def deform(self, pose):
        D, H = self.fk(pose)
        out = np.zeros_like(self.rest)
        for n, i in self.bidx.items():
            w = self.W[:, i]
            if not w.any():
                continue
            m = np.array(D[n])
            t = np.array(H[n]) - m @ np.array(self.head[n])
            out += w[:, None] * (self.rest @ m.T + t)
        return out

    def centroid(self, mask, rest=None):
        pts = self.rest if rest is None else rest
        return Vector(pts[mask].mean(axis=0))


def two_bone(S, T, l1, l2, pole):
    """Elbow/knee position for a two-bone chain from S reaching for T. The
    joint bends toward `pole` (a world direction). Clamps if out of reach.
    Returns (elbow, reached_target)."""
    S, T, pole = Vector(S), Vector(T), Vector(pole)
    d = T - S
    dist = d.length
    reach = l1 + l2
    if dist > reach * 0.9999:
        d = d.normalized() * reach * 0.9999
        dist = d.length
    dist = max(dist, abs(l1 - l2) + 1e-4)
    a = (l1 * l1 - l2 * l2 + dist * dist) / (2 * dist)
    h = math.sqrt(max(l1 * l1 - a * a, 0.0))
    u = d.normalized()
    pv = pole - u * pole.dot(u)
    if pv.length < 1e-6:
        pv = Vector((0, -1, 0)) - u * u.dot(Vector((0, -1, 0)))
    pv.normalize()
    return S + u * a + pv * h, S + d


def aim(rig, D, bone, world_dir, rest_vec=None):
    """World-axis rotation for `bone` so that its rest vector points along
    world_dir, given its parent's world delta in D."""
    p = rig.parent[bone]
    Dp = D[p] if p else I3
    rv = rest_vec if rest_vec is not None else rig.tail[bone] - rig.head[bone]
    return rot_between(rv, Dp.inverted() @ Vector(world_dir))


# --------------------------------------------------------------------------
# writing actions
# --------------------------------------------------------------------------

def channelbag_fcurves(act):
    out = []
    for layer in act.layers:
        for strip in layer.strips:
            for cb in strip.channelbags:
                out += list(cb.fcurves)
    return out


def existing_channels(arm):
    """(bone, kind, index) for every F-curve in the original actions."""
    path_kind = {"rotation_euler": "rot", "location": "loc", "scale": "scale"}
    chans = set()
    for name in ORIGINAL_ACTIONS:
        act = bpy.data.actions.get(name)
        if act is None:
            continue
        for fc in channelbag_fcurves(act):
            bone = fc.data_path.split('"')[1]
            kind = path_kind[fc.data_path.rsplit(".", 1)[1]]
            chans.add((bone, kind, fc.array_index))
    return chans


def remove_actions(arm, names):
    """Remove actions this script added on an earlier run (and their tracks),
    so re-running is idempotent. Never touches Idle or Walk."""
    for n in names:
        assert n not in ORIGINAL_ACTIONS
    ad = arm.animation_data
    if ad is not None:
        for tr in list(ad.nla_tracks):
            if tr.name in names:
                ad.nla_tracks.remove(tr)
    for n in names:
        a = bpy.data.actions.get(n)
        if a is not None:
            bpy.data.actions.remove(a)


def to_local(rig, bone, spec, prev):
    """World-axis rotation / world loc -> the bone's local Euler / location."""
    M = rig.M[bone]
    R = spec.get("R", I3)
    Rl = M.transposed() @ R @ M
    e = Rl.to_euler("XYZ", prev) if prev is not None else Rl.to_euler("XYZ")
    loc = M.transposed() @ Vector(spec.get("loc", (0, 0, 0)))
    s = spec.get("scale", 1.0)
    sc = (s, s, s) if isinstance(s, (int, float)) else tuple(s)
    return e, loc, sc


def add_actions(rig, specs):
    """specs: list of (name, n_frames, n_keys, pose_fn(phase) -> pose dict).
    Keys every channel the original actions key (at rest where unused) plus
    every channel the new poses move, so switching actions resets the pose."""
    arm = rig.arm
    base = existing_channels(arm)
    rest = {"rot": 0.0, "loc": 0.0, "scale": 1.0}
    sampled = {}
    for name, nf, nk, fn in specs:
        vals = {}
        prev = {}
        poses = [fn(k / nk) for k in range(nk)]
        for k, pose in enumerate(poses):
            for bone in rig.names:
                spec = pose.get(bone, {})
                e, loc, sc = to_local(rig, bone, spec, prev.get(bone))
                prev[bone] = e
                vals.setdefault((bone, "rot"), []).append(tuple(e))
                vals.setdefault((bone, "loc"), []).append(tuple(loc))
                vals.setdefault((bone, "scale"), []).append(tuple(sc))
        for key in vals:
            vals[key].append(vals[key][0])      # last key equals the first: seamless loop
        sampled[name] = vals
    live = set(base)
    for name in sampled:
        for (bone, kind), seq in sampled[name].items():
            for i in range(3):
                if any(abs(v[i] - rest[kind]) > 1e-5 for v in seq):
                    live.add((bone, kind, i))
    path = {"rot": "rotation_euler", "loc": "location", "scale": "scale"}
    ad = arm.animation_data or arm.animation_data_create()
    assert ad.action is None
    actions = []
    for name, nf, nk, fn in specs:
        act = bpy.data.actions.new(name)
        ad.action = act
        for (bone, kind, i) in sorted(live, key=lambda c: (rig.names.index(c[0]), c[1], c[2])):
            seq = sampled[name][(bone, kind)]
            fc = act.fcurve_ensure_for_datablock(arm, f'pose.bones["{bone}"].{path[kind]}', index=i,
                                                 group_name=bone)
            kp = fc.keyframe_points
            kp.add(len(seq))
            for k, v in enumerate(seq):
                kp[k].co = (1 + nf * k / nk, v[i])
                kp[k].interpolation = "BEZIER"
                kp[k].handle_left_type = "AUTO_CLAMPED"
                kp[k].handle_right_type = "AUTO_CLAMPED"
            fc.modifiers.new("CYCLES")
            fc.update()
        act.use_fake_user = True
        act.use_frame_range = True
        act.frame_start = 1
        act.frame_end = 1 + nf
        act.use_cyclic = True
        actions.append(act)
    ad.action = None
    for act in actions:
        tr = ad.nla_tracks.new()
        tr.name = act.name
        st = tr.strips.new(act.name, 1, act)
        st.action_slot = act.slots[0]
        tr.mute = True
    for pb in arm.pose.bones:
        pb.location = (0, 0, 0)
        pb.rotation_euler = (0, 0, 0)
        pb.scale = (1, 1, 1)
    return actions, live - base


def apply_pose(rig, pose):
    """Set pose bones directly (for Blender-side evaluation in checks)."""
    for pb in rig.arm.pose.bones:
        e, loc, sc = to_local(rig, pb.name, pose.get(pb.name, {}), None)
        pb.rotation_euler = e
        pb.location = loc
        pb.scale = sc


def find_rig():
    exp = bpy.data.collections["Export"]
    arm = next(o for o in exp.all_objects if o.type == "ARMATURE")
    mesh = next(o for o in exp.all_objects if o.type == "MESH")
    return arm, mesh


def save_in_place():
    """Save over the opened file exactly as the generators did (uncompressed,
    no .blend1 backup)."""
    bpy.context.scene.frame_set(1)
    bpy.context.preferences.filepaths.save_version = 0
    bpy.ops.wm.save_mainfile(compress=False)
