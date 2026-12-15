// Terrain pipeline (T1-053, TDD §10.1 terrain).
// A heightmap mesh at height_cell resolution, projected in the vertex shader
// with the same isometric formula as `Camera::world_to_screen`; the fragment
// shader looks the zone index up in an R8 raster and colours it from a
// palette, times the per-vertex slope shade, with faint contour lines so
// elevation reads under the fixed pitch.
//
// The raster holds one zone a cell (2 m in the flagship). Read as the cell
// a fragment lies in, a zone's slanted edge is a staircase of cell-sized
// squares: 48 px each at 24 px/m, which is how a diagonal road came to be
// seen as "blocks" (T5-087). The fragment instead weighs the four cells
// whose centres surround it as a bilinear filter would and takes the zone
// with the most weight (`zone_index`): an edge then runs straight between
// the cell centres, and no edge moves by more than half a cell.

struct Globals {
    screen: vec2<f32>,
    center: vec2<f32>,
    // Row-major 2x2 view rotation: view = (rot.xy . d, rot.zw . d).
    rot: vec4<f32>,
    zoom: f32,
    pitch: f32,
    elevation: f32,
    zone_cell: f32,
    zone_dims: vec2<u32>,
    contour: f32,
    _pad: f32,
    // T5-030: the weather's tint, linear rgb and its strength (0 none).
    weather: vec4<f32>,
};

struct Palette {
    colours: array<vec4<f32>, 256>,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(0) @binding(1) var<uniform> palette: Palette;
@group(0) @binding(2) var zone_tex: texture_2d<u32>;

struct Vertex {
    @location(0) pos: vec2<f32>,
    @location(1) height: f32,
    @location(2) shade: f32,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec2<f32>,
    @location(1) height: f32,
    @location(2) shade: f32,
};

@vertex
fn vs_main(v: Vertex) -> VsOut {
    let d = v.pos - globals.center;
    let view = vec2<f32>(dot(globals.rot.xy, d), dot(globals.rot.zw, d));
    let sx = globals.screen.x * 0.5 + view.x * globals.zoom;
    let sy = globals.screen.y * 0.5 - view.y * globals.zoom * globals.pitch
        - v.height * globals.zoom * globals.elevation;
    let ndc = vec2<f32>(sx / globals.screen.x * 2.0 - 1.0, 1.0 - sy / globals.screen.y * 2.0);
    var out: VsOut;
    // Behind every sprite: the sprite pass tests Less against a cleared 1.0.
    out.clip = vec4<f32>(ndc, 1.0, 1.0);
    out.world = v.pos;
    out.height = v.height;
    out.shade = v.shade;
    return out;
}

fn zone_cell_index(cell: vec2<i32>) -> u32 {
    let dims = vec2<i32>(globals.zone_dims);
    return textureLoad(zone_tex, clamp(cell, vec2<i32>(0, 0), dims - vec2<i32>(1, 1)), 0).r;
}

// The zone drawn at a world point: of the four cells whose centres surround
// it, the zone that holds the most bilinear weight (ties to the first read).
fn zone_index(world: vec2<f32>) -> u32 {
    let p = world / globals.zone_cell - vec2<f32>(0.5, 0.5);
    let base = floor(p);
    let t = p - base;
    let b = vec2<i32>(base);
    let z = array<u32, 4>(
        zone_cell_index(b),
        zone_cell_index(b + vec2<i32>(1, 0)),
        zone_cell_index(b + vec2<i32>(0, 1)),
        zone_cell_index(b + vec2<i32>(1, 1)),
    );
    let w = array<f32, 4>(
        (1.0 - t.x) * (1.0 - t.y),
        t.x * (1.0 - t.y),
        (1.0 - t.x) * t.y,
        t.x * t.y,
    );
    var best = z[0];
    var best_weight = -1.0;
    for (var i = 0; i < 4; i++) {
        var total = 0.0;
        for (var j = 0; j < 4; j++) {
            total += select(0.0, w[j], z[j] == z[i]);
        }
        if (total > best_weight) {
            best = z[i];
            best_weight = total;
        }
    }
    return best;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let idx = zone_index(in.world);
    var colour = palette.colours[idx].rgb * in.shade;
    // Contour lines every `contour` metres, about 1.5 px wide.
    let level = in.height / globals.contour;
    let w = max(fwidth(level), 1e-4) * 1.5;
    let f = fract(level);
    let line = 1.0 - smoothstep(0.0, w, min(f, 1.0 - f));
    colour = colour * (1.0 - 0.22 * line);
    colour = mix(colour, globals.weather.rgb, globals.weather.a);
    return vec4<f32>(colour, 1.0);
}
