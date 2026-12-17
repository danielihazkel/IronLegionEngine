//! What the interface draws on the campaign map itself (T5-050, TDD §11):
//! each province's name under its settlement. The map, its markers and
//! its borders are the renderer's (`il_render::campaign`); the panels
//! around the map are `crate::campaign`'s (T5-051).

use glam::Vec2;
use il_data::{CampaignMap, Locale};

use crate::widgets;

/// One name on the map.
#[derive(Clone, Debug, PartialEq)]
pub struct MapLabel {
    /// The province's id in the map file: the widget is
    /// `campaign_map.<id>`.
    pub id: String,
    /// The locale key of the name.
    pub key: String,
    /// Where the name's top centre stands, in pixels of the frame.
    pub at: Vec2,
}

/// The names of `map`'s provinces, each a little under its settlement:
/// `project` takes a point of the map to pixels of the frame, and a name
/// whose point is outside `screen` is left out.
pub fn province_labels(
    map: &CampaignMap,
    project: impl Fn(Vec2) -> Vec2,
    screen: Vec2,
    drop_px: f32,
) -> Vec<MapLabel> {
    use il_core::Scalar;
    map.provinces
        .iter()
        .filter_map(|p| {
            let at = project(Vec2::new(
                p.settlement.at.x.to_f32_render(),
                p.settlement.at.y.to_f32_render(),
            )) + Vec2::new(0.0, drop_px);
            (at.x >= 0.0 && at.y >= 0.0 && at.x <= screen.x && at.y <= screen.y).then(|| MapLabel {
                id: p.id.clone(),
                key: p.name_key.clone(),
                at,
            })
        })
        .collect()
}

/// Draws the names. They stand on the background layer: the pointer
/// passes through them to the map.
pub fn map_labels(ctx: &egui::Context, locale: &Locale, labels: &[MapLabel]) {
    let per_point = ctx.pixels_per_point();
    for label in labels {
        widgets::map_label(
            ctx,
            &format!("campaign_map.{}", label.id),
            &label.key,
            locale.get(&label.key),
            egui::pos2(label.at.x / per_point, label.at.y / per_point),
        );
    }
}

/// How many turns the way under the pointer takes, written where it ends
/// (T5-051): `at` is that place in pixels of the frame.
pub fn march_label(ctx: &egui::Context, locale: &Locale, turns: u16, at: Vec2) {
    let per_point = ctx.pixels_per_point();
    widgets::map_label(
        ctx,
        "campaign_map.march",
        "il.campaign.march_turns",
        &locale.fmt("il.campaign.march_turns", &[("turns", &turns)]),
        egui::pos2(at.x / per_point, (at.y - 34.0) / per_point),
    );
}
