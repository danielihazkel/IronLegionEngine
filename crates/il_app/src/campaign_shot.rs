//! A campaign map as a PNG and a sidecar, with no window (T5-050, Agent
//! Interface Spec §7.1, REQ-AGT-020).
//!
//! The campaign is played by the engine alone to the turn asked for, the
//! view of the faction asked for is taken (the debug view when none is
//! named), and the frame is built by what a window uses:
//! `il_render::campaign` for the map, `il_ui::campaign_map` for the names.
//! The sidecar's `campaign` block lists every province with its owner and
//! the colour it was filled in, and the armies drawn. The structural
//! checks read the image back: a province on the screen shows the colour
//! the sidecar says, and no more and no fewer armies and names are drawn
//! than the view holds.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use glam::Vec2;
use il_cli::codes;
use il_cli::output::{DiagnosticOut, display_path, hash_text};
use il_core::ProvinceId;
use il_data::{ContentId, Registries};
use il_render::{
    Camera, CampaignMesh, CampaignSnapshot, CampaignSnapshotInput, ClearColour, EguiPaint,
    FieldTint, FrameScene, LineScene, PolygonScene, Renderer, Rgba8Image, SpriteScene, army_marker,
    build_campaign_snapshot, campaign_scene, coverage, settlement_half,
};
use il_sim_campaign::{CampaignStart, CampaignView, CampaignWorld, SetupError, Viewer};
use il_ui::{UiContext, map_labels, province_labels};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::shot::{CAPTURE_SCHEMA, Origin, Point, refused_by, rounded};

/// Map units kept free around the map, when the request names none.
const DEFAULT_MARGIN: f32 = 40.0;
/// How far a pixel may be from the colour it was given and still be it:
/// adapters round a channel differently by one or two.
const TINT_TOLERANCE: u8 = 3;
/// The seed of a campaign shot that names none: `il_cli campaign run`'s.
pub(crate) const DEFAULT_SEED: u64 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CampaignFit {
    Map,
}

/// Where the camera looks on a campaign map.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(untagged)]
pub(crate) enum CampaignCamera {
    Fit {
        fit: CampaignFit,
        #[serde(default)]
        margin: Option<f32>,
    },
    Placed {
        center: Point,
        zoom: f32,
    },
}

/// What a shot of a campaign names beside its name, turn, seed and size.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CampaignShot {
    /// The campaign map's Content ID.
    pub(crate) map: String,
    /// The faction whose fair view is drawn; none draws the debug view.
    pub(crate) faction: Option<String>,
    /// The province drawn as under the pointer, by its id in the map.
    pub(crate) hover: Option<String>,
    pub(crate) select: Option<String>,
    pub(crate) camera: CampaignCamera,
}

/// The campaign `map` after `turn` turns the engine played alone.
pub(crate) fn open(
    regs: &Arc<Registries>,
    map: &str,
    seed: u64,
    turn: u32,
    origin: &Origin,
) -> anyhow::Result<CampaignWorld> {
    let unknown = |what: String| origin.fault(codes::CAPTURE_UNKNOWN_CAMPAIGN, what);
    let id = ContentId::new(map).map_err(|e| unknown(format!("campaign {map:?}: {e}")))?;
    let start = CampaignStart {
        map: id,
        seed,
        humans: Vec::new(),
    };
    let mut world = match CampaignWorld::new(&start, regs.clone()) {
        Ok(world) => world,
        Err(SetupError::UnknownMap(_)) => {
            let mut have: Vec<&str> = regs.campaign_maps.ids().map(ContentId::as_str).collect();
            have.sort_unstable();
            return Err(unknown(if have.is_empty() {
                format!("no campaign map `{map}`: the content has no campaign map")
            } else {
                format!(
                    "no campaign map `{map}` in the content: it has {}",
                    have.join(", ")
                )
            }));
        }
        Err(e) => return Err(anyhow::Error::new(e).context(format!("starting `{map}`"))),
    };
    while world.turn().0 < turn {
        let before = world.turn().0;
        world.end_turn();
        anyhow::ensure!(
            world.turn().0 > before,
            "the campaign `{map}` stops at turn {before} and never reaches turn {turn}"
        );
    }
    Ok(world)
}

/// The camera a request asks for, over a map of `size`.
pub(crate) fn place(camera: CampaignCamera, size: Vec2, screen: Vec2) -> Camera {
    match camera {
        CampaignCamera::Fit { margin, .. } => {
            Camera::campaign_fit(size, screen, margin.unwrap_or(DEFAULT_MARGIN))
        }
        CampaignCamera::Placed { center, zoom } => {
            Camera::campaign(Vec2::new(center.x, center.y), zoom)
        }
    }
}

/// The scenes of one campaign frame, kept between frames for their
/// capacity.
#[derive(Default)]
pub(crate) struct CampaignScenes {
    pub(crate) snapshot: CampaignSnapshot,
    pub(crate) fills: PolygonScene,
    pub(crate) overlay: PolygonScene,
    sprites: SpriteScene,
    lines: LineScene,
}

impl CampaignScenes {
    /// Builds the frame of `view` under `camera`.
    pub(crate) fn build(
        &mut self,
        input: &CampaignSnapshotInput<'_>,
        mesh: &CampaignMesh,
        camera: &Camera,
        screen: Vec2,
    ) {
        build_campaign_snapshot(input, &mut self.snapshot);
        campaign_scene(
            &self.snapshot,
            mesh,
            camera,
            screen,
            &mut self.fills,
            &mut self.overlay,
        );
    }

    /// The frame as the renderer takes it: the sea, the map, its markers.
    pub(crate) fn frame(&self) -> FrameScene<'_> {
        FrameScene {
            clear: ClearColour::SEA,
            // No battlefield is drawn under a campaign map.
            camera: None,
            sprites: &self.sprites,
            lines: &self.lines,
            fills: Some(&self.fills),
            overlay: Some(&self.overlay),
            tint: FieldTint::NONE,
        }
    }
}

fn hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

fn pixel(image: &Rgba8Image, at: Vec2) -> Option<[u8; 3]> {
    if at.x < 0.0 || at.y < 0.0 {
        return None;
    }
    let (x, y) = (at.x as u32, at.y as u32);
    if x >= image.width || y >= image.height {
        return None;
    }
    let i = ((y * image.width + x) * 4) as usize;
    image.pixels.get(i..i + 3).map(|p| [p[0], p[1], p[2]])
}

fn close(a: [u8; 3], b: [u8; 3]) -> bool {
    (0..3).all(|c| a[c].abs_diff(b[c]) <= TINT_TOLERANCE)
}

/// Where a province's fill is read in the image: four points inside
/// each of its triangles (the centre, and half-way from it to each
/// corner), the largest triangle first. A marker, a name or a road may
/// cover some of them; the province shows its colour when one of them
/// does.
fn samples(shape: &il_render::ProvinceShape, camera: &Camera, screen: Vec2) -> Vec<Vec2> {
    let mut triangles: Vec<(f32, [Vec2; 3])> = shape
        .triangles
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| shape.points[i as usize]);
            ((b - a).perp_dot(c - a).abs(), [a, b, c])
        })
        .collect();
    triangles.sort_by(|x, y| y.0.total_cmp(&x.0));
    triangles
        .into_iter()
        .flat_map(|(_, [a, b, c])| {
            let centre = (a + b + c) / 3.0;
            [
                centre,
                (centre + a) * 0.5,
                (centre + b) * 0.5,
                (centre + c) * 0.5,
            ]
        })
        .map(|p| camera.world_to_screen(p, 0.0, screen))
        .filter(|s| s.x >= 1.0 && s.y >= 1.0 && s.x < screen.x - 1.0 && s.y < screen.y - 1.0)
        .collect()
}

/// One capture's request.
pub(crate) struct Request<'a> {
    pub(crate) name: &'a str,
    pub(crate) size: (u32, u32),
    pub(crate) turn: u32,
    pub(crate) seed: Option<u64>,
    /// The camera as the shot wrote it, for the sidecar.
    pub(crate) camera_request: &'a Value,
    pub(crate) origin: &'a Origin,
    pub(crate) shot: &'a CampaignShot,
}

pub(crate) struct CampaignCaptured {
    pub(crate) sidecar: Value,
    pub(crate) image: PathBuf,
    pub(crate) failed: Vec<DiagnosticOut>,
}

/// Draws one campaign shot into `out` and checks it.
pub(crate) fn capture(
    request: &Request<'_>,
    regs: &Arc<Registries>,
    renderer: &mut Renderer,
    out: &Path,
) -> anyhow::Result<CampaignCaptured> {
    let shot = request.shot;
    let origin = request.origin;
    let unknown = |what: String| origin.fault(codes::CAPTURE_UNKNOWN_CAMPAIGN, what);
    let seed = request.seed.unwrap_or(DEFAULT_SEED);
    let world = open(regs, &shot.map, seed, request.turn, origin)?;
    let map = world.map();
    let viewer = match &shot.faction {
        None => Viewer::Debug,
        Some(name) => {
            let known = ContentId::new(name)
                .ok()
                .and_then(|id| world.faction_of(&id));
            let Some(faction) = known else {
                let have: Vec<&str> = world
                    .factions()
                    .iter()
                    .map(|f| world.faction_content(f.id).as_str())
                    .collect();
                return Err(unknown(format!(
                    "shot {:?}: no faction `{name}` in the campaign `{}`: it has {}",
                    request.name,
                    shot.map,
                    have.join(", ")
                )));
            };
            Viewer::Faction(faction)
        }
    };
    let province = |what: &str, name: &Option<String>| -> anyhow::Result<Option<ProvinceId>> {
        let Some(name) = name else {
            return Ok(None);
        };
        world.province_of(name).map(Some).ok_or_else(|| {
            unknown(format!(
                "shot {:?}: {what} names the province {name:?}, which the map `{}` has not",
                request.name, shot.map
            ))
        })
    };
    let hover = province("hover", &shot.hover)?;
    let select = province("select", &shot.select)?;
    let view: CampaignView = world.view(viewer);
    let mesh = CampaignMesh::build(map);
    let screen = Vec2::new(request.size.0 as f32, request.size.1 as f32);
    let camera = place(shot.camera, mesh.size, screen);

    let mut scenes = CampaignScenes::default();
    scenes.build(
        &CampaignSnapshotInput {
            view: &view,
            map,
            regs,
            hover,
            select,
            selected_army: None,
        },
        &mesh,
        &camera,
        screen,
    );
    let labels = province_labels(
        map,
        |p| camera.world_to_screen(p, 0.0, screen),
        screen,
        settlement_half(3) + 5.0,
    );
    // The names are the interface's: a frame of it with no window. A new
    // name is only measured in its first frame, so two are run and the
    // second is drawn with the textures of both.
    let mut ui = UiContext::headless(request.size, 1.0);
    let first = ui.run(None, |ctx| map_labels(ctx, &regs.locale, &labels));
    let second = ui.run(None, |ctx| map_labels(ctx, &regs.locale, &labels));
    let names_drawn = ui.widgets().iter().filter(|w| w.visible).count();
    let mut textures = first.textures_delta;
    textures.append(second.textures_delta);

    renderer.resize(request.size.0, request.size.1);
    let drawn = renderer
        .render(
            &scenes.frame(),
            Some(&mut EguiPaint {
                textures_delta: &mut textures,
                primitives: &second.primitives,
                pixels_per_point: second.pixels_per_point,
            }),
        )
        .context("drawing the frame")?;
    anyhow::ensure!(drawn, "the offscreen frame was not drawn");
    let image = renderer.read_back().context("reading the frame back")?;
    let covered = coverage(&image, ClearColour::SEA);

    // What the image shows of each province.
    let mut provinces = Vec::new();
    let mut wrong = Vec::new();
    for (i, p) in view.provinces.iter().enumerate() {
        let draw = scenes.snapshot.provinces[i];
        let points = samples(&mesh.provinces[i], &camera, screen);
        let found = points
            .iter()
            .find(|at| pixel(&image, **at).is_some_and(|px| close(px, draw.tint)))
            .or(points.first());
        let seen = found.and_then(|at| pixel(&image, *at));
        if let Some(px) = seen
            && !close(px, draw.tint)
        {
            wrong.push(format!(
                "{} is filled {} and shows {}",
                p.name,
                hex(draw.tint),
                hex(px)
            ));
        }
        provinces.push(json!({
            "id": p.name,
            "owner": world.faction_content(p.owner).as_str(),
            "tint": hex(draw.tint),
            "in_sight": draw.in_sight,
            "hovered": draw.hovered,
            "selected": draw.selected,
            "sample": found.map(|at| json!([rounded(at.x), rounded(at.y)])),
            "pixel": seen.map(hex),
        }));
    }
    let armies: Vec<Value> = scenes
        .snapshot
        .armies
        .iter()
        .map(|a| {
            let at = army_marker(&mesh, &camera, screen, a);
            json!({
                "id": a.id.0,
                "faction": world.faction_content(a.faction).as_str(),
                "province": map.provinces[usize::from(a.province.0)].id,
                "at": [rounded(at.x), rounded(at.y)],
                "general_rank": a.general_rank,
            })
        })
        .collect();
    // The simulation's own counts, not the renderer's: the armies the
    // view holds, and of them those that stand where the viewer sees.
    let armies_in_view = view.armies.len();
    let armies_out_of_sight = view
        .armies
        .iter()
        .filter(|a| !view.provinces[usize::from(a.province.0)].in_sight)
        .count();

    let image_path = out.join(format!("{}.png", request.name));
    let sidecar_path = out.join(format!("{}.json", request.name));
    let adapter = renderer.adapter();
    let sidecar = json!({
        "capture_version": 1,
        "name": request.name,
        "image": display_path(&image_path),
        "size": [request.size.0, request.size.1],
        "kind": "campaign",
        "engine_version": env!("CARGO_PKG_VERSION"),
        "adapter": { "name": adapter.name, "backend": adapter.backend, "kind": adapter.kind.label() },
        "frame": 0,
        "coverage": (f64::from(covered) * 10_000.0).round() / 10_000.0,
        "ui": false,
        "source": {
            "from": "campaign",
            "path": shot.map,
            "seed": seed,
            "content_hash": hash_text(regs.content_registry_hash),
        },
        "battle": null,
        "campaign": {
            "map": shot.map,
            "turn": world.turn().0,
            "state_hash": hash_text(world.hash().0),
            "viewer": shot.faction,
            "fair": view.fair,
            "camera": {
                "center": { "x": rounded(camera.center.x), "y": rounded(camera.center.y) },
                "zoom": rounded(camera.zoom),
                "request": request.camera_request,
            },
            "provinces": provinces,
            "armies": armies,
            "world": {
                "provinces": view.provinces.len(),
                "armies_in_view": armies_in_view,
                "names_on_screen": labels.len(),
            },
            "drawn": {
                "triangles": scenes.fills.triangle_count(),
                "marker_triangles": scenes.overlay.triangle_count(),
                "provinces": mesh.provinces.len(),
                "armies": scenes.snapshot.armies.len(),
                "names": names_drawn,
            },
        },
    });
    if let Some(problems) = refused_by(CAPTURE_SCHEMA, &sidecar) {
        anyhow::bail!(
            "the sidecar of {:?} does not match capture.schema.json: {problems}",
            request.name
        );
    }
    // The folder is made only now: a shot that is refused writes nothing.
    std::fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
    let png = il_cli::genart::encode_png(&image.pixels, image.width, image.height)?;
    std::fs::write(&image_path, png)
        .with_context(|| format!("writing {}", image_path.display()))?;
    let mut text = serde_json::to_string_pretty(&sidecar)?;
    text.push('\n');
    std::fs::write(&sidecar_path, text)
        .with_context(|| format!("writing {}", sidecar_path.display()))?;

    // The structural checks (Agent Interface Spec §7.1).
    let mut failed = Vec::new();
    let mut fail = |code: il_data::codes::Code, message: String| {
        failed.push(DiagnosticOut::error(code, message).file(&sidecar_path));
    };
    if covered <= 0.0 {
        fail(
            codes::CAPTURE_BLANK,
            format!("shot {:?}: every pixel is the clear colour", request.name),
        );
    }
    if !wrong.is_empty() {
        fail(
            codes::CAPTURE_PROVINCE_TINT,
            format!(
                "shot {:?}: {} province(s) do not show the colour they were filled in: {}",
                request.name,
                wrong.len(),
                wrong.join("; ")
            ),
        );
    }
    let armies_drawn = scenes.snapshot.armies.len();
    if armies_drawn != armies_in_view || armies_out_of_sight > 0 {
        fail(
            codes::CAPTURE_CAMPAIGN_COUNTS,
            format!(
                "shot {:?}: {armies_drawn} armies drawn, the view holds {armies_in_view}, {armies_out_of_sight} of them where the viewer does not see",
                request.name
            ),
        );
    }
    if names_drawn != labels.len() {
        fail(
            codes::CAPTURE_CAMPAIGN_COUNTS,
            format!(
                "shot {:?}: {names_drawn} province names drawn, {} provinces have their settlement on the screen",
                request.name,
                labels.len()
            ),
        );
    }
    Ok(CampaignCaptured {
        sidecar,
        image: image_path,
        failed,
    })
}
