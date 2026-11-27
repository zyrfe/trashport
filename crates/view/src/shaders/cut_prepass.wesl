// The prepass and shadow pass of the cut material: stairs cut at the
// ceiling of the selected level, and at a wall standing alongside the
// flight, throw no shadow and write no depth there either.

import bevy_pbr::prepass::io::VertexOutput;
@if(PREPASS_FRAGMENT)
import bevy_pbr::prepass::io::FragmentOutput;

struct CutParams {
    // x: cut height in world space.
    cut: vec4<f32>,
    // A side to leave out: xy the outward normal on the ground plane,
    // z the plane's offset, w 1 when in use.
    clip_a: vec4<f32>,
    clip_b: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> params: CutParams;

fn clipped(p: vec3<f32>) -> bool {
    let a = params.clip_a.w > 0.5 && dot(p.xz, params.clip_a.xy) > params.clip_a.z;
    let b = params.clip_b.w > 0.5 && dot(p.xz, params.clip_b.xy) > params.clip_b.z;
    return p.y > params.cut.x || a || b;
}

@if(PREPASS_FRAGMENT)
@fragment
fn fragment(in: VertexOutput) -> FragmentOutput {
    if clipped(in.world_position.xyz) {
        discard;
    }
    var out: FragmentOutput;
@if(NORMAL_PREPASS)
    out.normal = vec4(in.world_normal * 0.5 + vec3(0.5), 1.0);
@if(UNCLIPPED_DEPTH_ORTHO_EMULATION)
    out.frag_depth = in.unclipped_depth;
@if(MOTION_VECTOR_PREPASS)
    out.motion_vector = vec2(0.0);
    return out;
}
@else
@fragment
fn fragment(in: VertexOutput) {
    if clipped(in.world_position.xyz) {
        discard;
    }
}
