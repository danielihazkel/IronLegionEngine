//! The offscreen target on the software adapter (T4-030, TDD §10.1): the
//! one place where what the GPU drew is compared with what the CPU scene
//! held. Everything else about a capture is checked on counts.
//!
//! These tests need a software adapter: WARP ships with Windows; on Linux
//! it is lavapipe (`mesa-vulkan-drivers`). A machine with neither fails
//! them, which is the point of the `linux-graphics` CI job.

use std::collections::BTreeMap;

use il_data::{ContentId, SpriteSet};
use il_render::{
    AdapterChoice, AdapterKind, AdapterRequest, ClearColour, FrameScene, HideAdapters, LineScene,
    MaskImage, RenderError, Renderer, Rgba8Image, SpriteInstance, SpriteScene, coverage, side_tint,
    srgb_encode,
};

/// Not a multiple of 64 pixels wide, so the read-back rows are padded.
const WIDTH: u32 = 300;
const HEIGHT: u32 = 200;

/// One test of this file at a time. Each makes a device of its own on the
/// software adapter, and on 2026-12-09 the hosted Linux runner's lavapipe
/// ended this binary with a segmentation fault while several did so at
/// once (commit a4be637, which changed nothing these tests run). Not traced
/// further; one process, one device at a time, is how the application and
/// every other test use the adapter.
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn software() -> Renderer {
    Renderer::offscreen(WIDTH, HEIGHT, AdapterRequest::new(AdapterChoice::Software))
        .expect("a software adapter: WARP on Windows, lavapipe (mesa-vulkan-drivers) on Linux")
}

fn draw(renderer: &mut Renderer, sprites: &SpriteScene) -> Rgba8Image {
    let lines = LineScene::default();
    let scene = FrameScene {
        clear: ClearColour::FIELD,
        camera: None,
        sprites,
        lines: &lines,
        fills: None,
        overlay: None,
        tint: il_render::FieldTint::NONE,
    };
    assert!(renderer.render(&scene, None).expect("the frame draws"));
    renderer.read_back().expect("the frame reads back")
}

/// Channels equal within the rounding two adapters may differ by.
fn close(a: [u8; 4], b: [u8; 3]) -> bool {
    (0..3).all(|c| a[c].abs_diff(b[c]) <= 2)
}

/// What an sRGB target stores for a white texel under a tint: the tint
/// itself, which the shader decodes and the target encodes again (T4-044).
fn stored(tint: [u8; 4]) -> [u8; 3] {
    [tint[0], tint[1], tint[2]]
}

/// What the target stores for a texel multiplied by a tint: the product
/// of the two in linear light.
fn tinted(texel: [u8; 3], tint: [u8; 4]) -> [u8; 3] {
    [0, 1, 2].map(|c| {
        let linear = il_render::terrain::srgb_to_linear(texel[c])
            * il_render::terrain::srgb_to_linear(tint[c]);
        srgb_encode(f64::from(linear))
    })
}

/// A one-frame white sheet, 16 px square, its origin in the middle.
fn white_sheet() -> (SpriteSet, Rgba8Image) {
    let set = SpriteSet {
        id: ContentId::new("test:white").expect("a valid id"),
        atlas: "white.png".to_string(),
        frame_w: 16,
        frame_h: 16,
        facings: 1,
        columns: 1,
        origin: [8.0, 8.0],
        anims: BTreeMap::new(),
        mask: None,
        icon: None,
        icon_mask: None,
        deprecated: None,
    };
    let image = Rgba8Image {
        width: 16,
        height: 16,
        pixels: vec![255; 16 * 16 * 4],
    };
    (set, image)
}

/// The cloth of the two-tone sheet, pale so a tint shows true, and its
/// bronze, a colour of the sheet's own.
const CLOTH: [u8; 3] = [230, 230, 230];
const BRONZE: [u8; 3] = [176, 141, 87];

/// A one-frame sheet, cloth on its left half and bronze on its right, and
/// the mask that gives the cloth to the side's colour.
fn two_tone_sheet() -> (SpriteSet, Rgba8Image, MaskImage) {
    let (mut set, mut image) = white_sheet();
    set.mask = Some("white.mask.png".to_string());
    let mut mask = vec![0u8; 16 * 16];
    for y in 0..16 {
        for x in 0..16 {
            let left = x < 8;
            let texel = if left { CLOTH } else { BRONZE };
            image.pixels[(y * 16 + x) * 4..][..3].copy_from_slice(&texel);
            mask[y * 16 + x] = if left { 255 } else { 0 };
        }
    }
    let mask = MaskImage {
        width: 16,
        height: 16,
        pixels: mask,
    };
    (set, image, mask)
}

/// One quad of 64 px in the middle of the target.
fn one_quad(tint: [u8; 4], flags: u32) -> SpriteInstance {
    SpriteInstance {
        pos: [150.0, 100.0],
        depth: 0.5,
        frame_facing: SpriteInstance::pack_frame_facing(0, 0),
        tint,
        scale: 4.0,
        flags,
        _reserved: 0,
    }
}

/// T4-044's Done-when: under a mask the masked pixels take the side's
/// colour and the others keep the sheet's own; the same sheet without its
/// mask is tinted whole, as every sheet was before.
#[test]
fn a_masked_pixel_takes_the_side_colour_and_an_unmasked_one_does_not() {
    let _alone = alone();
    let mut renderer = software();
    let (set, sheet, mask) = two_tone_sheet();
    let masked = renderer
        .upload_atlas_masked(&set, &sheet, Some(&mask))
        .expect("the sheet and its mask upload");
    let whole = renderer
        .upload_atlas(&set, &sheet)
        .expect("the sheet uploads without a mask");
    let side = side_tint(1);
    // The quad spans x 118 to 182: the cloth is left of 150, the bronze right.
    let (cloth_at, bronze_at) = ((134, 100), (166, 100));

    let mut sprites = SpriteScene::default();
    sprites.push_batch(masked, [one_quad(side, 0)]);
    let image = draw(&mut renderer, &sprites);
    let cloth = image.pixel(cloth_at.0, cloth_at.1).expect("inside");
    let bronze = image.pixel(bronze_at.0, bronze_at.1).expect("inside");
    assert!(
        close(cloth, tinted(CLOTH, side)),
        "the masked cloth drew {cloth:?}, expected {:?}",
        tinted(CLOTH, side)
    );
    assert!(
        close(bronze, BRONZE),
        "the unmasked bronze drew {bronze:?}, expected its own {BRONZE:?}"
    );

    sprites.clear();
    sprites.push_batch(whole, [one_quad(side, 0)]);
    let image = draw(&mut renderer, &sprites);
    let cloth = image.pixel(cloth_at.0, cloth_at.1).expect("inside");
    let bronze = image.pixel(bronze_at.0, bronze_at.1).expect("inside");
    assert!(
        close(cloth, tinted(CLOTH, side)),
        "the cloth drew {cloth:?}"
    );
    assert!(
        close(bronze, tinted(BRONZE, side)),
        "without a mask the bronze is tinted too: {bronze:?}, expected {:?}",
        tinted(BRONZE, side)
    );
}

/// A mask of another size than its sheet is refused when it is uploaded.
#[test]
fn a_mask_must_be_the_size_of_its_sheet() {
    let _alone = alone();
    let mut renderer = software();
    let (set, sheet, mut mask) = two_tone_sheet();
    mask.width = 8;
    mask.pixels.truncate(8 * 16);
    let refused = renderer
        .upload_atlas_masked(&set, &sheet, Some(&mask))
        .expect_err("a mask half as wide is refused")
        .to_string();
    assert!(
        refused.contains("8x16") && refused.contains("16x16"),
        "{refused}"
    );
}

/// A corpse is dimmed by its flag, in the masked pixels and in the others.
#[test]
fn a_corpse_is_dimmer_than_the_living() {
    let _alone = alone();
    let mut renderer = software();
    let (set, sheet, mask) = two_tone_sheet();
    let atlas = renderer
        .upload_atlas_masked(&set, &sheet, Some(&mask))
        .expect("the sheet and its mask upload");
    let side = side_tint(1);
    let mut sprites = SpriteScene::default();
    sprites.push_batch(atlas, [one_quad(side, 0)]);
    let living = draw(&mut renderer, &sprites);
    sprites.clear();
    sprites.push_batch(atlas, [one_quad(side, SpriteInstance::FLAG_CORPSE)]);
    let dead = draw(&mut renderer, &sprites);
    for (x, y) in [(134, 100), (166, 100)] {
        let (l, d) = (living.pixel(x, y).unwrap(), dead.pixel(x, y).unwrap());
        // Half the light is about three quarters of the stored value.
        let brightest = (0..3).max_by_key(|c| l[*c]).unwrap();
        assert!(
            d[brightest] + 25 < l[brightest],
            "({x}, {y}): the corpse {d:?} against the living {l:?}"
        );
        assert!((0..3).all(|c| d[c] <= l[c] + 2), "({x}, {y}): {d:?} {l:?}");
    }
}

#[test]
fn an_empty_frame_reads_back_as_the_clear_colour() {
    let _alone = alone();
    let mut renderer = software();
    assert!(renderer.is_offscreen());
    assert_eq!(renderer.size(), (WIDTH, HEIGHT));
    assert_eq!(renderer.adapter().kind, AdapterKind::Software);
    assert!(!renderer.adapter().name.is_empty());

    let image = draw(&mut renderer, &SpriteScene::default());
    assert_eq!((image.width, image.height), (WIDTH, HEIGHT));
    assert_eq!(image.pixels.len(), (WIDTH * HEIGHT * 4) as usize);
    let clear = ClearColour::FIELD.srgb8();
    for (x, y) in [
        (0, 0),
        (WIDTH - 1, 0),
        (0, HEIGHT - 1),
        (WIDTH - 1, HEIGHT - 1),
        (150, 100),
    ] {
        let p = image.pixel(x, y).expect("inside the image");
        assert!(
            close(p, clear),
            "({x}, {y}) is {p:?}, the clear colour {clear:?}"
        );
        assert_eq!(p[3], 255);
    }
    assert_eq!(coverage(&image, ClearColour::FIELD), 0.0);
    assert!(image.pixel(WIDTH, 0).is_none());
}

#[test]
fn two_tinted_quads_read_back_in_their_side_colours() {
    let _alone = alone();
    two_quads(software());
}

/// The same scene on the machine's hardware adapter, when it has one: the
/// colours agree with the software adapter's to within the rounding. CI
/// runners have none and pass here without drawing.
#[test]
fn the_hardware_adapter_draws_the_same_colours_when_there_is_one() {
    let _alone = alone();
    match Renderer::offscreen(WIDTH, HEIGHT, AdapterRequest::new(AdapterChoice::Gpu)) {
        Ok(renderer) => {
            assert_eq!(renderer.adapter().kind, AdapterKind::Gpu);
            two_quads(renderer);
        }
        Err(RenderError::NoAdapter(_)) => eprintln!("no hardware adapter: nothing drawn"),
        Err(e) => panic!("the hardware adapter failed: {e}"),
    }
}

fn two_quads(mut renderer: Renderer) {
    let (set, sheet) = white_sheet();
    let atlas = renderer
        .upload_atlas(&set, &sheet)
        .expect("the sheet uploads");
    // Scale 4: each quad is 64 px square around its position.
    let quad = |x: f32, side: u8| SpriteInstance {
        pos: [x, 100.0],
        depth: 0.5,
        frame_facing: SpriteInstance::pack_frame_facing(0, 0),
        tint: side_tint(side),
        scale: 4.0,
        flags: 0,
        _reserved: 0,
    };
    let mut sprites = SpriteScene::default();
    sprites.push_batch(atlas, [quad(75.0, 0), quad(225.0, 1)]);
    let image = draw(&mut renderer, &sprites);

    let left = image.pixel(75, 100).expect("inside");
    let right = image.pixel(225, 100).expect("inside");
    assert!(close(left, stored(side_tint(0))), "side 0 drew {left:?}");
    assert!(close(right, stored(side_tint(1))), "side 1 drew {right:?}");
    // Inside each quad's corners, and the ground between and around them.
    for (x, y) in [(45, 70), (105, 130), (195, 70), (255, 130)] {
        let p = image.pixel(x, y).expect("inside");
        let want = stored(side_tint(u8::from(x > 150)));
        assert!(close(p, want), "({x}, {y}) is {p:?}, expected {want:?}");
    }
    let clear = ClearColour::FIELD.srgb8();
    for (x, y) in [(150, 100), (75, 20), (225, 180), (5, 100), (295, 100)] {
        let p = image.pixel(x, y).expect("inside");
        assert!(
            close(p, clear),
            "({x}, {y}) is {p:?}, the clear colour {clear:?}"
        );
    }
    // Two 64 px squares on 300 by 200.
    let expected = 2.0 * 64.0 * 64.0 / (WIDTH * HEIGHT) as f32;
    let covered = coverage(&image, ClearColour::FIELD);
    assert!(
        (covered - expected).abs() < 0.01,
        "coverage {covered}, expected {expected}"
    );

    // The same scene again gives the same image: one adapter, one build.
    let again = draw(&mut renderer, &sprites);
    assert!(again == image, "two draws of one scene differ");
}

#[test]
fn a_resized_target_draws_at_its_new_size() {
    let _alone = alone();
    let mut renderer = software();
    let (set, sheet) = white_sheet();
    let atlas = renderer
        .upload_atlas(&set, &sheet)
        .expect("the sheet uploads");
    // 64 px wide: a row is exactly one 256-byte step, no padding to drop.
    renderer.resize(64, 96);
    assert_eq!(renderer.size(), (64, 96));
    let mut sprites = SpriteScene::default();
    sprites.push_batch(
        atlas,
        [SpriteInstance {
            pos: [32.0, 48.0],
            depth: 0.5,
            frame_facing: 0,
            tint: side_tint(2),
            scale: 1.0,
            flags: 0,
            _reserved: 0,
        }],
    );
    let image = draw(&mut renderer, &sprites);
    assert_eq!((image.width, image.height), (64, 96));
    let p = image.pixel(32, 48).expect("inside");
    assert!(close(p, stored(side_tint(2))), "the centre is {p:?}");
    let corner = image.pixel(2, 2).expect("inside");
    assert!(close(corner, ClearColour::FIELD.srgb8()));
    // The quad is 16 px square around the centre: nothing of it at x 20.
    let beside = image.pixel(20, 48).expect("inside");
    assert!(close(beside, ClearColour::FIELD.srgb8()));
}

#[test]
fn a_hidden_adapter_is_no_adapter() {
    let _alone = alone();
    let none = |choice, hide| {
        matches!(
            Renderer::offscreen(64, 64, AdapterRequest { choice, hide }),
            Err(RenderError::NoAdapter(_))
        )
    };
    assert!(none(AdapterChoice::Auto, HideAdapters::All));
    assert!(none(AdapterChoice::Software, HideAdapters::All));
    assert!(none(AdapterChoice::Gpu, HideAdapters::All));
    assert!(none(AdapterChoice::Gpu, HideAdapters::Gpu));
    // With the hardware hidden, `auto` falls back to the software adapter.
    let fallback = Renderer::offscreen(
        64,
        64,
        AdapterRequest {
            choice: AdapterChoice::Auto,
            hide: HideAdapters::Gpu,
        },
    )
    .expect("auto falls back to the software adapter");
    assert_eq!(fallback.adapter().kind, AdapterKind::Software);
    let message = Renderer::offscreen(
        64,
        64,
        AdapterRequest {
            choice: AdapterChoice::Gpu,
            hide: HideAdapters::All,
        },
    )
    .err()
    .expect("no adapter")
    .to_string();
    assert_eq!(message, "this machine has no hardware graphics adapter");
}

/// T5-050: a filled triangle is the colour it was given (an sRGB colour,
/// as content writes one, on an sRGB target), a later triangle covers an
/// earlier one, the overlay is drawn over the fills and over the lines,
/// and what no triangle covers stays the clear colour.
#[test]
fn a_fill_is_the_colour_it_was_given_and_the_overlay_lies_over_it() {
    use glam::Vec2;
    use il_render::{PolygonScene, triangulate};

    let _one = alone();
    let mut renderer = software();
    let (red, blue, cream) = (
        [176, 58, 46, 255],
        [58, 111, 176, 255],
        [240, 232, 212, 255],
    );
    let mut fills = PolygonScene::default();
    // An L of six corners, cut by the map's own triangulation, in red;
    // then a blue square over its foot.
    let l = [
        Vec2::new(20.0, 20.0),
        Vec2::new(220.0, 20.0),
        Vec2::new(220.0, 80.0),
        Vec2::new(80.0, 80.0),
        Vec2::new(80.0, 180.0),
        Vec2::new(20.0, 180.0),
    ];
    let triangles = triangulate(&l);
    assert_eq!(triangles.len(), 4);
    fills.polygon(&l, &triangles, red);
    fills.rect(Vec2::new(160.0, 30.0), Vec2::new(200.0, 70.0), blue);
    let mut overlay = PolygonScene::default();
    overlay.rect(Vec2::new(30.0, 100.0), Vec2::new(70.0, 140.0), cream);
    // A line through the L and through the overlay's square.
    let mut lines = LineScene::default();
    lines.segment(
        Vec2::new(0.0, 120.5),
        Vec2::new(300.0, 120.5),
        [255, 255, 255, 255],
    );
    let sprites = SpriteScene::default();
    let scene = FrameScene {
        clear: ClearColour::FIELD,
        camera: None,
        sprites: &sprites,
        lines: &lines,
        fills: Some(&fills),
        overlay: Some(&overlay),
        tint: il_render::FieldTint::NONE,
    };
    assert!(renderer.render(&scene, None).expect("the frame draws"));
    let image = renderer.read_back().expect("the frame reads back");
    let at = |x: u32, y: u32| {
        let i = ((y * image.width + x) * 4) as usize;
        [
            image.pixels[i],
            image.pixels[i + 1],
            image.pixels[i + 2],
            image.pixels[i + 3],
        ]
    };
    // Inside each part of the L: every triangle of it was drawn.
    for (x, y) in [
        (40, 40),
        (120, 50),
        (210, 30),
        (50, 90),
        (30, 170),
        (70, 170),
    ] {
        assert!(close(at(x, y), stored(red)), "({x}, {y}): {:?}", at(x, y));
    }
    // The notch of the L and the ground beside it are not filled.
    let clear = ClearColour::FIELD.srgb8();
    for (x, y) in [(150, 130), (250, 100), (10, 10)] {
        assert!(close(at(x, y), clear), "({x}, {y}): {:?}", at(x, y));
    }
    // The later fill covers the earlier; the overlay covers the fill and
    // the line that crosses it, while the line shows on the fill beside.
    assert!(close(at(180, 50), stored(blue)), "{:?}", at(180, 50));
    assert!(close(at(50, 120), stored(cream)), "{:?}", at(50, 120));
    assert!(close(at(50, 110), stored(cream)), "{:?}", at(50, 110));
    assert!(
        !close(at(75, 120), stored(red)),
        "the line: {:?}",
        at(75, 120)
    );
    assert!(coverage(&image, ClearColour::FIELD) > 0.3);
}
