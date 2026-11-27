// The standard material, cut away above a height in world space. Stairs on
// the selected level are cut at the ceiling, like the hidden level above.
// A wall standing alongside the flight takes the place of the model's side
// panel on that side, so the model is cut away there too.

import bevy_pbr::render::pbr_fragment::pbr_input_from_standard_material;
import bevy_pbr::render::pbr_functions::alpha_discard;
import bevy_pbr::render::forward_io::{VertexOutput, FragmentOutput};
import bevy_pbr::render::pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing};

struct CutParams {
    // x: cut height in world space.
    cut: vec4<f32>,
    // A side to leave out: xy the outward normal on the ground plane,
    // z the plane's offset, w 1 when in use.
    clip_a: vec4<f32>,
    clip_b: vec4<f32>,
}

@group(constants::MATERIAL_BIND_GROUP) @binding(100) var<uniform> params: CutParams;

@fragment
fn fragment(
    in: VertexOutput,
    @builtin(front_facing) is_front: bool,
) -> FragmentOutput {
    let p = in.world_position.xyz;
    let a = params.clip_a.w > 0.5 && dot(p.xz, params.clip_a.xy) > params.clip_a.z;
    let b = params.clip_b.w > 0.5 && dot(p.xz, params.clip_b.xy) > params.clip_b.z;
    if p.y > params.cut.x || a || b {
        discard;
    }
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    pbr_input.material.base_color = alpha_discard(
        pbr_input.material.flags,
        pbr_input.material.alpha_cutoff,
        pbr_input.material.base_color,
    );
    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
