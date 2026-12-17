// Filled triangles (T5-050): the campaign map's provinces and markers.
// Vertices arrive already projected to screen pixels with a per-vertex
// sRGB colour, as content writes colours; the fragment stage decodes it,
// so that on an sRGB target a pixel of a fill is the colour it was given.

struct Globals {
    screen: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;

struct Vertex {
    @location(0) pos: vec2<f32>,
    @location(1) colour: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) colour: vec4<f32>,
};

@vertex
fn vs_main(v: Vertex) -> VsOut {
    let ndc = vec2<f32>(v.pos.x / globals.screen.x * 2.0 - 1.0,
                        1.0 - v.pos.y / globals.screen.y * 2.0);
    var out: VsOut;
    out.clip = vec4<f32>(ndc, 0.0, 1.0);
    out.colour = v.colour;
    return out;
}

fn decode(c: f32) -> f32 {
    if c <= 0.04045 {
        return c / 12.92;
    }
    return pow((c + 0.055) / 1.055, 2.4);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(decode(in.colour.r), decode(in.colour.g), decode(in.colour.b), in.colour.a);
}
