"""One-time construction of Pay Dirt. Edit the resulting rock_vendor.blend thereafter."""
import math
import sys
from pathlib import Path
import random

sys.path.insert(0, str(Path(__file__).resolve().parent))
import bpy
from mathutils import Matrix
import props_lib as L

ID = "rock_vendor"
if (Path(L.BLEND_ROOT) / "props" / (ID + ".blend")).exists() and "--replace-generated" not in sys.argv:
    raise FileExistsError("The editable Blender source already exists.")
L.new_scene()
for name, color in {
    "petrol": "#214C50", "marigold": "#FFC053", "ore_shadow": "#574453",
    "ore_rind": "#F2C8A0", "jam": "#8B4C9C", "quartz": "#E195ED",
    "salt": "#CF753E", "salt_vein": "#FFE19C",
}.items():
    L.M(name, color, emit=.20 if name in {"jam", "quartz", "salt", "marigold", "salt_vein"} else 0)

def front(x, y, z):
    return L.frame_from((x, y, z), (1, 0, 0), (0, 0, 1))

def plate(size, loc, mat, name, bevel=0.02):
    return L.box(size, loc, mat, name=name, bevel=bevel, seg=2 if bevel >= .05 else 1)

def label(word, size, loc, mat):
    # A single printed face stays legible at game scale and costs few triangles.
    curve = bpy.data.curves.new(word, "FONT")
    curve.body, curve.size = word, size
    curve.align_x, curve.align_y, curve.resolution_u = "CENTER", "CENTER", 2
    obj = bpy.data.objects.new(word, curve)
    L.export_col().objects.link(obj)
    graph = bpy.context.evaluated_depsgraph_get()
    mesh = bpy.data.meshes.new_from_object(obj.evaluated_get(graph), depsgraph=graph)
    bpy.data.objects.remove(obj)
    letters = bpy.data.objects.new(word, mesh)
    L.export_col().objects.link(letters)
    mesh.transform(Matrix.Translation(loc) @ Matrix.Rotation(math.pi/2, 4, "X"))
    mesh.materials.append(L.M(mat))

def drum(profile, loc, material, name, sides=12):
    return L.lathe(profile, loc, material, verts=sides, name=name)

def nugget(x, y, z, r, flavour, seed):
    """A broken nodule, built in bands so its mineral seam wraps around the stone."""
    rng = random.Random(seed)
    outline = [rng.uniform(.69, 1.16) for _ in range(6)]
    rings = [(0, .64), (.24, 1), (.32, 1.02), (.65, .89), (.77, .51)]
    mats = ("ore_shadow", "ore_rind", "jam", "quartz") if flavour == 0 else (
        "salt", "salt_vein", "salt", "marigold")
    spin, tilt = rng.random() * 6, rng.uniform(-.32, .32)
    layers = []
    for h, radius in rings:
        layer = []
        for j, wobble in enumerate(outline):
            a = spin + math.tau*j/6
            dx = math.cos(a)*r*radius*wobble
            dy = math.sin(a)*r*radius*wobble*.84
            layer.append((x+dx, y+dy, z+r*h*1.45+tilt*dx+dy*.24))
        layers.append(layer)
    for lo, hi, mat in zip(layers, layers[1:], mats):
        for j in range(6):
            k = (j+1) % 6
            L.ngon([lo[j], lo[k], hi[k], hi[j]], mat, "nodule_stratum")
    L.ngon(layers[0][::-1], mats[0])
    L.ngon(layers[-1], mats[-1], "fresh_break")

# Cast enamel base. The raised cheeks leave a real, shadowed delivery opening.
plate((1.35,.66,.12), (0,.02,.06), "rubber", "skid")
plate((1.54,.77,.22), (0,.01,.21), "teal", "toe", .055)
plate((1.49,.51,.48), (0,.14,.49), "petrol", "delivery_recess")
for x in (-.52,.52):
    plate((.5,.77,.58), (x,.01,.54), "teal", "cheek", .055)
plate((1.56,.8,.19), (0,0,.84), "teal", "gearbox", .05)
plate((1.6,.84,.08), (0,0,.96), "cream", "enamel_lip")
plate((.54,.27,.05), (0,-.30,.36), "cream", "catch_tray")
plate((.54,.04,.06), (0,-.422,.38), "rust", "catch_lip")
nugget(-.055,-.278,.393,.115,0,713)

# The oversized, three-spoke handwheel advances one pocket of the feed drum.
wheel = (.52,-.393,.62)
L.cyl(.148,.055,wheel,"petrol",rot=(90,0,0))
L.torus(.122,.024,(.52,-.435,.62),(90,0,0),"hazard_yellow",seg=18)
for j in range(3):
    a = math.tau*j/3
    L.tube([(.52,-.44,.62),(.52+.12*math.cos(a),-.44,.62+.12*math.sin(a))],.016,"hazard_yellow")
L.cyl(.035,.04,(.52,-.448,.62),"steel",verts=8,rot=(90,0,0))
L.cyl(.026,.052,(.64,-.458,.62),"rust",verts=8,rot=(90,0,0))
plate((.29,.019,.17),(-.52,-.388,.58),"petrol","coin_plate")
plate((.14,.012,.024),(-.52,-.402,.60),"rubber","coin_slot")
label("1 TURN",.042,(-.52,-.402,.55),"cream")
label("PAY DIRT",.145,(0,-.406,.842),"cream")

# Two refillable octagonal bins. Leave headroom to read the stock through the glass.
for i, (cx, title) in enumerate([(-.40,"JAM GEODES"),(.40,"SUN SALTS")]):
    loc = (cx,.015,1.0)
    drum([(0.16,0),(.17,.08),(.33,.23),(.33,.27)],loc,"rust","metering_funnel")
    drum([(.32,.26),(.325,.29)],loc,"cream","collar")
    L.lathe([(.31,.29),(.32,.69),(.28,.76)],loc,"glass",verts=12,cap=False,name="hopper_glass")
    drum([(.31,.745),(.33,.78),(.32,.81),(.21,.86)],loc,"teal","lid")
    drum([(.095,.85),(.10,.88),(.065,.91)],loc,"cream","lid_knob")
    for row, count in enumerate((5,4,3)):
        for j in range(count):
            a = j*math.tau/count + row*.62
            r = .158 if row < 2 else .139
            nugget(cx+r*math.cos(a),.015+r*math.sin(a),1.285+row*.118,.114+.013*(j%2),i,37*i+11*row+j)
    nugget(cx,.018,1.57,.118,i,17)
    plate((.55,.026,.112),(cx,-.318,1.258),"petrol","flavour_tab")
    label(title,.061,(cx,-.334,1.258),"cream")

# The slider on the deck points toward the selected hopper.
plate((.33,.095,.016),(0,-.27,1.008),"petrol","selector_track")
plate((.065,.108,.038),(-.094,-.27,1.03),"marigold","selector_thumb",.008)

# Side panel carries the trade mark: a cut geode in section.
side = L.frame_from((.775,.02,.56),(0,1,0),(0,0,1))
outline = [(-.20,.015),(-.11,.14),(.08,.16),(.21,.035),(.13,-.11),(-.07,-.15)]
for s,depth,mat in [(1,.004,"cream"),(.73,.008,"jam"),(.41,.012,"quartz")]:
    L.prism([[(x*s,y*s) for x,y in outline]],side,depth,mat,name="geode_badge")
# Group by functional part for future edits; geometry and sockets stay in Export.
rock_faces = [o for o in L.export_col().objects if o.name.startswith(("nodule_stratum","fresh_break","ngon"))]
L.join(rock_faces,"edible_ore")
L.socket("use",(0,-.82,0),face=(0,1))
L.save("props",ID)
