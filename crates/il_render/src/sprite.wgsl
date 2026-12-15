// Instanced sprite pipeline (T1-051, TDD §10.1).
// One quad per instance; position is already projected to screen pixels on
// the CPU, depth comes from the projected y so the depth buffer gives
// painter's order without a CPU sort. T3-031: with flag bit 2 the instance
// is a block quad (always frame 0 of its sheet) whose two screen-space axes
// arrive packed as i16 quarter-pixels in the frame and reserved words, so a
// regiment's rank block draws as the parallelogram its rectangle projects to.
// T4-044: a sheet may have a team mask, and the side's colour is multiplied
// into the masked share of a pixel only (a sheet without one binds a white
// mask, so all of it is tinted). The tint is an sRGB colour and is decoded
// here, so a white masked pixel shows the side's colour as its faction
// wrote it. Flag bit 3 dims a corpse.

struct Globals {
    screen: vec2<f32>,
    _pad: vec2<f32>,
    // T5-030: the weather's tint, linear rgb and its strength (0 none).
    weather: vec4<f32>,
};

struct AtlasInfo {
    inv_size: vec2<f32>,
    frame: vec2<f32>,
    origin: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var atlas_tex: texture_2d<f32>;
@group(1) @binding(1) var atlas_sampler: sampler;
@group(1) @binding(2) var<uniform> atlas: AtlasInfo;
@group(1) @binding(3) var mask_tex: texture_2d<f32>;

struct Instance {
    @location(0) pos: vec2<f32>,
    @location(1) depth: f32,
    // Sprite: the atlas column and facing row. Block: the x axis (two i16).
    @location(2) frame_facing: u32,
    @location(3) tint: vec4<f32>,
    @location(4) scale: f32,
    @location(5) flags: u32,
    // Block: the y axis (two i16); unused for sprites.
    @location(6) axis_y: u32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) @interpolate(flat) flags: u32,
};

// Two triangles: (0,0) (1,0) (0,1) / (1,0) (1,1) (0,1)
fn corner(i: u32) -> vec2<f32> {
    switch i {
        case 0u: { return vec2<f32>(0.0, 0.0); }
        case 1u: { return vec2<f32>(1.0, 0.0); }
        case 2u: { return vec2<f32>(0.0, 1.0); }
        case 3u: { return vec2<f32>(1.0, 0.0); }
        case 4u: { return vec2<f32>(1.0, 1.0); }
        default: { return vec2<f32>(0.0, 1.0); }
    }
}

// An sRGB colour as the linear light the target blends in.
fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    let low = c / 12.92;
    let high = pow((c + vec3<f32>(0.055)) / 1.055, vec3<f32>(2.4));
    return select(high, low, c <= vec3<f32>(0.04045));
}

// An axis packed by `SpriteInstance::pack_axis`: quarter pixels as i16.
fn unpack_axis(bits: u32) -> vec2<f32> {
    return unpack2x16snorm(bits) * (32767.0 / 4.0);
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VsOut {
    let c = corner(vi);
    let block = (inst.flags & 4u) != 0u;

    var screen: vec2<f32>;
    var cell: vec2<f32>;
    if (block) {
        // The quad centre plus the axes spanning the whole quad; frame 0.
        let ax = unpack_axis(inst.frame_facing);
        let ay = unpack_axis(inst.axis_y);
        screen = inst.pos + (c.x - 0.5) * ax + (c.y - 0.5) * ay;
        cell = vec2<f32>(0.0, 0.0);
    } else {
        screen = inst.pos + (c * atlas.frame - atlas.origin) * inst.scale;
        cell = vec2<f32>(f32(inst.frame_facing & 0xffffu),
                         f32((inst.frame_facing >> 16u) & 0xffu));
    }
    let ndc = vec2<f32>(screen.x / globals.screen.x * 2.0 - 1.0,
                        1.0 - screen.y / globals.screen.y * 2.0);

    var out: VsOut;
    out.clip = vec4<f32>(ndc, inst.depth, 1.0);
    out.uv = (cell + c) * atlas.frame * atlas.inv_size;
    out.tint = vec4<f32>(srgb_to_linear(inst.tint.rgb), inst.tint.a);
    out.flags = inst.flags;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(atlas_tex, atlas_sampler, in.uv);
    let m = textureSample(mask_tex, atlas_sampler, in.uv).r;
    // The side's colour over the masked share, the sheet's own elsewhere.
    var colour = vec4<f32>(texel.rgb * ((1.0 - m) + in.tint.rgb * m), texel.a * in.tint.a);
    // Bit 3: a corpse -> half as bright and a little see-through.
    if ((in.flags & 8u) != 0u) {
        colour = vec4<f32>(colour.rgb * 0.5, colour.a * 0.9);
    }
    // Bit 0: selected -> brighten.
    if ((in.flags & 1u) != 0u) {
        colour = vec4<f32>(min(colour.rgb * 1.35 + 0.08, vec3<f32>(1.0)), colour.a);
    }
    // The weather over the sprite, as over the ground under it.
    colour = vec4<f32>(mix(colour.rgb, globals.weather.rgb, globals.weather.a), colour.a);
    return colour;
}
