# Source recipe for the room staff's headwear. Uses the same hat opening
# and forward axis as janitor_cap and tech_hardhat.
import math
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import props_lib as L


def clerk_cap():
    L.M("station_plum", "#76439D", 0.76)
    L.M("plum_shadow", "#392442", 0.68)
    L.M("brass_braid", "#FFC864", 0.42, 0.3)
    parts = []

    def slant(co):
        co.y *= 0.94
        co.z += max(0, co.z - 0.045) * (-co.y * 2.5)
        return co

    crown = L.lathe([(0.19, 0), (0.194, 0.049), (0.209, 0.089),
                     (0.202, 0.144), (0.178, 0.154), (0.0, 0.159)],
                    mat="station_plum", verts=40, name="pillbox")
    parts.append(L.deform(crown, slant))
    for z, h, radius, mat in [(0.009, 0.036, 0.196, "plum_shadow"),
                               (0.042, 0.009, 0.197, "brass_braid"),
                               (0.137, 0.007, 0.204, "brass_braid")]:
        ring = L.lathe([(radius - 0.005, z), (radius, z), (radius, z + h),
                        (radius - 0.005, z + h)], mat=mat, verts=40)
        parts.append(L.deform(ring, slant))
    # A short lacquered peak and a brass winged ticket on the raised front.
    outline = [(0.177 * math.cos(a), -0.042 - 0.202 * math.sin(a))
               for a in [math.pi * i / 20 for i in range(21)]]
    parts.append(L.prism([outline], L.frame_from((0, 0, 0.026), (1, 0, 0), (0, 1, 0.11)),
                         0.012, "plum_shadow", bevel=0.004))
    front = L.frame_from((0, -0.194, 0.114), (1, 0, 0), (0, 0, 1))
    wing = [(-0.087, 0.01), (-0.034, 0.01), (-0.018, -0.014), (-0.063, -0.009)]
    parts.append(L.prism([wing, [(-x, z) for x, z in reversed(wing)],
                          [(0, 0.027), (0.025, 0.001), (0, -0.024), (-0.025, 0.001)]],
                         front, 0.006, "brass_braid"))
    return parts


def cook_toque():
    L.M("linen", "#FFF0D2", 0.9)
    L.M("paprika", "#BA392F", 0.77)
    # The cloth pleats flare above the fitted band, with a slightly lopsided crown.
    def pleat(co):
        phi = math.atan2(co.y, co.x)
        puff = min(1, max(0, (co.z - 0.068) / 0.07))
        radius = 1 + 0.093 * math.cos(12 * phi) * puff
        co.x = co.x * radius + 0.023 * puff
        co.y *= radius * 0.95
        co.z += 0.043 * co.x * puff
        return co

    crown = L.lathe([(0.19, 0), (0.19, 0.06), (0.188, 0.107),
                     (0.217, 0.143), (0.241, 0.20), (0.226, 0.258),
                     (0.164, 0.285), (0.082, 0.298), (0, 0.301)],
                    mat="linen", verts=96, name="pleated_crown")
    parts = [L.deform(crown, pleat)]
    for z, h in [(0.012, 0.025), (0.046, 0.009)]:
        hem = L.lathe([(0.191, z), (0.194, z + 0.002), (0.194, z + h), (0.191, z + h)],
                      mat="paprika", verts=32)
        parts.append(L.deform(hem, pleat))
    return parts


if __name__ == "__main__":
    for name, make in [("clerk_cap", clerk_cap), ("cook_toque", cook_toque)]:
        L.new_scene()
        L.join(make(), name)
        L.setup_preview(az=20, el=24, margin=1.3)
        L.save("props", name)
