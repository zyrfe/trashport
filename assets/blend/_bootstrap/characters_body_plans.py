"""Bootstrap two locomotion studies. Existing .blend sources are never replaced."""
import math
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import characters_lib as L
from characters_lib import ellipsoid as oval, tube, sn
from mathutils import Vector

MATS = {key: (value,) for key, value in {
    "amber": "#E59B50", "rust": "#AC563E", "toe": "#493C50",
    "teal": "#287F81", "cream": "#F9DF9B", "sage": "#87BF94",
    "sole": "#D6D69A", "shell": "#B96048", "ridge": "#F3B879",
    "bag": "#3E7383", "strap": "#54465B", "eye_white": "#FFF4D6",
    "pupil": "#302F3F", "highlight": "#FFFFFF",
}.items()}

ROOT = ("root", (0,0,0), (0,0,.12), None)
# One leading leg and two outriggers. Keep pad contacts within a tile.
LEGS = []
for name, x, y in [("fore",0,-1),("port",-.87,.5),("starboard",.87,.5)]:
    LEGS.append((name, (.15*x,.15*y,1.01), (.38*x,.38*y,.64), (.37*x,.37*y,.065)))
TRI_BONES = [ROOT, ("body",(0,0,.98),(0,0,1.26),"root"),
             ("head",(0,0,1.24),(0,0,1.53),"body")]
for name, hip, knee, pad in LEGS:
    TRI_BONES += [(name,hip,knee,"body"),(name+"_shin",knee,pad,name)]

def tripod(B):
    for name, hip, knee, pad in LEGS:
        shin = name+"_shin"
        B.add(tube([hip,knee],[.113,.078],seg=12),"amber",name)
        B.add(oval(knee,(.095,.093,.105)),"rust",shin)
        B.add(tube([knee,pad],[.070,.050],seg=12),"amber",shin)
        B.add(oval((pad[0],pad[1]-.022,.067),(.094,.139,.065),e=(.76,.87)),"toe",shin)
    B.add(oval((0,0,1.13),(.285,.24,.29)),"amber","body")
    B.add(oval((0,0,1.19),(.293,.245,.105)),"teal","body")
    B.add(oval((0,-.03,1.47),(.30,.238,.25),e=(.84,.80)),"amber","head")
    for x in (-1,1):
        B.add(tube([(.17*x,.012,1.59),(.295*x,.095,1.73),(.307*x,.14,1.79)],
                   [.105,.066,.015],seg=11),"rust","head")
        L.eye(B,(x*.132,-.222,1.51),.080,(x*.14,-1,.035),"head")
    # Long prehensile lip can reach controls while all three pads stay planted.
    B.add(tube([(0,-.213,1.43),(.016,-.284,1.36),(.045,-.326,1.25),(.08,-.36,1.28)],
               [.067,.052,.039,.021],seg=11,smooth=2),"amber","head")
    B.add(oval((.235,-.05,1.045),(.102,.145,.12),e=(.53,.55)),"bag","body")
    B.add(tube([(.20,-.092,1.35),(.175,-.202,1.29),(.21,-.18,1.14),(.248,-.13,1.10)],
               [.026,.028],seg=8),"cream","body")

def tripod_idle(p):
    return {"head":{"rot":(2*sn(p),0,4*sn(p,1,.2))}}

def tripod_walk(p):
    pose = tripod_idle(p)
    for i,(name,*_) in enumerate(LEGS):
        phase = (p + i/3) % 1
        # Two thirds of a cycle in stance. Fold the shin during its return.
        swing = max(0, math.sin(math.pi*phase*3)) if phase < 1/3 else 0
        stride = -math.cos(math.pi*phase*3) if phase < 1/3 else math.cos(math.pi*(phase-1/3)*1.5)
        pose[name] = {"rot":(-12*stride-7*swing,0,0),"loc":(0,0,.095*swing)}
        pose[name+"_shin"] = {"rot":(12*swing,0,0)}
    return pose

FOOT = ["sole_tail","sole_mid","sole_front"]
SNAIL_BONES = [ROOT, ("mantle",(0,.09,.20),(0,.09,.55),"root"),
               ("head",(0,-.29,.24),(0,-.43,.43),"root")]
for i,name in enumerate(FOOT):
    y = .36-i*.34
    SNAIL_BONES.append((name,(0,y,.12),(0,y-.16,.12),"root"))
for s,x in [("L",1),("R",-1)]:
    SNAIL_BONES.append(("stalk."+s,(x*.087,-.47,.39),(x*.165,-.50,.65),"head"))

def snail(B):
    weight = L.chain_weights(FOOT,.22)
    def sole_weight(t,v):
        return weight(max(0,min(1,(.56-v.y)/1.09)),v)
    B.add(oval((0,.015,.14),(.255,.55,.135),(28,12),e=(.78,.86)), "sage",wfn=sole_weight)
    B.add(oval((0,.015,.067),(.26,.545,.065),(28,10),e=(.66,.86)), "sole",wfn=sole_weight)
    B.add(oval((0,-.365,.28),(.173,.181,.199)), "sage","head")
    B.add(tube([(-.059,-.52,.282),(0,-.545,.265),(.059,-.52,.282)],[.008,.008],seg=7),
          "strap","head")
    for s,x in [("L",1),("R",-1)]:
        stalk = "stalk."+s
        tip = (x*.164,-.514,.638)
        B.add(tube([(x*.087,-.469,.397),(x*.125,-.486,.535),tip],[.041,.029,.04]),"sage",stalk)
        L.eye(B,tip,.061,(x*.21,-1,.05),stalk)
        B.add(tube([(x*.10,-.475,.29),(x*.162,-.55,.285),(x*.193,-.585,.31)],
                   [.032,.022,.012],seg=9),"sage","head")
    # Shell whorl follows each domed flank, so the silhouette works from either side.
    B.add(oval((0,.095,.49),(.245,.365,.35),(26,16)),"shell","mantle")
    for side in (-1,1):
        points = []
        for i in range(58):
            r = .045+.90*i/57
            a = .40+math.tau*1.48*i/57
            points.append((side*(.245*math.sqrt(1-r*r)+.003),.095+.365*r*math.cos(a),
                           .49+.35*r*math.sin(a)))
        B.add(tube(points,[.013,.022],seg=8),"ridge","mantle")
    # The shell doubles as luggage: a rolled teal blanket and two cream tie-downs.
    B.add(tube([(-.198,.085,.823),(.198,.085,.823)],[.068,.068]),"bag","mantle")
    for x in (-.12,.12):
        B.add(tube([(x,-.06,.74),(x,.035,.872),(x,.10,.893),(x,.155,.852),(x,.214,.762)],
                   [.014,.014],seg=7),"cream","mantle")

def snail_idle(p):
    return {"stalk.L":{"rot":(3*sn(p),3*sn(p,1,.13),0)},
            "stalk.R":{"rot":(2*sn(p,1,.3),-4*sn(p),0)}}

def snail_walk(p):
    pose = snail_idle(p)
    for i,name in enumerate(FOOT):
        wave = sn(p,1,i/3)
        pose[name] = {"loc":(0,.035*wave,.013*(wave+1))}
    pose["head"] = {"rot":(3*sn(p),0,0),"loc":(0,.014*sn(p),0)}
    pose["mantle"] = {"rot":(0,1.7*sn(p),0)}
    return pose

for cid, geo, rig, idle, walk in [
    ("trivet",tripod,TRI_BONES,tripod_idle,tripod_walk),
    ("whorl",snail,SNAIL_BONES,snail_idle,snail_walk)
]:
    if not (Path(L.CHAR_DIR)/(cid+".blend")).exists():
        L.build_character(cid,geo,rig,idle,walk,MATS,walk_keys=24)
