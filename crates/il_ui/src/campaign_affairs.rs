//! The campaign's three screens over the map (T5-053, TDD §11,
//! REQ-UI-002): diplomacy, the research tree and the faction overview.
//!
//! Each is a function over the fair view of the player's faction, like the
//! panels of [`crate::campaign`], and returns what was clicked as a
//! [`CampaignAction`]. One is open at a time; the application says which
//! ([`CampaignScreen`]) and keeps what a screen remembers between frames
//! ([`AffairsState`]): the gold written beside a proposal, and the
//! technology a switch of research waits to be confirmed for.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;

use egui::RichText;
use il_core::{FactionId, S, Scalar};
use il_data::{ContentId, FactionStat, Handle, Locale, Registries, TechEffect, Technology};
use il_sim_campaign::{
    AttitudeTerms, CampaignView, DiplomacyAction, FactionOwnView, OfferNeed, Relation,
};

use crate::campaign::{
    CampaignAction, CampaignModel, building_name_key, faction_name_key, may_order,
    province_name_key, unit_name_key,
};
use crate::widgets::{self, ButtonStyle};

/// One of the screens over the campaign map.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum CampaignScreen {
    Diplomacy,
    Research,
    Overview,
}

impl CampaignScreen {
    pub const ALL: [CampaignScreen; 3] = [
        CampaignScreen::Diplomacy,
        CampaignScreen::Research,
        CampaignScreen::Overview,
    ];

    /// The name a script and the widget tree know it by.
    pub const fn name(self) -> &'static str {
        match self {
            CampaignScreen::Diplomacy => "diplomacy",
            CampaignScreen::Research => "research",
            CampaignScreen::Overview => "overview",
        }
    }

    /// The locale key of its title, which is also its button's text.
    pub const fn title_key(self) -> &'static str {
        match self {
            CampaignScreen::Diplomacy => "il.campaign.diplomacy.title",
            CampaignScreen::Research => "il.campaign.research.title",
            CampaignScreen::Overview => "il.campaign.overview.title",
        }
    }
}

/// What the screens keep between frames.
#[derive(Clone, Debug, Default)]
pub struct AffairsState {
    /// The gold written beside the proposal to a faction. A faction
    /// without an entry shows what would tip its answer.
    pub gold: BTreeMap<FactionId, i64>,
    /// The technology a click asked to research while points of another
    /// would be lost: the question is up (decision of 2026-12-18).
    pub switch_to: Option<ContentId>,
}

fn own_faction(view: &CampaignView) -> Option<&FactionOwnView> {
    let me = view.viewer?;
    view.factions.get(usize::from(me.0))?.own.as_ref()
}

fn signed(n: i64) -> String {
    if n > 0 {
        format!("+{n}")
    } else {
        n.to_string()
    }
}

/// A number of the simulation to two places, with its sign.
fn points(value: S) -> String {
    let shown = value.to_f32_render();
    if shown > 0.0 {
        format!("+{shown:.2}")
    } else {
        format!("{shown:.2}")
    }
}

fn relation_key(state: Relation) -> &'static str {
    match state {
        Relation::War => "il.campaign.relation.war",
        Relation::Peace => "il.campaign.relation.peace",
        Relation::Trade => "il.campaign.relation.trade",
        Relation::Alliance => "il.campaign.relation.alliance",
    }
}

/// The locale key of a diplomatic action, as an order names it.
pub fn diplomacy_action_key(action: DiplomacyAction) -> &'static str {
    match action {
        DiplomacyAction::DeclareWar => "il.campaign.diplomacy.declare_war",
        DiplomacyAction::Break => "il.campaign.diplomacy.break",
        DiplomacyAction::ProposePeace => "il.campaign.diplomacy.peace",
        DiplomacyAction::ProposeTrade => "il.campaign.diplomacy.trade",
        DiplomacyAction::ProposeAlliance => "il.campaign.diplomacy.alliance",
        DiplomacyAction::Accept => "il.campaign.diplomacy.accept",
        DiplomacyAction::Decline => "il.campaign.diplomacy.decline",
    }
}

/// The locale key of a diplomatic action as a button that orders it.
fn diplomacy_button_key(action: DiplomacyAction) -> &'static str {
    match action {
        DiplomacyAction::DeclareWar => "il.campaign.diplomacy.do.declare_war",
        DiplomacyAction::Break => "il.campaign.diplomacy.do.break",
        DiplomacyAction::ProposePeace => "il.campaign.diplomacy.do.peace",
        DiplomacyAction::ProposeTrade => "il.campaign.diplomacy.do.trade",
        DiplomacyAction::ProposeAlliance => "il.campaign.diplomacy.do.alliance",
        DiplomacyAction::Accept => "il.campaign.diplomacy.do.accept",
        DiplomacyAction::Decline => "il.campaign.diplomacy.do.decline",
    }
}

/// What stands between the player's faction and another, read the right
/// way round whichever of the two has the lower number.
struct Toward<'a> {
    state: Relation,
    /// What the other thinks of the player's faction.
    attitude: Option<S>,
    terms: Option<&'a AttitudeTerms>,
    /// What the player's faction could propose to it.
    offers: &'a [OfferNeed],
}

fn toward(view: &CampaignView, me: FactionId, other: FactionId) -> Option<Toward<'_>> {
    view.relations.iter().find_map(|r| {
        if r.a == me && r.b == other {
            Some(Toward {
                state: r.state,
                attitude: r.attitude_ba,
                terms: r.terms_ba.as_ref(),
                offers: r.offers_ab.as_deref().unwrap_or(&[]),
            })
        } else if r.a == other && r.b == me {
            Some(Toward {
                state: r.state,
                attitude: r.attitude_ab,
                terms: r.terms_ab.as_ref(),
                offers: r.offers_ba.as_deref().unwrap_or(&[]),
            })
        } else {
            None
        }
    })
}

/// The terms of an attitude that hold, each with the weight it adds.
fn terms_text(l: &Locale, terms: &AttitudeTerms) -> String {
    [
        ("il.campaign.diplomacy.term.personality", terms.personality),
        ("il.campaign.diplomacy.term.border", terms.border),
        (
            "il.campaign.diplomacy.term.common_enemy",
            terms.common_enemy,
        ),
        ("il.campaign.diplomacy.term.relation", terms.relation),
        ("il.campaign.diplomacy.term.grudge", terms.grudge),
        ("il.campaign.diplomacy.term.fear", terms.fear),
        ("il.campaign.diplomacy.term.drift", terms.drift),
    ]
    .iter()
    .filter(|(_, value)| *value != S::ZERO)
    .map(|(key, value)| format!("{} {}", points(*value), l.get(key)))
    .collect::<Vec<_>>()
    .join(", ")
}

/// The powers other than the two that stand in `state` with `faction`.
fn others_in(
    model: &CampaignModel<'_>,
    me: FactionId,
    faction: FactionId,
    state: Relation,
) -> Vec<String> {
    let view = model.view;
    let l = &model.regs.locale;
    view.relations
        .iter()
        .filter(|r| r.state == state)
        .filter_map(|r| {
            if r.a == faction {
                Some(r.b)
            } else if r.b == faction {
                Some(r.a)
            } else {
                None
            }
        })
        .filter(|other| *other != me)
        .filter(|other| {
            view.factions
                .get(usize::from(other.0))
                .is_some_and(|f| !f.rebels && !f.destroyed)
        })
        .map(|other| l.get(faction_name_key(view, model.regs, other)).to_string())
        .collect()
}

/// What a proposal would take, as the view knows it.
fn need_text(l: &Locale, need: &OfferNeed) -> (&'static str, String) {
    match (need.accepted_now, need.gold_needed) {
        (None, _) => (
            "il.campaign.diplomacy.need.person",
            l.get("il.campaign.diplomacy.need.person").to_string(),
        ),
        (Some(true), Some(gold)) if gold < 0 => (
            "il.campaign.diplomacy.need.would_pay",
            l.fmt("il.campaign.diplomacy.need.would_pay", &[("gold", &-gold)]),
        ),
        (Some(true), _) => (
            "il.campaign.diplomacy.need.accepts",
            l.get("il.campaign.diplomacy.need.accepts").to_string(),
        ),
        (Some(false), Some(gold)) => (
            "il.campaign.diplomacy.need.gold",
            l.fmt("il.campaign.diplomacy.need.gold", &[("gold", &gold)]),
        ),
        (Some(false), None) => (
            "il.campaign.diplomacy.need.never",
            l.get("il.campaign.diplomacy.need.never").to_string(),
        ),
    }
}

fn close_row(ui: &mut egui::Ui, l: &Locale, action: &mut Option<CampaignAction>) {
    ui.add_space(6.0);
    if widgets::button_key(ui, l, "close", "il.campaign.screen.close").clicked() {
        *action = Some(CampaignAction::CloseScreen);
    }
}

fn screen_window<R>(
    ctx: &egui::Context,
    l: &Locale,
    screen: CampaignScreen,
    width: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> Option<R> {
    let id = format!("campaign_{}", screen.name());
    widgets::window(
        ctx,
        &id,
        Some((screen.title_key(), l.get(screen.title_key()))),
        |w| {
            w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .default_width(width)
        },
        |ui| {
            ui.set_min_width(width);
            add(ui)
        },
    )
}

/// The diplomacy screen: each other power with its relation to the
/// player's faction, what it thinks of it and why that is moving, the
/// orders that wait for the turn's end, its open proposal, and what the
/// relation lets the player do (SIM-CAMP-030, 031).
pub fn diplomacy_screen(
    ctx: &egui::Context,
    model: &CampaignModel<'_>,
    state: &mut AffairsState,
) -> Option<CampaignAction> {
    let l = &model.regs.locale;
    let view = model.view;
    let me = view.viewer?;
    let orders = may_order(model);
    let own = own_faction(view);
    let mut action = None;
    screen_window(ctx, l, CampaignScreen::Diplomacy, 620.0, |ui| {
        widgets::weak_key(ui, l, "note", "il.campaign.diplomacy.note");
        egui::ScrollArea::vertical()
            .max_height(520.0)
            .show(ui, |ui| {
                for faction in view.factions.iter().filter(|f| f.id != me && !f.rebels) {
                    ui.separator();
                    widgets::group(ui, faction.content.as_str(), |ui| {
                        let name = l.get(faction_name_key(view, model.regs, faction.id));
                        if faction.destroyed {
                            ui.horizontal(|ui| {
                                widgets::label(ui, "name", None, RichText::new(name).strong());
                                widgets::weak_key(
                                    ui,
                                    l,
                                    "destroyed",
                                    "il.campaign.diplomacy.destroyed",
                                );
                            });
                            return;
                        }
                        let Some(with) = toward(view, me, faction.id) else {
                            return;
                        };
                        ui.horizontal(|ui| {
                            widgets::label(ui, "name", None, RichText::new(name).strong());
                            widgets::label_key(ui, l, "relation", relation_key(with.state));
                            widgets::label(
                                ui,
                                "provinces",
                                Some("il.campaign.diplomacy.provinces"),
                                l.fmt(
                                    "il.campaign.diplomacy.provinces",
                                    &[("n", &faction.provinces)],
                                ),
                            );
                        });
                        if let Some(attitude) = with.attitude {
                            let change = with.terms.map_or(S::ZERO, |t| t.change);
                            widgets::label(
                                ui,
                                "attitude",
                                Some("il.campaign.diplomacy.attitude"),
                                l.fmt(
                                    "il.campaign.diplomacy.attitude",
                                    &[
                                        ("attitude", &points(attitude) as &dyn Display),
                                        ("change", &points(change)),
                                    ],
                                ),
                            );
                        }
                        if let Some(terms) = with.terms {
                            let text = terms_text(l, terms);
                            if !text.is_empty() {
                                widgets::label(
                                    ui,
                                    "terms",
                                    Some("il.campaign.diplomacy.terms"),
                                    RichText::new(
                                        l.fmt("il.campaign.diplomacy.terms", &[("terms", &text)]),
                                    )
                                    .weak(),
                                );
                            }
                        }
                        for (id, key, state) in [
                            ("at_war", "il.campaign.diplomacy.at_war_with", Relation::War),
                            (
                                "allied",
                                "il.campaign.diplomacy.allied_with",
                                Relation::Alliance,
                            ),
                            (
                                "trading",
                                "il.campaign.diplomacy.trading_with",
                                Relation::Trade,
                            ),
                        ] {
                            let names = others_in(model, me, faction.id, state);
                            if !names.is_empty() {
                                widgets::label(
                                    ui,
                                    id,
                                    Some(key),
                                    RichText::new(l.fmt(key, &[("factions", &names.join(", "))]))
                                        .weak(),
                                );
                            }
                        }

                        // What the player's faction ordered toward it
                        // this turn: it waits, and can be taken back.
                        let waiting: Vec<_> = own
                            .map(|o| {
                                o.ordered
                                    .iter()
                                    .filter(|o| o.target == faction.id)
                                    .collect()
                            })
                            .unwrap_or_default();
                        for (i, order) in waiting.iter().enumerate() {
                            let what = l.get(diplomacy_action_key(order.action));
                            let key = if order.gold == 0 {
                                "il.campaign.diplomacy.ordered"
                            } else {
                                "il.campaign.diplomacy.ordered_gold"
                            };
                            widgets::label(
                                ui,
                                &format!("ordered.{i}"),
                                Some(key),
                                RichText::new(l.fmt(
                                    key,
                                    &[("action", &what as &dyn Display), ("gold", &order.gold)],
                                ))
                                .strong(),
                            );
                        }
                        if !waiting.is_empty()
                            && widgets::button_styled(
                                ui,
                                "withdraw",
                                Some("il.campaign.diplomacy.withdraw"),
                                l.get("il.campaign.diplomacy.withdraw"),
                                ButtonStyle {
                                    enabled: orders,
                                    ..ButtonStyle::default()
                                },
                            )
                            .clicked()
                        {
                            action = Some(CampaignAction::Withdraw { target: faction.id });
                        }
                        let free = orders && waiting.is_empty();
                        let enabled = ButtonStyle {
                            enabled: free,
                            ..ButtonStyle::default()
                        };

                        // Its open proposal to the player's faction, and
                        // the player's to it where a person answers.
                        for proposal in &view.proposals {
                            let what = l.get(diplomacy_action_key(proposal.action));
                            if proposal.from == faction.id && proposal.to == me {
                                widgets::label(
                                    ui,
                                    "proposal",
                                    Some("il.campaign.diplomacy.proposes"),
                                    l.fmt(
                                        "il.campaign.diplomacy.proposes",
                                        &[
                                            ("action", &what as &dyn Display),
                                            ("gold", &signed(proposal.gold)),
                                        ],
                                    ),
                                );
                                ui.horizontal(|ui| {
                                    for (id, answer) in [
                                        ("accept", DiplomacyAction::Accept),
                                        ("decline", DiplomacyAction::Decline),
                                    ] {
                                        let key = diplomacy_button_key(answer);
                                        if widgets::button_styled(
                                            ui,
                                            id,
                                            Some(key),
                                            l.get(key),
                                            enabled,
                                        )
                                        .clicked()
                                        {
                                            action = Some(CampaignAction::Diplomacy {
                                                target: faction.id,
                                                action: answer,
                                                gold: 0,
                                            });
                                        }
                                    }
                                });
                            } else if proposal.from == me && proposal.to == faction.id {
                                widgets::label(
                                    ui,
                                    "proposed",
                                    Some("il.campaign.diplomacy.proposed"),
                                    l.fmt(
                                        "il.campaign.diplomacy.proposed",
                                        &[
                                            ("action", &what as &dyn Display),
                                            ("gold", &signed(proposal.gold)),
                                        ],
                                    ),
                                );
                            }
                        }

                        // What the relation allows.
                        ui.horizontal(|ui| {
                            for (id, act, from) in [
                                (
                                    "declare_war",
                                    DiplomacyAction::DeclareWar,
                                    [Relation::Peace, Relation::Trade],
                                ),
                                (
                                    "break",
                                    DiplomacyAction::Break,
                                    [Relation::Trade, Relation::Alliance],
                                ),
                            ] {
                                let key = diplomacy_button_key(act);
                                if from.contains(&with.state)
                                    && widgets::button_styled(
                                        ui,
                                        id,
                                        Some(key),
                                        l.get(key),
                                        enabled,
                                    )
                                    .clicked()
                                {
                                    action = Some(CampaignAction::Diplomacy {
                                        target: faction.id,
                                        action: act,
                                        gold: 0,
                                    });
                                }
                            }
                        });
                        for need in with.offers {
                            let tips = need.gold_needed.unwrap_or(0).max(0);
                            let mut gold = state.gold.get(&faction.id).copied().unwrap_or(tips);
                            ui.horizontal(|ui| {
                                let key = diplomacy_button_key(need.action);
                                if widgets::button_styled(
                                    ui,
                                    "propose",
                                    Some(key),
                                    l.get(key),
                                    enabled,
                                )
                                .clicked()
                                {
                                    action = Some(CampaignAction::Diplomacy {
                                        target: faction.id,
                                        action: need.action,
                                        gold,
                                    });
                                }
                                widgets::label_key(
                                    ui,
                                    l,
                                    "gold_label",
                                    "il.campaign.diplomacy.gold",
                                );
                                if widgets::drag_value(
                                    ui,
                                    "gold",
                                    Some("il.campaign.diplomacy.gold"),
                                    &mut gold,
                                    Some(-1_000_000..=1_000_000),
                                    |d| d.speed(10.0),
                                )
                                .changed()
                                {
                                    state.gold.insert(faction.id, gold);
                                }
                                let (key, text) = need_text(l, need);
                                widgets::label(ui, "need", Some(key), RichText::new(text).weak());
                            });
                        }
                    });
                }
            });
        close_row(ui, l, &mut action);
    });
    action
}

fn category_key(category: &str) -> &'static str {
    match category {
        "military" => "il.campaign.research.category.military",
        "economic" => "il.campaign.research.category.economic",
        "political" => "il.campaign.research.category.political",
        "magic" => "il.campaign.research.category.magic",
        _ => "il.campaign.research.category.other",
    }
}

fn stat_key(stat: FactionStat) -> &'static str {
    match stat {
        FactionStat::TaxMult => "il.campaign.stat.tax_mult",
        FactionStat::Production => "il.campaign.stat.production",
        FactionStat::Movement => "il.campaign.stat.movement",
        FactionStat::Upkeep => "il.campaign.stat.upkeep",
        FactionStat::Growth => "il.campaign.stat.growth",
        FactionStat::PublicOrder => "il.campaign.stat.public_order",
        FactionStat::Research => "il.campaign.stat.research",
        FactionStat::Morale => "il.campaign.stat.morale",
        FactionStat::RecruitExperience => "il.campaign.stat.recruit_experience",
    }
}

/// What a technology brings, one phrase an effect.
fn effects_text(regs: &Registries, tech: &Technology) -> String {
    let l = &regs.locale;
    tech.effects
        .iter()
        .map(|effect| match effect {
            TechEffect::UnlockUnit { target, .. } => l.fmt(
                "il.campaign.research.unlocks",
                &[("what", &l.get(unit_name_key(regs, target)))],
            ),
            TechEffect::UnlockBuilding { target, .. } => l.fmt(
                "il.campaign.research.unlocks",
                &[("what", &l.get(building_name_key(regs, target)))],
            ),
            TechEffect::Modifier { stat, value } => {
                let shown = value.to_f32_render();
                let amount = if stat.multiplies() {
                    format!("×{shown:.2}")
                } else if shown > 0.0 {
                    format!("+{shown}")
                } else {
                    format!("{shown}")
                };
                format!("{} {amount}", l.get(stat_key(*stat)))
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// A technology of the tree with where it is drawn.
struct Leaf<'a> {
    id: &'a ContentId,
    handle: Handle<Technology>,
    tech: &'a Technology,
    /// How many prerequisites deep it stands: 0 with none.
    depth: usize,
}

/// The technologies the faction may ever research: of its tree, allowed
/// to its culture, each with its depth.
fn tree<'a>(regs: &'a Registries, view: &CampaignView) -> Vec<Leaf<'a>> {
    let Some(faction) = view
        .viewer
        .and_then(|me| view.factions.get(usize::from(me.0)))
        .and_then(|f| regs.factions.lookup(&f.content))
        .map(|h| regs.factions.get(h))
    else {
        return Vec::new();
    };
    fn depth(regs: &Registries, tech: Handle<Technology>, left: u8) -> usize {
        if left == 0 {
            return 0;
        }
        regs.technologies
            .get(tech)
            .prerequisites
            .iter()
            .map(|p| 1 + depth(regs, *p, left - 1))
            .max()
            .unwrap_or(0)
    }
    regs.technologies
        .all_ids()
        .filter_map(|id| Some((id, regs.technologies.lookup(id)?)))
        .map(|(id, handle)| (id, handle, regs.technologies.get(handle)))
        .filter(|(_, _, tech)| {
            tech.tree == faction.tech_tree
                && (tech.cultures.is_empty() || tech.cultures.contains(&faction.culture))
        })
        .map(|(id, handle, tech)| Leaf {
            id,
            handle,
            tech,
            depth: depth(regs, handle, 16),
        })
        .collect()
}

/// The width of a column of the research tree, in points.
const TECH_WIDTH: f32 = 200.0;

/// The turns a technology still takes at the faction's points a turn.
fn turns_left(cost: u16, points: u16, rate: u16) -> Option<u32> {
    (rate > 0).then(|| u32::from(cost.saturating_sub(points)).div_ceil(u32::from(rate)))
}

/// The research tree: the faction's technologies in columns by how many
/// prerequisites deep they stand and a row a category; a click on one that
/// may be researched orders it, after a question when points of the
/// research under way would be lost (SIM-CAMP-040).
pub fn research_screen(
    ctx: &egui::Context,
    model: &CampaignModel<'_>,
    state: &mut AffairsState,
) -> Option<CampaignAction> {
    let l = &model.regs.locale;
    let regs = model.regs;
    let view = model.view;
    let own = own_faction(view)?;
    let orders = may_order(model);
    let leaves = tree(regs, view);
    let name = |id: &ContentId| {
        regs.technologies
            .lookup(id)
            .map_or("il.campaign.unknown", |h| {
                regs.technologies.get(h).name_key.as_str()
            })
    };
    let cost_of = |id: &ContentId| {
        regs.technologies
            .lookup(id)
            .map_or(0, |h| regs.technologies.get(h).cost_turns)
    };
    let mut action = None;
    screen_window(ctx, l, CampaignScreen::Research, 880.0, |ui| {
        widgets::label(
            ui,
            "rate",
            Some("il.campaign.research.rate"),
            l.fmt(
                "il.campaign.research.rate",
                &[("points", &own.research_points)],
            ),
        );
        match &own.research {
            Some((tech, gathered)) => {
                let cost = cost_of(tech);
                let turns = turns_left(cost, *gathered, own.research_points)
                    .map_or_else(|| "—".to_string(), |t| t.to_string());
                widgets::label(
                    ui,
                    "current",
                    Some("il.campaign.research.current"),
                    RichText::new(l.fmt(
                        "il.campaign.research.current",
                        &[
                            ("tech", &l.get(name(tech)) as &dyn Display),
                            ("points", gathered),
                            ("cost", &cost),
                            ("turns", &turns),
                        ],
                    ))
                    .strong(),
                );
            }
            None => {
                widgets::label_key(ui, l, "current", "il.campaign.research.none");
            }
        }

        // The question before a switch that loses points.
        if let Some(wanted) = state.switch_to.clone() {
            let lost = own.research.as_ref().filter(|(tech, _)| *tech != wanted);
            match lost {
                Some((tech, gathered)) if *gathered > 0 => {
                    widgets::group(ui, "switch", |ui| {
                        widgets::label(
                            ui,
                            "question",
                            Some("il.campaign.research.switch"),
                            RichText::new(l.fmt(
                                "il.campaign.research.switch",
                                &[
                                    ("tech", &l.get(name(tech)) as &dyn Display),
                                    ("points", gathered),
                                    ("cost", &cost_of(tech)),
                                    ("to", &l.get(name(&wanted))),
                                ],
                            ))
                            .strong(),
                        );
                        ui.horizontal(|ui| {
                            if widgets::button_key(ui, l, "yes", "il.campaign.research.switch_yes")
                                .clicked()
                            {
                                action = Some(CampaignAction::Research {
                                    tech: wanted.clone(),
                                });
                                state.switch_to = None;
                            }
                            if widgets::button_key(ui, l, "no", "il.campaign.research.switch_no")
                                .clicked()
                            {
                                state.switch_to = None;
                            }
                        });
                    });
                }
                // Nothing would be lost any more: the question is gone.
                _ => state.switch_to = None,
            }
        }

        ui.separator();
        let categories: BTreeSet<&str> = leaves.iter().map(|t| t.tech.category.as_str()).collect();
        let deepest = leaves.iter().map(|t| t.depth).max().unwrap_or(0);
        egui::ScrollArea::both().max_height(440.0).show(ui, |ui| {
            egui::Grid::new("il_research_tree")
                .spacing(egui::vec2(18.0, 10.0))
                .min_col_width(TECH_WIDTH)
                .show(ui, |ui| {
                    for category in &categories {
                        widgets::group(ui, format!("category.{category}"), |ui| {
                            widgets::strong_key(ui, l, "name", category_key(category));
                        });
                        for depth in 0..=deepest {
                            ui.vertical(|ui| {
                                ui.set_width(TECH_WIDTH);
                                for leaf in leaves
                                    .iter()
                                    .filter(|t| t.tech.category == *category && t.depth == depth)
                                {
                                    widgets::group(ui, format!("tech.{}", leaf.id), |ui| {
                                        tech_cell(ui, model, own, leaf, orders, state, &mut action);
                                    });
                                }
                            });
                        }
                        ui.end_row();
                    }
                });
        });
        close_row(ui, l, &mut action);
    });
    action
}

/// One technology of the tree: its name as the button that orders it,
/// where it stands, and what it brings.
fn tech_cell(
    ui: &mut egui::Ui,
    model: &CampaignModel<'_>,
    own: &FactionOwnView,
    leaf: &Leaf<'_>,
    orders: bool,
    state: &mut AffairsState,
    action: &mut Option<CampaignAction>,
) {
    let regs = model.regs;
    let l = &regs.locale;
    let tech = leaf.tech;
    let known = own.known.contains(leaf.id);
    let current = own.research.as_ref().filter(|(id, _)| id == leaf.id);
    let open = own.researchable.contains(leaf.id);
    let clicked = widgets::button_styled(
        ui,
        "research",
        Some(tech.name_key.as_str()),
        l.get(&tech.name_key),
        ButtonStyle {
            enabled: orders && open && current.is_none(),
            ..ButtonStyle::default()
        },
    )
    .clicked();
    if clicked {
        match &own.research {
            Some((_, gathered)) if *gathered > 0 => state.switch_to = Some(leaf.id.clone()),
            _ => {
                *action = Some(CampaignAction::Research {
                    tech: leaf.id.clone(),
                });
            }
        }
    }
    let (key, text) = if known {
        (
            "il.campaign.research.state.known",
            l.get("il.campaign.research.state.known").to_string(),
        )
    } else if let Some((_, gathered)) = current {
        let turns = turns_left(tech.cost_turns, *gathered, own.research_points)
            .map_or_else(|| "—".to_string(), |t| t.to_string());
        (
            "il.campaign.research.state.under_way",
            l.fmt(
                "il.campaign.research.state.under_way",
                &[
                    ("points", gathered as &dyn Display),
                    ("cost", &tech.cost_turns),
                    ("turns", &turns),
                ],
            ),
        )
    } else if open {
        let turns = turns_left(tech.cost_turns, 0, own.research_points)
            .map_or_else(|| "—".to_string(), |t| t.to_string());
        (
            "il.campaign.research.state.open",
            l.fmt(
                "il.campaign.research.state.open",
                &[
                    ("cost", &tech.cost_turns as &dyn Display),
                    ("turns", &turns),
                ],
            ),
        )
    } else {
        let needs: Vec<&str> = tech
            .prerequisites
            .iter()
            .filter(|p| **p != leaf.handle)
            .map(|p| regs.technologies.get(*p))
            .filter(|p| !own.known.contains(&p.id))
            .map(|p| l.get(&p.name_key))
            .collect();
        (
            "il.campaign.research.state.locked",
            l.fmt(
                "il.campaign.research.state.locked",
                &[
                    ("cost", &tech.cost_turns as &dyn Display),
                    ("needs", &needs.join(", ")),
                ],
            ),
        )
    };
    widgets::label(ui, "state", Some(key), text);
    let effects = effects_text(regs, tech);
    if !effects.is_empty() {
        widgets::label(ui, "effects", None, RichText::new(effects).weak());
    }
}

/// The faction overview: the treasury and what a turn brings and costs,
/// term by term, the provinces, the armies and the technologies known.
pub fn overview_screen(ctx: &egui::Context, model: &CampaignModel<'_>) -> Option<CampaignAction> {
    let l = &model.regs.locale;
    let regs = model.regs;
    let view = model.view;
    let me = view.viewer?;
    let own = own_faction(view)?;
    let mut action = None;
    screen_window(ctx, l, CampaignScreen::Overview, 640.0, |ui| {
        widgets::label(
            ui,
            "treasury",
            Some("il.campaign.treasury"),
            RichText::new(l.fmt("il.campaign.treasury", &[("gold", &own.treasury)])).strong(),
        );
        egui::ScrollArea::vertical()
            .max_height(520.0)
            .show(ui, |ui| {
                widgets::group(ui, "budget", |ui| {
                    widgets::strong_key(ui, l, "title", "il.campaign.overview.budget");
                    let budget = &own.budget;
                    for (id, key, gold) in [
                        ("tax", "il.campaign.overview.tax", budget.tax),
                        ("goods", "il.campaign.overview.goods", budget.goods),
                    ] {
                        widgets::label(ui, id, Some(key), l.fmt(key, &[("gold", &signed(gold))]));
                    }
                    for (partner, gold) in &budget.trading {
                        let partner_id = view
                            .factions
                            .get(usize::from(partner.0))
                            .map_or_else(String::new, |f| f.content.to_string());
                        widgets::label(
                            ui,
                            &format!("trade.{partner_id}"),
                            Some("il.campaign.overview.trade"),
                            l.fmt(
                                "il.campaign.overview.trade",
                                &[
                                    (
                                        "faction",
                                        &l.get(faction_name_key(view, regs, *partner))
                                            as &dyn Display,
                                    ),
                                    ("gold", &signed(*gold)),
                                ],
                            ),
                        );
                    }
                    for (id, key, gold) in [
                        ("upkeep", "il.campaign.overview.upkeep", -budget.upkeep),
                        (
                            "maintenance",
                            "il.campaign.overview.maintenance",
                            -budget.maintenance,
                        ),
                    ] {
                        widgets::label(ui, id, Some(key), l.fmt(key, &[("gold", &signed(gold))]));
                    }
                    widgets::label(
                        ui,
                        "net",
                        Some("il.campaign.overview.net"),
                        RichText::new(l.fmt(
                            "il.campaign.overview.net",
                            &[("gold", &signed(budget.net()))],
                        ))
                        .strong(),
                    );
                });

                ui.separator();
                widgets::group(ui, "provinces", |ui| {
                    let mine: Vec<_> = view
                        .provinces
                        .iter()
                        .filter(|p| p.owner == me)
                        .filter_map(|p| Some((p, p.own.as_ref()?)))
                        .collect();
                    widgets::label(
                        ui,
                        "title",
                        Some("il.campaign.overview.provinces"),
                        RichText::new(
                            l.fmt("il.campaign.overview.provinces", &[("n", &mine.len())]),
                        )
                        .strong(),
                    );
                    for (province, own) in mine {
                        let tax = match own.tax_level {
                            0 => "il.campaign.tax.low",
                            1 => "il.campaign.tax.normal",
                            _ => "il.campaign.tax.high",
                        };
                        widgets::label(
                            ui,
                            &province.name,
                            Some("il.campaign.overview.province"),
                            l.fmt(
                                "il.campaign.overview.province",
                                &[
                                    (
                                        "province",
                                        &l.get(province_name_key(model.map, province.id))
                                            as &dyn Display,
                                    ),
                                    ("population", &own.population),
                                    ("tax", &l.get(tax)),
                                    ("order", &signed(i64::from(own.order.total))),
                                    ("income", &signed(own.income.tax + own.income.goods)),
                                ],
                            ),
                        );
                    }
                });

                ui.separator();
                widgets::group(ui, "armies", |ui| {
                    let mine: Vec<_> = view.armies.iter().filter(|a| a.faction == me).collect();
                    widgets::label(
                        ui,
                        "title",
                        Some("il.campaign.overview.armies"),
                        RichText::new(l.fmt("il.campaign.overview.armies", &[("n", &mine.len())]))
                            .strong(),
                    );
                    for army in mine {
                        let soldiers: u32 = army.regiments.iter().map(|r| u32::from(r.count)).sum();
                        widgets::label(
                            ui,
                            &army.id.0.to_string(),
                            Some("il.campaign.overview.army"),
                            l.fmt(
                                "il.campaign.overview.army",
                                &[
                                    ("army", &army.id.0 as &dyn Display),
                                    (
                                        "province",
                                        &l.get(province_name_key(model.map, army.province)),
                                    ),
                                    ("regiments", &army.regiments.len()),
                                    ("soldiers", &soldiers),
                                    ("rank", &army.general_rank),
                                ],
                            ),
                        );
                    }
                });

                ui.separator();
                widgets::group(ui, "technologies", |ui| {
                    widgets::label(
                        ui,
                        "title",
                        Some("il.campaign.overview.technologies"),
                        RichText::new(l.fmt(
                            "il.campaign.overview.technologies",
                            &[("n", &own.known.len())],
                        ))
                        .strong(),
                    );
                    for tech in &own.known {
                        let key = regs
                            .technologies
                            .lookup(tech)
                            .map_or("il.campaign.unknown", |h| {
                                regs.technologies.get(h).name_key.as_str()
                            });
                        widgets::label_key(ui, l, tech.as_str(), key);
                    }
                });
            });
        close_row(ui, l, &mut action);
    });
    action
}

/// What of the player's is left undone as the turn stands, each with the
/// screen that deals with it: no research chosen, proposals unanswered
/// (decision of 2026-12-18). The end-turn panel lists them; none stops
/// the turn from ending.
pub fn idle_notes(
    model: &CampaignModel<'_>,
) -> Vec<(&'static str, &'static str, usize, CampaignScreen)> {
    let view = model.view;
    let (Some(me), Some(own)) = (view.viewer, own_faction(view)) else {
        return Vec::new();
    };
    let mut notes = Vec::new();
    if own.research.is_none() && !own.researchable.is_empty() {
        notes.push((
            "research",
            "il.campaign.idle.research",
            1,
            CampaignScreen::Research,
        ));
    }
    let unanswered = view
        .proposals
        .iter()
        .filter(|p| p.to == me)
        .filter(|p| {
            !own.ordered.iter().any(|o| {
                o.target == p.from
                    && matches!(o.action, DiplomacyAction::Accept | DiplomacyAction::Decline)
            })
        })
        .count();
    if unanswered > 0 {
        notes.push((
            "proposals",
            "il.campaign.idle.proposals",
            unanswered,
            CampaignScreen::Diplomacy,
        ));
    }
    notes
}
