//! The turn report and the loading screen (T5-054, TDD §11, REQ-UI-004).
//!
//! The report is the one window a new turn opens with (decision of
//! 2026-12-18): what the turn before brought the player's faction, in
//! groups, with the proposals made to it answered in place. Routine news
//! stays in the turn log, and a turn that brought nothing of note shows no
//! report. The loading screen is what is drawn for the one frame before a
//! battle is built.

use std::fmt::Display;

use egui::RichText;
use il_core::FactionId;
use il_data::Locale;
use il_sim_campaign::{CampaignView, DiplomacyAction, ProposalView, Waiting};

use crate::campaign::{CampaignAction, CampaignModel, LogLine, faction_name_key};
use crate::campaign_affairs::diplomacy_action_key;
use crate::widgets::{self, ButtonStyle};

/// A group of the report, in the order they are shown.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum ReportGroup {
    /// Wars declared, treaties signed and broken, what became of the
    /// player's own proposals, a power destroyed.
    Powers,
    /// Provinces the player's faction lost or took, rebellions in its own.
    Lands,
    /// A general of the player's dead or taken, and the ransoms.
    Generals,
    /// A technology the player's faction has learned.
    Research,
}

impl ReportGroup {
    pub const ALL: [ReportGroup; 4] = [
        ReportGroup::Powers,
        ReportGroup::Lands,
        ReportGroup::Generals,
        ReportGroup::Research,
    ];

    /// The name the widget tree knows it by.
    pub const fn name(self) -> &'static str {
        match self {
            ReportGroup::Powers => "powers",
            ReportGroup::Lands => "lands",
            ReportGroup::Generals => "generals",
            ReportGroup::Research => "research",
        }
    }

    pub const fn title_key(self) -> &'static str {
        match self {
            ReportGroup::Powers => "il.campaign.report.powers",
            ReportGroup::Lands => "il.campaign.report.lands",
            ReportGroup::Generals => "il.campaign.report.generals",
            ReportGroup::Research => "il.campaign.report.research",
        }
    }
}

/// What a turn brought, as the lines the turn log also holds. The
/// proposals are not kept here: they are read from the view while the
/// report is up, so an answer given shows at once.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnReport {
    pub lines: Vec<(ReportGroup, LogLine)>,
}

impl TurnReport {
    pub fn add(&mut self, group: ReportGroup, line: LogLine) {
        self.lines.push((group, line));
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    fn of(&self, group: ReportGroup) -> impl Iterator<Item = &LogLine> {
        self.lines
            .iter()
            .filter(move |(g, _)| *g == group)
            .map(|(_, line)| line)
    }
}

/// The proposals that wait for the answer of `me`.
pub fn proposals_to(view: &CampaignView, me: FactionId) -> impl Iterator<Item = &ProposalView> {
    view.proposals.iter().filter(move |p| p.to == me)
}

/// Whether a turn's report has anything to show: a line, or a proposal to
/// answer.
pub fn report_is_due(report: &TurnReport, view: &CampaignView) -> bool {
    !report.is_empty()
        || view
            .viewer
            .is_some_and(|me| proposals_to(view, me).next().is_some())
}

/// What accepting a proposal brings, as a sentence.
fn brings_key(action: DiplomacyAction) -> &'static str {
    match action {
        DiplomacyAction::ProposePeace => "il.campaign.report.brings.peace",
        DiplomacyAction::ProposeAlliance => "il.campaign.report.brings.alliance",
        _ => "il.campaign.report.brings.trade",
    }
}

/// The report of the turn before, over the map. A proposal's **Accept**
/// and **Decline** are orders like any other: they wait for the turn's
/// end and are withdrawn until then. **Continue** closes the report.
pub fn turn_report(
    ctx: &egui::Context,
    model: &CampaignModel<'_>,
    report: &TurnReport,
    date: &str,
) -> Option<CampaignAction> {
    let l = &model.regs.locale;
    let view = model.view;
    let me = view.viewer?;
    // The report stands over the map as a dialog, so the model is busy;
    // its own buttons go by whose orders the campaign waits for.
    let orders = matches!(&view.waiting, Waiting::Orders(f) if f.contains(&me));
    let ordered = view
        .factions
        .iter()
        .find(|f| f.id == me)
        .and_then(|f| f.own.as_ref())
        .map(|own| own.ordered.as_slice())
        .unwrap_or_default();
    let mut action = None;
    widgets::window(
        ctx,
        "campaign_report",
        None,
        |w| {
            w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .default_width(520.0)
        },
        |ui| {
            ui.set_min_width(520.0);
            widgets::label(
                ui,
                "title",
                Some("il.campaign.report.title"),
                RichText::new(l.fmt("il.campaign.report.title", &[("date", &date)])).heading(),
            );
            egui::ScrollArea::vertical()
                .max_height(420.0)
                .show(ui, |ui| {
                    let mut first = true;
                    let mut heading = |ui: &mut egui::Ui, id: &str, key: &str| {
                        if !std::mem::take(&mut first) {
                            ui.separator();
                        }
                        widgets::strong_key(ui, l, id, key);
                    };

                    // The proposals, answered here.
                    let mut any = false;
                    widgets::group(ui, "proposals", |ui| {
                        for proposal in proposals_to(view, me) {
                            if !std::mem::replace(&mut any, true) {
                                heading(ui, "title", "il.campaign.report.proposals");
                            }
                            let from = view.factions.iter().find(|f| f.id == proposal.from);
                            let Some(from) = from else { continue };
                            let name = l.get(faction_name_key(view, model.regs, from.id));
                            let what = l.get(diplomacy_action_key(proposal.action));
                            widgets::group(ui, &from.content, |ui| {
                                let key = match proposal.gold {
                                    0 => "il.campaign.report.proposal",
                                    g if g > 0 => "il.campaign.report.proposal_pays",
                                    _ => "il.campaign.report.proposal_asks",
                                };
                                widgets::label(
                                    ui,
                                    "offer",
                                    Some(key),
                                    l.fmt(
                                        key,
                                        &[
                                            ("faction", &name as &dyn Display),
                                            ("action", &what),
                                            ("gold", &proposal.gold.abs()),
                                        ],
                                    ),
                                );
                                widgets::weak_key(ui, l, "brings", brings_key(proposal.action));
                                let answer = ordered.iter().find(|o| o.target == proposal.from);
                                ui.horizontal(|ui| match answer {
                                    Some(order) => {
                                        let given = l.get(diplomacy_action_key(order.action));
                                        widgets::label(
                                            ui,
                                            "answer",
                                            Some("il.campaign.report.answer"),
                                            l.fmt(
                                                "il.campaign.report.answer",
                                                &[("action", &given)],
                                            ),
                                        );
                                        if widgets::button_styled(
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
                                            action = Some(CampaignAction::Withdraw {
                                                target: proposal.from,
                                            });
                                        }
                                    }
                                    None => {
                                        for (id, key, answer) in [
                                            (
                                                "accept",
                                                "il.campaign.diplomacy.do.accept",
                                                DiplomacyAction::Accept,
                                            ),
                                            (
                                                "decline",
                                                "il.campaign.diplomacy.do.decline",
                                                DiplomacyAction::Decline,
                                            ),
                                        ] {
                                            if widgets::button_styled(
                                                ui,
                                                id,
                                                Some(key),
                                                l.get(key),
                                                ButtonStyle {
                                                    enabled: orders,
                                                    ..ButtonStyle::default()
                                                },
                                            )
                                            .clicked()
                                            {
                                                action = Some(CampaignAction::Diplomacy {
                                                    target: proposal.from,
                                                    action: answer,
                                                    gold: 0,
                                                });
                                            }
                                        }
                                    }
                                });
                            });
                        }
                    });

                    // What happened, group by group.
                    for group in ReportGroup::ALL {
                        if report.of(group).next().is_none() {
                            continue;
                        }
                        widgets::group(ui, group.name(), |ui| {
                            heading(ui, "title", group.title_key());
                            for (i, line) in report.of(group).enumerate() {
                                widgets::label(ui, &i.to_string(), Some(line.key), line.render(l));
                            }
                        });
                    }
                });
            ui.add_space(8.0);
            if widgets::button_key(ui, l, "continue", "il.campaign.report.continue").clicked() {
                action = Some(CampaignAction::CloseReport);
            }
        },
    );
    action
}

/// What the loading screen names: a battle about to be fought, or a save
/// about to be opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadingModel {
    /// A battle of the campaign: the province's name key and the two
    /// factions' name keys, the attacker first.
    Battle {
        province: String,
        attacker: String,
        defender: String,
    },
    /// A save that holds a battle, by the line the load list shows for it.
    Save { summary: String },
}

/// The screen drawn for the one frame before a battle is built (decision
/// of 2026-12-18): what is coming, and nothing to click.
pub fn loading_screen(ctx: &egui::Context, model: &LoadingModel, l: &Locale) {
    widgets::window(
        ctx,
        "loading",
        None,
        |w| {
            w.anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .collapsible(false)
                .resizable(false)
                .default_width(380.0)
        },
        |ui| {
            ui.set_min_width(380.0);
            match model {
                LoadingModel::Battle {
                    province,
                    attacker,
                    defender,
                } => {
                    widgets::label(
                        ui,
                        "title",
                        Some("il.loading.battle"),
                        RichText::new(l.fmt(
                            "il.loading.battle",
                            &[("province", &l.get(province) as &dyn Display)],
                        ))
                        .heading(),
                    );
                    widgets::label(
                        ui,
                        "sides",
                        Some("il.loading.sides"),
                        l.fmt(
                            "il.loading.sides",
                            &[
                                ("attacker", &l.get(attacker) as &dyn Display),
                                ("defender", &l.get(defender)),
                            ],
                        ),
                    );
                }
                LoadingModel::Save { summary } => {
                    widgets::label(
                        ui,
                        "title",
                        Some("il.loading.save"),
                        RichText::new(l.get("il.loading.save")).heading(),
                    );
                    // The save's own line, written when it was saved.
                    widgets::label(ui, "summary", None, summary.as_str());
                }
            }
            widgets::weak_key(ui, l, "note", "il.loading.note");
        },
    );
}
