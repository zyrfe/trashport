// Floors and the ground: the standard PBR material with, on top faces,
// subtle tile patterns per floor type, grime read from the level's grime
// texture (one texel per tile, sampled bilinearly through a little domain
// warp so stages blend softly across tiles; red is the grime value, green
// whether the tile is encrusted), and an optional tile field overlay drawn
// as a heat map, hatched where tiles are encrusted.
//
// The floor pattern comes in through uv.x (0 none, 1 concrete, 2 tiles,
// 3 metal, 4 lino). Everything is computed in uniform control flow and
// masked, so derivatives stay valid.

import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};

struct SurfaceParams {
    // Tile rectangle the textures cover: min x, min z, size x, size z.
    area: vec4<f32>,
    // Grime stage thresholds, 0..1: scuffed, dirty, filthy; w unused.
    stages: vec4<f32>,
    // x: draw floor patterns, y: grime strength, z: overlay strength,
    // w: unused.
    flags: vec4<f32>,
    // Room tint. x: strength of every room's tint (0 turns it off),
    // y: extra strength while the room tool is out, z: the tag of the
    // selected room (or -1), w: unused.
    rooms: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> surface: SurfaceParams;
@group(constants::MATERIAL_BIND_GROUP) @binding(101) var grime_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(102) var grime_sampler: sampler;
@group(constants::MATERIAL_BIND_GROUP) @binding(103) var overlay_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(104) var overlay_sampler: sampler;
// One texel per tile: the room type's colour, and in alpha the room's tag
// (0 for no room), so neighbouring rooms can be told apart for outlines.
@group(constants::MATERIAL_BIND_GROUP) @binding(105) var room_texture: texture_2d<f32>;

fn hash2(p: vec2<f32>) -> f32 {
    let q = fract(p * vec2<f32>(0.1031, 0.1030));
    let r = q + dot(q, q.yx + 33.33);
    return fract((r.x + r.y) * r.x);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash2(i);
    let b = hash2(i + vec2<f32>(1.0, 0.0));
    let c = hash2(i + vec2<f32>(0.0, 1.0));
    let d = hash2(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// Cellular noise: the distance to the nearest cell point, and how much
// further the second nearest is (small along the cracks between cells).
fn cells(p: vec2<f32>) -> vec2<f32> {
    let i = floor(p);
    let f = fract(p);
    var d1 = 8.0;
    var d2 = 8.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let g = vec2<f32>(f32(x), f32(y));
            let o = vec2<f32>(hash2(i + g), hash2(i + g + vec2<f32>(31.7, 17.3)));
            let r = g + o - f;
            let d = dot(r, r);
            let closer = d < d1;
            d2 = select(min(d2, d), d1, closer);
            d1 = select(d1, d, closer);
        }
    }
    let n1 = sqrt(d1);
    return vec2<f32>(n1, sqrt(d2) - n1);
}

fn fbm(p: vec2<f32>) -> f32 {
    return vnoise(p) * 0.55 + vnoise(p * 2.13 + vec2<f32>(5.2, 1.3)) * 0.3
        + vnoise(p * 4.37 + vec2<f32>(-3.1, 8.7)) * 0.15;
}

// 1 on a line of half-width `w` (in tiles) at every multiple of `period`,
// antialiased.
fn grid_line(xz: vec2<f32>, period: f32, w: f32) -> f32 {
    let p = xz / period;
    let d = abs(fract(p - 0.5) - 0.5) * period;
    let aa = max(fwidth(xz) , vec2<f32>(0.0005));
    let l = 1.0 - smoothstep(vec2<f32>(w), vec2<f32>(w) + aa * 1.2, d);
    return max(l.x, l.y);
}

fn floor_pattern(xz: vec2<f32>, pattern: f32) -> vec3<f32> {
    let tile = floor(xz);
    let per_tile = hash2(tile + vec2<f32>(17.0, 3.0)) - 0.5;
    let broad = vnoise(xz * 0.09) - 0.5;
    let speck = hash2(floor(xz * 14.0)) - 0.5;
    let concrete = select(0.0, 1.0, pattern > 0.5 && pattern < 1.5);
    let tiles = select(0.0, 1.0, pattern >= 1.5 && pattern < 2.5);
    let metal = select(0.0, 1.0, pattern >= 2.5 && pattern < 3.5);
    let lino = select(0.0, 1.0, pattern >= 3.5);
    var shade = 1.0 + broad * 0.07;
    // Concrete: slabs of 2x2 with sawn joints, a fine speckle.
    shade = shade + concrete * (per_tile * 0.03 + speck * 0.035 - grid_line(xz, 2.0, 0.012) * 0.22);
    // Tiles: grout on every tile, each tile a touch different.
    shade = shade + tiles * (per_tile * 0.07 - grid_line(xz, 1.0, 0.022) * 0.28);
    // Metal plate: seams every 2 tiles and a faint diamond tread.
    let tread = abs(fract((xz.x + xz.y) * 5.0) - 0.5) * abs(fract((xz.x - xz.y) * 5.0) - 0.5);
    shade = shade + metal * (per_tile * 0.025 - grid_line(xz, 2.0, 0.014) * 0.3 + (tread * 4.0 - 0.25) * 0.06);
    // Lino: sheet seams every 4 tiles, soft mottling.
    shade = shade + lino * (vnoise(xz * 0.7) * 0.05 - grid_line(xz, 4.0, 0.008) * 0.12);
    return vec3<f32>(shade);
}

fn in_area(uv: vec2<f32>) -> f32 {
    let inside = step(vec2<f32>(0.0), uv) * step(uv, vec2<f32>(1.0));
    return inside.x * inside.y;
}

// The room texel of a tile, clamped into the texture.
fn room_texel(tile: vec2<i32>) -> vec4<f32> {
    let size = vec2<i32>(surface.area.zw);
    let at = clamp(tile, vec2<i32>(0), size - vec2<i32>(1));
    return textureLoad(room_texture, at, 0);
}

fn room_tag(texel: vec4<f32>) -> f32 {
    return round(texel.a * 255.0);
}

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let world = in.world_position.xyz;
    let xz = world.xz;
    let top = smoothstep(0.6, 0.9, in.world_normal.y);

    var pattern = 0.0;
    @if(VERTEX_UVS_A) {
        pattern = in.uv.x;
    }
    var color = pbr_input.material.base_color.rgb;
    let patterned = floor_pattern(xz, pattern);
    color = mix(color, color * patterned, top * surface.flags.x);

    // Rooms: a soft tint in the type's colour, an outline where the room
    // meets anything else, both stronger for the selected room and while
    // the room tool is out.
    let local = xz - surface.area.xy;
    let tile = vec2<i32>(floor(local));
    let texel = room_texel(tile);
    let tag = room_tag(texel);
    let in_room = select(0.0, 1.0, tag > 0.5) * in_area(local / surface.area.zw);
    let selected = select(0.0, 1.0, abs(tag - surface.rooms.z) < 0.5);
    let f = fract(local);
    let differs = vec4<f32>(
        select(0.0, 1.0, abs(room_tag(room_texel(tile + vec2<i32>(-1, 0))) - tag) > 0.5),
        select(0.0, 1.0, abs(room_tag(room_texel(tile + vec2<i32>(1, 0))) - tag) > 0.5),
        select(0.0, 1.0, abs(room_tag(room_texel(tile + vec2<i32>(0, -1))) - tag) > 0.5),
        select(0.0, 1.0, abs(room_tag(room_texel(tile + vec2<i32>(0, 1))) - tag) > 0.5),
    );
    let line_w = 0.07 + 0.05 * selected;
    let near = vec4<f32>(
        1.0 - smoothstep(line_w * 0.6, line_w, f.x),
        1.0 - smoothstep(line_w * 0.6, line_w, 1.0 - f.x),
        1.0 - smoothstep(line_w * 0.6, line_w, f.y),
        1.0 - smoothstep(line_w * 0.6, line_w, 1.0 - f.y),
    );
    let edge = max(max(differs.x * near.x, differs.y * near.y), max(differs.z * near.z, differs.w * near.w));
    let room_on = in_room * top * select(0.0, 1.0, surface.rooms.x > 0.0);
    let tint_strength = clamp(surface.rooms.x + surface.rooms.y + selected * 0.22, 0.0, 0.85);
    let tinted = mix(color, texel.rgb * (0.55 + 0.6 * dot(color, vec3<f32>(0.3, 0.55, 0.15))), 0.75);
    color = mix(color, tinted, tint_strength * room_on);
    let edge_color = mix(texel.rgb, vec3<f32>(1.0), 0.25 * selected);
    color = mix(color, edge_color, edge * room_on * (0.55 + 0.25 * selected + surface.rooms.y));

    // Grime: a softly warped bilinear read of the tile values.
    let warp = vec2<f32>(vnoise(xz * 1.3), vnoise(xz * 1.3 + vec2<f32>(19.1, 7.3))) - 0.5;
    let guv = (xz + warp * 0.7 - surface.area.xy) / surface.area.zw;
    let grime_texel = textureSampleLevel(grime_texture, grime_sampler, guv, 0.0) * in_area(guv);
    let g = grime_texel.r;
    // Encrusted: 1 inside an encrusted tile, fading over its edge.
    let crust_cover = smoothstep(0.3, 0.75, grime_texel.g);
    let s = surface.stages;
    let n1 = fbm(xz * 1.9);
    let n2 = vnoise(xz * vec2<f32>(9.0, 2.5) + n1 * 3.0);
    // Scuffed: grey scuff marks and dulling.
    let scuff_amount = smoothstep(s.x * 0.5, s.x + (s.y - s.x) * 0.5, g);
    let scuff = scuff_amount * smoothstep(0.35, 0.65, n2 * 0.7 + n1 * 0.5);
    // Dirty: brown patches whose coverage grows with the value.
    let dirt_amount = smoothstep(s.x + (s.y - s.x) * 0.5, s.y + (s.z - s.y) * 0.4, g);
    let dirt = smoothstep(1.0 - dirt_amount, 1.0 - dirt_amount + 0.3, n1 + 0.15);
    // Filthy: dark grime over nearly everything, with stains.
    let filth_amount = smoothstep(s.y + (s.z - s.y) * 0.5, s.z + (1.0 - s.z) * 0.3, g);
    let stain = vnoise(xz * 0.6 + vec2<f32>(4.0, 9.0));
    let filth = filth_amount * smoothstep(0.15, 0.55, n1 * 0.6 + stain * 0.6);
    let strength = surface.flags.y * top;
    let dulled = color * vec3<f32>(0.84, 0.82, 0.8);
    color = mix(color, dulled, scuff * strength * 0.75);
    let dirt_color = vec3<f32>(0.16, 0.095, 0.048) * (0.8 + n2 * 0.4);
    color = mix(color, mix(color * 0.7, dirt_color, 0.55), dirt * strength * 0.85);
    let filth_color = vec3<f32>(0.034, 0.024, 0.013);
    color = mix(color, filth_color, filth * strength * 0.82);
    // Filth looks greasy: a little smoother.
    pbr_input.material.perceptual_roughness = mix(
        pbr_input.material.perceptual_roughness,
        0.55,
        filth * strength * 0.6,
    );
    // Encrusted: dried, caked crud in pale khaki plates with dark cracks
    // between them and a ragged edge, matte where filth is greasy, so it
    // reads as old dirt that a mop will not shift.
    let plates = cells(xz * 3.1 + warp * 0.8);
    let crack = 1.0 - smoothstep(0.02, 0.075, plates.y);
    let ragged = smoothstep(0.25, 0.6, crust_cover + (n1 - 0.5) * 0.7);
    let crust = ragged * strength;
    let flake = hash2(floor(xz * 3.1 + warp * 0.8 + plates.x * 0.01) + vec2<f32>(3.0, 11.0));
    let crust_color = mix(vec3<f32>(0.33, 0.27, 0.15), vec3<f32>(0.47, 0.40, 0.26), flake)
        * (0.85 + 0.3 * plates.x);
    color = mix(color, crust_color, crust * 0.92);
    color = mix(color, vec3<f32>(0.05, 0.035, 0.02), crust * crack * 0.85);
    pbr_input.material.perceptual_roughness = mix(
        pbr_input.material.perceptual_roughness,
        0.97,
        crust,
    );

    // The overlay: a heat map from green (clean) to red (bad), where the
    // overlay texture has coverage.
    let ouv = (xz - surface.area.xy) / surface.area.zw;
    let o = textureSampleLevel(overlay_texture, overlay_sampler, ouv, 0.0);
    let ov = o.r;
    // Clean tiles get a light tint, trouble a strong one, so it reads at a glance.
    let weight = 0.45 + 0.55 * smoothstep(0.02, 0.3, ov);
    let covered = o.g * in_area(ouv) * surface.flags.z * smoothstep(0.3, 0.7, in.world_normal.y) * weight;
    let heat = mix(
        mix(vec3<f32>(0.05, 0.45, 0.12), vec3<f32>(0.95, 0.75, 0.05), smoothstep(0.0, 0.5, ov)),
        vec3<f32>(0.9, 0.06, 0.03),
        smoothstep(0.5, 1.0, ov),
    );
    let grey = vec3<f32>(dot(color, vec3<f32>(0.3, 0.55, 0.15)));
    color = mix(color, mix(grey * 0.6, heat, 0.78), covered);
    let cell_edge = grid_line(xz, 1.0, 0.02) * covered * 0.25;
    color = color * (1.0 - cell_edge);
    // Encrusted tiles are hatched in the overlay: they need a deep clean.
    let stripe = abs(fract((xz.x + xz.y) * 2.5) - 0.5);
    let hatch = (1.0 - smoothstep(0.12, 0.18, stripe)) * crust_cover * covered / max(weight, 0.01);
    color = mix(color, vec3<f32>(0.32, 0.05, 0.42), clamp(hatch, 0.0, 1.0) * 0.85);

    pbr_input.material.base_color = vec4<f32>(color, pbr_input.material.base_color.a);
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    // The overlay glows a little so it reads in shadow too.
    out.color = vec4<f32>(out.color.rgb + heat * covered * 0.18, out.color.a);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
