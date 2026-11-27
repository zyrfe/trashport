# Mechanical checks for the "bay" batch .blend files (shop, diner, restroom and
# lounge furniture). Read-only: opens each file and reports, never saves.
#
# Reuses props_check.main() unchanged by swapping in this batch's asset table,
# then checks which way every socket faces: a use or staff socket's -Y must
# point at the object, a table seat's at the table, a sofa seat's out (-Y).
#
# Run: Blender -b --python assets/blend/_bootstrap/bay_check.py [-- id ...]

import os
import sys

import bpy
from mathutils import Vector

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import props_check  # noqa: E402

# id: (category, footprint x, footprint y, triangle budget, required sockets)
BAY_ASSETS = {
    "service_counter": ("props", 2, 1, 5000, ["use", "staff"]),
    "grill_unit": ("props", 2, 1, 5000, ["staff"]),
    "table_set": ("props", 2, 2, 5000, ["seat_1", "seat_2", "seat_3", "seat_4"]),
    "shop_shelf": ("props", 2, 1, 5000, ["use"]),
    "display_rack": ("props", 1, 1, 5000, ["use"]),
    "toilet_stall": ("props", 1, 1, 5000, ["use"]),
    "sink_unit": ("props", 1, 1, 5000, ["use"]),
    "sofa": ("props", 2, 1, 5000, ["seat_1", "seat_2", "use"]),
    "planter": ("props", 1, 1, 5000, []),
    "sign_food": ("props", 1, 1, 5000, []),
    "sign_shop": ("props", 1, 1, 5000, []),
    "sign_restroom": ("props", 1, 1, 5000, []),
    "arcade_cabinet": ("props", 1, 1, 5000, ["use"]),
    "jukebox": ("props", 1, 1, 5000, ["use"]),
    "bar_stool": ("props", 1, 1, 5000, ["seat_1"]),
    "noodle_counter": ("props", 2, 1, 5000, ["use", "staff"]),
}

# sockets that face out (-Y) instead of toward the object's centre
FACE_OUT = {("sofa", "seat_1"), ("sofa", "seat_2"), ("bar_stool", "seat_1")}

props_check.ASSETS.clear()
props_check.ASSETS.update(BAY_ASSETS)


def facing():
    only = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    print("\n==== SOCKET FACING ====")
    ok_all = True
    for aid, (cat, *_r) in BAY_ASSETS.items():
        if only and aid not in only:
            continue
        path = os.path.join(props_check.ROOT, cat, aid + ".blend")
        if not os.path.exists(path):
            continue
        bpy.ops.wm.open_mainfile(filepath=path)
        for o in sorted(bpy.data.collections["Export"].all_objects, key=lambda o: o.name):
            if o.type != "EMPTY" or not o.name.startswith("socket."):
                continue
            name = o.name[len("socket."):]
            p = o.matrix_world.translation
            fwd = o.matrix_world.to_3x3() @ Vector((0, -1, 0))
            if (aid, name) in FACE_OUT:
                want = Vector((0, -1, 0))
            else:
                want = Vector((-p.x, -p.y, 0))
                want = want.normalized() if want.length > 1e-6 else Vector((0, 1, 0))
            good = fwd.dot(want) > 0.98
            ok_all &= good
            print(f"{'OK  ' if good else 'BAD '} {aid:15s} {o.name:14s} at ({p.x:+.2f}, {p.y:+.2f}, {p.z:.2f}) "
                  f"-Y -> ({fwd.x:+.2f}, {fwd.y:+.2f}, {fwd.z:+.2f})")
    print("ALL SOCKETS FACE RIGHT" if ok_all else "SOME SOCKETS FACE WRONG")


if __name__ == "__main__":
    props_check.main()
    facing()
