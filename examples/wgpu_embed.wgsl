@group(0) @binding(0) var ui: texture_2d<f32>;
@group(0) @binding(1) var ui_sampler: sampler;

struct Output {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vertex(@builtin(vertex_index) index: u32) -> Output {
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    return Output(vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0), corner);
}

@fragment
fn fragment(input: Output) -> @location(0) vec4<f32> {
    return textureSample(ui, ui_sampler, input.uv);
}
