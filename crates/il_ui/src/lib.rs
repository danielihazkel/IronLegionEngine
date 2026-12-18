//! Iron Legion UI (`il_ui`, TDD §11, REQ-TECH-004).
//!
//! egui context and event plumbing plus the profiler overlay (T1-060);
//! bindings, input state, selection and hit testing (T1-061); orders and
//! the drag-formation gesture (T1-062); the main menu, battle HUD and event
//! panel (T1-070). The UI only ever reads the
//! sim through `BattleFrame` (T3-032) and emits Commands (SAD §5.2); it never sees the
//! renderer, so hit testing takes a projection closure from the app.

pub mod bindings;
pub mod campaign;
pub mod campaign_affairs;
pub mod campaign_map;
pub mod campaign_report;
pub mod campaign_screens;
pub mod cards;
pub mod casualties;
pub mod command_card;
pub mod context;
pub mod custom_battle;
pub mod icons;
pub mod inject;
pub mod input;
pub mod load_screen;
pub mod minimap;
pub mod orders;
pub mod overlay;
pub mod panels;
pub mod pause_menu;
pub mod pick;
pub mod profiler;
pub mod result;
pub mod selection;
pub mod settings;
pub mod widgets;

pub use bindings::{
    Action, BindingError, Bindings, Button, Chord, Mods, Trigger, key_code_name, parse_chord,
};
pub use campaign::{
    CampaignAction, CampaignModel, LogArg, LogLine, army_panel, campaign_ai_overlay,
    campaign_top_bar, end_turn_panel, province_panel, turn_log,
};
pub use campaign_affairs::{
    AffairsState, CampaignScreen, diplomacy_action_key, diplomacy_screen, idle_notes,
    overview_screen, research_screen,
};
pub use campaign_map::{MapLabel, map_labels, march_label, province_labels};
pub use campaign_report::{
    LoadingModel, ReportGroup, TurnReport, loading_screen, proposals_to, report_is_due, turn_report,
};
pub use campaign_screens::{
    BattleChoice, BattleChoiceModel, CampaignChoice, DefeatModel, EndAction, NewCampaignAction,
    NewCampaignCatalog, NewCampaignState, SimulatingModel, VictoryModel, battle_choice,
    defeat_screen, new_campaign_screen, simulating, victory_screen, weather_key,
};
pub use cards::{
    CARD_ICON_SIZE, CardAction, CardStripModel, RegimentCard, card_strip, morale_colour,
};
pub use casualties::{SideTally, casualties_line};
pub use command_card::{
    AbilitySlot, CommandAction, CommandCardModel, command_card, selection_grid,
};
pub use context::{UiContext, UiOutput};
pub use custom_battle::{
    BuildError, BuilderAction, BuilderCatalog, BuilderState, Controller, FactionChoice, GroupDraft,
    MapChoice, RowDraft, SideDraft, UnitChoice, custom_battle,
};
pub use egui;
pub use icons::{CardIcon, IconCache, IconImage};
pub use inject::{Injected, inject};
pub use input::{Drag, Gesture, InputState, gesture_matches};
pub use load_screen::{
    LoadAction, SaveDialogAction, SaveDialogModel, SaveDialogState, SaveEntry, load_screen,
    save_dialog,
};
pub use minimap::{MapScale, MiniBlock, Minimap, MinimapAction, MinimapInput, render_fog};
pub use orders::{
    DragFormation, OrderContext, UiIntent, battle_line_template, commands_for, drag_formation,
    preset_deploy_commands, selection_centroid,
};
pub use overlay::{drag_formation_preview, selection_box};
pub use panels::{
    EventLine, HudAction, HudModel, MenuChoice, MenuModel, SelectedRegiment, battle_hud, clock,
    event_panel, main_menu, scenario_list,
};
pub use pause_menu::{PauseAction, PauseModel, pause_menu};
pub use pick::{
    CampaignPick, Project, own_regiments, owned, pick_army, pick_campaign, pick_enemy_regiment,
    pick_province, pick_regiment, regiments_in_box, regiments_of_type_on_screen,
};
pub use profiler::{ProfilerStats, StageStat, profiler_overlay};
pub use result::{
    ResultAction, ResultPart, ResultRow, ResultScreenModel, ResultSide, result_screen,
};
pub use selection::{GROUPS, Selection};
pub use settings::{
    BindingRow, Capture, DETAIL_RANGE, SettingsAction, SettingsDraft, SettingsState, Tab,
    settings_screen,
};
