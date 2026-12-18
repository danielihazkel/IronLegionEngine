//! The one place a widget is drawn (T4-031, Agent Interface Spec §7.2,
//! REQ-AGT-021).
//!
//! Every panel draws through these wrappers and never calls the UI library
//! for a widget itself (`tests/tests/widget_wrappers.rs` holds that). A
//! wrapper draws the widget and records it: its id, its kind, the locale
//! key of its label, the text shown, where it is, whether it takes input
//! and what it holds. The record of a frame is what an application script
//! clicks by name and what the `tree` step writes.
//!
//! **Ids** are dotted paths that do not change with the language, the UI
//! scale or the layout. A wrapper takes the last part; the path before it
//! is the panel the widget is drawn in ([`window`]) and any [`group`]
//! around it (a row index, a content id), so `window(ctx, "menu", ..)`
//! holding `button(ui, "exit", ..)` records `menu.exit`.
//!
//! **Setting a value.** [`request_set`] leaves a value for a widget by id;
//! the wrapper that draws it in the next frame takes it (a slider, a drag
//! value, a text field, a choice, a checkbox) and reports the change as if
//! the player had made it.

use std::ops::RangeInclusive;
use std::sync::{Arc, Mutex};

use egui::emath::Numeric;
use egui::{Color32, Context, Id, LayerId, Rect, Response, RichText, Sense, Ui, Vec2, WidgetText};
use il_data::Locale;

/// What a widget is (`widget-tree.schema.json`, `kind`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A window or a group that holds others.
    Panel,
    Button,
    Label,
    Checkbox,
    Slider,
    /// A text field.
    Text,
    /// A drop-down choice.
    Choice,
    /// One entry of a choice, a tab, a toggle among several.
    ListItem,
    Image,
    Minimap,
    /// A progress or strength bar.
    Bar,
}

impl Kind {
    /// The name the widget tree writes.
    pub fn name(self) -> &'static str {
        match self {
            Self::Panel => "panel",
            Self::Button => "button",
            Self::Label => "label",
            Self::Checkbox => "checkbox",
            Self::Slider => "slider",
            Self::Text => "text",
            Self::Choice => "choice",
            Self::ListItem => "list_item",
            Self::Image => "image",
            Self::Minimap => "minimap",
            Self::Bar => "bar",
        }
    }
}

/// What a widget holds.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    None,
    Bool(bool),
    Number(f64),
    Text(String),
}

/// One widget of one frame, as drawn.
#[derive(Clone, Debug)]
pub struct WidgetRecord {
    pub id: String,
    pub kind: Kind,
    /// The locale key of the label; `None` for a widget that shows data.
    pub key: Option<String>,
    pub text: Option<String>,
    /// In points, the UI library's unit: pixels are this times the
    /// frame's pixels per point.
    pub rect: Rect,
    pub enabled: bool,
    pub value: Value,
    /// The id of the panel that holds it.
    pub parent: Option<String>,
    /// The layer it was drawn in, for "is something drawn over it".
    pub layer: LayerId,
    /// False for a widget scrolled or clipped out of sight.
    pub visible: bool,
    /// The part of `rect` in sight: where a pointer can reach it.
    pub clip: Rect,
}

#[derive(Default)]
struct Recorder {
    records: Vec<WidgetRecord>,
    /// The id path of the panel and groups being drawn.
    path: Vec<String>,
    /// The ids of the panels being drawn, innermost last.
    panels: Vec<String>,
    /// Values asked for by [`request_set`], taken by the widget's wrapper.
    sets: Vec<(String, Value)>,
    /// The widget [`request_show`] wants scrolled into sight.
    show: Option<String>,
    /// A panel of the frame was only being measured (the UI library lays a
    /// new window out in a first, unseen pass): what it recorded is not
    /// yet what a player sees.
    sizing: bool,
}

type Shared = Arc<Mutex<Recorder>>;

fn shared(ctx: &Context) -> Shared {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Shared>(Id::NULL).clone())
}

fn with<R>(ctx: &Context, f: impl FnOnce(&mut Recorder) -> R) -> R {
    let shared = shared(ctx);
    let mut recorder = shared.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut recorder)
}

/// Starts a frame's record. [`UiContext::run`](crate::UiContext::run)
/// calls it before the panels are drawn.
pub fn begin(ctx: &Context) {
    with(ctx, |r| {
        r.records.clear();
        r.path.clear();
        r.panels.clear();
        r.sizing = false;
    });
}

/// The frame's widgets in draw order. A value asked for and taken by no
/// widget of the frame is dropped here: its widget was not drawn.
pub fn take(ctx: &Context) -> Vec<WidgetRecord> {
    with(ctx, |r| {
        r.sets.clear();
        r.show = None;
        std::mem::take(&mut r.records)
    })
}

/// Whether a panel of the frame being recorded (or just recorded) was only
/// being measured: its widgets are listed, but not yet where and how a
/// player sees them. The next frame draws it.
pub fn laying_out(ctx: &Context) -> bool {
    with(ctx, |r| r.sizing)
}

/// Leaves `value` for the widget `id`; the wrapper that draws it in the
/// next frame takes it.
pub fn request_set(ctx: &Context, id: &str, value: Value) {
    with(ctx, |r| {
        r.sets.retain(|(known, _)| known != id);
        r.sets.push((id.to_string(), value));
    });
}

/// Asks for the widget `id` to be scrolled into sight: the list that holds
/// it scrolls when the next frame draws it, as a wheel would have.
pub fn request_show(ctx: &Context, id: &str) {
    with(ctx, |r| r.show = Some(id.to_string()));
}

fn full_id(recorder: &Recorder, id: &str) -> String {
    if recorder.path.is_empty() {
        id.to_string()
    } else {
        format!("{}.{id}", recorder.path.join("."))
    }
}

/// The widget's full id and the value left for it, if any.
fn enter(ctx: &Context, id: &str) -> (String, Option<Value>) {
    with(ctx, |r| {
        let full = full_id(r, id);
        let pending = r
            .sets
            .iter()
            .position(|(known, _)| *known == full)
            .map(|at| r.sets.remove(at).1);
        (full, pending)
    })
}

struct Drawn<'a> {
    id: String,
    kind: Kind,
    key: Option<&'a str>,
    text: Option<String>,
    value: Value,
}

fn note(ui: &Ui, response: &Response, drawn: Drawn<'_>) {
    let visible = ui.is_rect_visible(response.rect);
    let clip = ui.clip_rect().intersect(response.rect);
    let record = WidgetRecord {
        clip,
        id: drawn.id,
        kind: drawn.kind,
        key: drawn.key.map(str::to_string),
        text: drawn.text,
        rect: response.rect,
        enabled: response.enabled(),
        value: drawn.value,
        parent: None,
        layer: response.layer_id,
        visible,
    };
    let sizing = ui.is_sizing_pass();
    let wanted = with(ui.ctx(), |r| {
        r.sizing |= sizing;
        let wanted = r.show.as_deref() == Some(record.id.as_str());
        if wanted {
            r.show = None;
        }
        r.records.push(WidgetRecord {
            parent: r.panels.last().cloned(),
            ..record
        });
        wanted
    });
    if wanted {
        response.scroll_to_me(Some(egui::Align::Center));
    }
}

fn shown(text: &WidgetText) -> Option<String> {
    let text = text.text();
    (!text.is_empty()).then(|| text.to_string())
}

/// A window: the panel that holds what `add` draws. `title` is the locale
/// key and the text of a title shown in the window's bar, `None` for a
/// window without one. `style` sets the window up (anchor, size, whether
/// it can be resized).
pub fn window<R>(
    ctx: &Context,
    id: &str,
    title: Option<(&str, &str)>,
    style: impl FnOnce(egui::Window<'_>) -> egui::Window<'_>,
    add: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let (full, at) = with(ctx, |r| {
        let full = full_id(r, id);
        let at = r.records.len();
        // The panel comes before what it holds; its rectangle is known
        // only once the window was laid out.
        r.records.push(WidgetRecord {
            id: full.clone(),
            kind: Kind::Panel,
            key: title.map(|(key, _)| key.to_string()),
            text: title.map(|(_, text)| text.to_string()),
            rect: Rect::NOTHING,
            enabled: true,
            value: Value::None,
            parent: r.panels.last().cloned(),
            layer: LayerId::background(),
            visible: false,
            clip: Rect::NOTHING,
        });
        r.path.push(id.to_string());
        r.panels.push(full.clone());
        (full, at)
    });
    let base = match title {
        Some((_, text)) => egui::Window::new(text.to_string()),
        None => egui::Window::new(full.as_str()).title_bar(false),
    };
    let out = style(base.id(Id::new(("il_window", &full)))).show(ctx, add);
    with(ctx, |r| {
        r.path.pop();
        r.panels.pop();
        match &out {
            Some(inner) => {
                let record = &mut r.records[at];
                record.rect = inner.response.rect;
                record.clip = inner.response.rect;
                record.layer = inner.response.layer_id;
                record.visible = true;
            }
            // A window that was not drawn holds nothing.
            None => r.records.truncate(at),
        }
    });
    out.and_then(|inner| inner.inner)
}

/// A part of the id path with no widget of its own: a row index, a content
/// id, a section of a panel. It lays nothing out.
pub fn group<R>(ui: &mut Ui, id: impl std::fmt::Display, add: impl FnOnce(&mut Ui) -> R) -> R {
    with(ui.ctx(), |r| r.path.push(id.to_string()));
    let out = add(ui);
    with(ui.ctx(), |r| {
        r.path.pop();
    });
    out
}

/// How a button is drawn.
#[derive(Clone, Copy, Debug)]
pub struct ButtonStyle {
    pub small: bool,
    pub enabled: bool,
    pub fill: Option<Color32>,
}

impl Default for ButtonStyle {
    fn default() -> Self {
        Self {
            small: false,
            enabled: true,
            fill: None,
        }
    }
}

/// A button drawn as `style` says. `key` is the locale key of `text`.
pub fn button_styled(
    ui: &mut Ui,
    id: &str,
    key: Option<&str>,
    text: impl Into<WidgetText>,
    style: ButtonStyle,
) -> Response {
    let (id, _) = enter(ui.ctx(), id);
    let text = text.into();
    let shown = shown(&text);
    let mut button = egui::Button::new(text);
    if style.small {
        button = button.small();
    }
    if let Some(fill) = style.fill {
        button = button.fill(fill);
    }
    let response = ui.add_enabled(style.enabled, button);
    note(
        ui,
        &response,
        Drawn {
            id,
            kind: Kind::Button,
            key,
            text: shown,
            value: Value::None,
        },
    );
    response
}

pub fn button(ui: &mut Ui, id: &str, key: Option<&str>, text: impl Into<WidgetText>) -> Response {
    button_styled(ui, id, key, text, ButtonStyle::default())
}

pub fn small_button(
    ui: &mut Ui,
    id: &str,
    key: Option<&str>,
    text: impl Into<WidgetText>,
) -> Response {
    button_styled(
        ui,
        id,
        key,
        text,
        ButtonStyle {
            small: true,
            ..ButtonStyle::default()
        },
    )
}

/// A line of text. Style it through the text (`RichText::strong`,
/// `heading`, `weak`, `monospace`, `color`).
pub fn label(ui: &mut Ui, id: &str, key: Option<&str>, text: impl Into<WidgetText>) -> Response {
    let (id, _) = enter(ui.ctx(), id);
    let text = text.into();
    let shown = shown(&text);
    let response = ui.label(text);
    note(
        ui,
        &response,
        Drawn {
            id,
            kind: Kind::Label,
            key,
            text: shown,
            value: Value::None,
        },
    );
    response
}

/// A line of text standing on the map at a point of the frame (T5-050: a
/// province's name), its top centre at `at`, on a dark plate so that it
/// reads on any ground. It is drawn on the background layer and senses
/// nothing: the pointer passes through it.
pub fn map_label(ctx: &Context, id: &str, key: &str, text: &str, at: egui::Pos2) -> Response {
    egui::Area::new(Id::new(("map_label", id)))
        .order(egui::Order::Background)
        .pivot(egui::Align2::CENTER_TOP)
        .fixed_pos(at)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(Color32::from_black_alpha(150))
                .corner_radius(3)
                .inner_margin(egui::Margin::symmetric(4, 1))
                .show(ui, |ui| {
                    label(
                        ui,
                        id,
                        Some(key),
                        RichText::new(text).small().strong().color(Color32::WHITE),
                    )
                })
                .inner
        })
        .inner
}

/// A label that shows the string of `key`, and nothing else.
pub fn label_key(ui: &mut Ui, locale: &Locale, id: &str, key: &str) -> Response {
    label(ui, id, Some(key), locale.get(key))
}

/// A heading that shows the string of `key`.
pub fn heading_key(ui: &mut Ui, locale: &Locale, id: &str, key: &str) -> Response {
    label(ui, id, Some(key), RichText::new(locale.get(key)).heading())
}

/// A bold label that shows the string of `key`.
pub fn strong_key(ui: &mut Ui, locale: &Locale, id: &str, key: &str) -> Response {
    label(ui, id, Some(key), RichText::new(locale.get(key)).strong())
}

/// A faint label that shows the string of `key`: a hint, a note.
pub fn weak_key(ui: &mut Ui, locale: &Locale, id: &str, key: &str) -> Response {
    label(ui, id, Some(key), RichText::new(locale.get(key)).weak())
}

/// A button that shows the string of `key`.
pub fn button_key(ui: &mut Ui, locale: &Locale, id: &str, key: &str) -> Response {
    button(ui, id, Some(key), locale.get(key))
}

/// A small button that shows the string of `key`.
pub fn small_button_key(ui: &mut Ui, locale: &Locale, id: &str, key: &str) -> Response {
    small_button(ui, id, Some(key), locale.get(key))
}

/// A line of text that answers a click (a diagnostic that takes the camera
/// to its place).
pub fn clickable_label(
    ui: &mut Ui,
    id: &str,
    key: Option<&str>,
    text: impl Into<WidgetText>,
) -> Response {
    let (id, _) = enter(ui.ctx(), id);
    let text = text.into();
    let shown = shown(&text);
    // A click on it is an order, not the start of a selection of its text.
    let response = ui.add(
        egui::Label::new(text)
            .selectable(false)
            .sense(Sense::click()),
    );
    note(
        ui,
        &response,
        Drawn {
            id,
            kind: Kind::Button,
            key,
            text: shown,
            value: Value::None,
        },
    );
    response
}

/// A checkbox. The response says `changed` when the player, or a value
/// left for it, turned it.
pub fn checkbox(
    ui: &mut Ui,
    id: &str,
    key: Option<&str>,
    value: &mut bool,
    text: impl Into<WidgetText>,
) -> Response {
    let (id, pending) = enter(ui.ctx(), id);
    let text = text.into();
    let shown = shown(&text);
    let mut set = false;
    if let Some(Value::Bool(wanted)) = pending
        && *value != wanted
    {
        *value = wanted;
        set = true;
    }
    let mut response = ui.checkbox(value, text);
    if set {
        response.mark_changed();
    }
    note(
        ui,
        &response,
        Drawn {
            id,
            kind: Kind::Checkbox,
            key,
            text: shown,
            value: Value::Bool(*value),
        },
    );
    response
}

fn take_number<N: Numeric>(
    pending: Option<Value>,
    value: &mut N,
    range: Option<(f64, f64)>,
) -> bool {
    let Some(Value::Number(wanted)) = pending else {
        return false;
    };
    let wanted = match range {
        Some((lo, hi)) => wanted.clamp(lo, hi),
        None => wanted,
    };
    let wanted = N::from_f64(wanted);
    if wanted.to_f64() == value.to_f64() {
        return false;
    }
    *value = wanted;
    true
}

/// A slider over `range`. `key` is the locale key of its label, whether
/// the slider shows it itself (`style` adds the text) or a label beside
/// it does.
pub fn slider<N: Numeric>(
    ui: &mut Ui,
    id: &str,
    key: Option<&str>,
    value: &mut N,
    range: RangeInclusive<N>,
    style: impl FnOnce(egui::Slider<'_>) -> egui::Slider<'_>,
) -> Response {
    let (id, pending) = enter(ui.ctx(), id);
    let bounds = (range.start().to_f64(), range.end().to_f64());
    let set = take_number(pending, value, Some(bounds));
    let mut response = ui.add(style(egui::Slider::new(value, range)));
    if set {
        response.mark_changed();
    }
    note(
        ui,
        &response,
        Drawn {
            id,
            kind: Kind::Slider,
            key,
            text: None,
            value: Value::Number(value.to_f64()),
        },
    );
    response
}

/// A number dragged or typed. `range` bounds a value left for it; `style`
/// gives the widget the same bounds and its prefix or suffix.
pub fn drag_value<N: Numeric>(
    ui: &mut Ui,
    id: &str,
    key: Option<&str>,
    value: &mut N,
    range: Option<RangeInclusive<N>>,
    style: impl FnOnce(egui::DragValue<'_>) -> egui::DragValue<'_>,
) -> Response {
    let (id, pending) = enter(ui.ctx(), id);
    let bounds = range
        .as_ref()
        .map(|r| (r.start().to_f64(), r.end().to_f64()));
    let set = take_number(pending, value, bounds);
    let mut widget = egui::DragValue::new(value);
    if let Some(range) = range {
        widget = widget.range(range);
    }
    let mut response = ui.add(style(widget));
    if set {
        response.mark_changed();
    }
    note(
        ui,
        &response,
        Drawn {
            id,
            kind: Kind::Slider,
            key,
            text: None,
            value: Value::Number(value.to_f64()),
        },
    );
    response
}

/// A one-line text field.
pub fn text_edit(
    ui: &mut Ui,
    id: &str,
    key: Option<&str>,
    text: &mut String,
    style: impl FnOnce(egui::TextEdit<'_>) -> egui::TextEdit<'_>,
) -> Response {
    let (id, pending) = enter(ui.ctx(), id);
    let mut set = false;
    if let Some(Value::Text(wanted)) = pending
        && *text != wanted
    {
        *text = wanted;
        set = true;
    }
    let mut response = ui.add(style(egui::TextEdit::singleline(text)));
    if set {
        response.mark_changed();
    }
    note(
        ui,
        &response,
        Drawn {
            id,
            kind: Kind::Text,
            key,
            text: None,
            value: Value::Text(text.clone()),
        },
    );
    response
}

/// One of several that can be chosen: a tab, a toggle, an entry of a
/// choice. Its value is whether it is the chosen one.
pub fn selectable(
    ui: &mut Ui,
    id: &str,
    key: Option<&str>,
    selected: bool,
    text: impl Into<WidgetText>,
) -> Response {
    let (id, _) = enter(ui.ctx(), id);
    let text = text.into();
    let shown = shown(&text);
    let response = ui.selectable_label(selected, text);
    note(
        ui,
        &response,
        Drawn {
            id,
            kind: Kind::ListItem,
            key,
            text: shown,
            value: Value::Bool(selected),
        },
    );
    response
}

/// One entry of a [`choice`] or a [`menu`].
pub struct ChoiceItem {
    /// What the widget's value is while this entry is chosen: a locale key
    /// or a content id.
    pub value: String,
    pub text: String,
}

impl ChoiceItem {
    /// An entry whose value is what it shows.
    pub fn plain(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            value: text.clone(),
            text,
        }
    }
}

/// The drop-down both [`choice`] and [`menu`] are: `text` on the closed
/// box, the entries `<id>.0`, `<id>.1`… while it is open. Returns the
/// entry picked in this frame, by the player or by a value left for the
/// widget (an entry's value or text, or its index).
fn dropdown(
    ui: &mut Ui,
    id: &str,
    key: Option<&str>,
    text: &str,
    current: Option<usize>,
    items: &[ChoiceItem],
) -> Option<usize> {
    let (full, pending) = enter(ui.ctx(), id);
    let mut picked = match pending {
        Some(Value::Text(wanted)) => items
            .iter()
            .position(|item| item.value == wanted || item.text == wanted),
        Some(Value::Number(n)) if n >= 0.0 && (n as usize) < items.len() => Some(n as usize),
        _ => None,
    };
    let chosen = picked.or(current);
    let shown = match (current, chosen.and_then(|i| items.get(i))) {
        (Some(_), Some(item)) => item.text.as_str(),
        _ => text,
    };
    with(ui.ctx(), |r| r.path.push(id.to_string()));
    let inner = egui::ComboBox::from_id_salt(("il_choice", &full))
        .selected_text(shown)
        .show_ui(ui, |ui| {
            for (i, item) in items.iter().enumerate() {
                let entry = selectable(
                    ui,
                    &i.to_string(),
                    None,
                    chosen == Some(i) && current.is_some(),
                    item.text.as_str(),
                );
                if entry.clicked() {
                    picked = Some(i);
                }
            }
        });
    with(ui.ctx(), |r| {
        r.path.pop();
    });
    let value = match (current, picked.or(current).and_then(|i| items.get(i))) {
        (Some(_), Some(item)) => Value::Text(item.value.clone()),
        _ => Value::None,
    };
    note(
        ui,
        &inner.response,
        Drawn {
            id: full,
            kind: Kind::Choice,
            key,
            text: (!shown.is_empty()).then(|| shown.to_string()),
            value,
        },
    );
    picked
}

/// A drop-down over `items` with `index` the chosen one. True when the
/// player, or a value left for it (an entry's value or text, or its
/// index), chose another.
pub fn choice(
    ui: &mut Ui,
    id: &str,
    key: Option<&str>,
    index: &mut usize,
    items: &[ChoiceItem],
) -> bool {
    match dropdown(ui, id, key, "", Some(*index), items) {
        Some(picked) if picked != *index => {
            *index = picked;
            true
        }
        _ => false,
    }
}

/// A drop-down that holds nothing: `text` (of `key`) stays on the box and
/// an entry is an action. Returns the entry picked in this frame.
pub fn menu(
    ui: &mut Ui,
    id: &str,
    key: Option<&str>,
    text: &str,
    items: &[ChoiceItem],
) -> Option<usize> {
    dropdown(ui, id, key, text, None, items)
}

/// A picture. `style` sizes it.
pub fn image(
    ui: &mut Ui,
    id: &str,
    texture: egui::load::SizedTexture,
    style: impl FnOnce(egui::Image<'_>) -> egui::Image<'_>,
) -> Response {
    let (id, _) = enter(ui.ctx(), id);
    let response = ui.add(style(egui::Image::from_texture(texture)));
    note(
        ui,
        &response,
        Drawn {
            id,
            kind: Kind::Image,
            key: None,
            text: None,
            value: Value::None,
        },
    );
    response
}

/// A bar filled to `fraction`, with `text` over it.
pub fn bar(
    ui: &mut Ui,
    id: &str,
    key: Option<&str>,
    fraction: f32,
    text: impl Into<WidgetText>,
    style: impl FnOnce(egui::ProgressBar) -> egui::ProgressBar,
) -> Response {
    let (id, _) = enter(ui.ctx(), id);
    let text = text.into();
    let shown = shown(&text);
    let response = ui.add(style(egui::ProgressBar::new(fraction).text(text)));
    note(
        ui,
        &response,
        Drawn {
            id,
            kind: Kind::Bar,
            key,
            text: shown,
            value: Value::Number(f64::from(fraction)),
        },
    );
    response
}

/// An empty cell of a grid. It is no widget and is not recorded.
pub fn blank(ui: &mut Ui) {
    ui.label("");
}

/// A group in `frame` that answers a click as one button (a regiment's
/// card): `add` draws what is inside, whose ids come under this one.
pub fn card(
    ui: &mut Ui,
    id: &str,
    text: Option<&str>,
    frame: egui::Frame,
    add: impl FnOnce(&mut Ui),
) -> Response {
    let (full, at) = with(ui.ctx(), |r| {
        let full = full_id(r, id);
        let at = r.records.len();
        r.records.push(WidgetRecord {
            id: full.clone(),
            kind: Kind::Button,
            key: None,
            text: text.map(str::to_string),
            rect: Rect::NOTHING,
            enabled: true,
            value: Value::None,
            parent: r.panels.last().cloned(),
            layer: LayerId::background(),
            visible: false,
            clip: Rect::NOTHING,
        });
        r.path.push(id.to_string());
        (full, at)
    });
    let _ = full;
    let inner = frame.show(ui, add);
    let response = inner.response.interact(Sense::click());
    let visible = ui.is_rect_visible(response.rect);
    let clip = ui.clip_rect().intersect(response.rect);
    let wanted = with(ui.ctx(), |r| {
        let wanted = r.show.as_deref() == Some(r.records[at].id.as_str());
        if wanted {
            r.show = None;
        }
        wanted
    });
    if wanted {
        response.scroll_to_me(Some(egui::Align::Center));
    }
    with(ui.ctx(), |r| {
        r.path.pop();
        let record = &mut r.records[at];
        record.rect = response.rect;
        record.clip = clip;
        record.layer = response.layer_id;
        record.enabled = response.enabled();
        record.visible = visible;
    });
    response
}

/// A rectangle of `size` the caller paints itself and that answers
/// `sense` (the minimap).
pub fn canvas(ui: &mut Ui, id: &str, kind: Kind, size: Vec2, sense: Sense) -> (Rect, Response) {
    let (id, _) = enter(ui.ctx(), id);
    let (rect, response) = ui.allocate_exact_size(size, sense);
    note(
        ui,
        &response,
        Drawn {
            id,
            kind,
            key: None,
            text: None,
            value: Value::None,
        },
    );
    (rect, response)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(
        ctx: &Context,
        events: Vec<egui::Event>,
        ui: impl FnOnce(&Context),
    ) -> Vec<WidgetRecord> {
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            events,
            ..Default::default()
        };
        ctx.begin_pass(raw);
        begin(ctx);
        ui(ctx);
        // No renderer applies the font texture here (epaint asserts otherwise).
        ctx.end_pass().textures_delta.clear();
        take(ctx)
    }

    struct Form {
        on: bool,
        number: f32,
        count: u32,
        name: String,
        pick: usize,
        clicks: u32,
    }

    fn draw(ctx: &Context, form: &mut Form) {
        let items = [
            ChoiceItem {
                value: "il.weather.clear".into(),
                text: "Clear".into(),
            },
            ChoiceItem {
                value: "il.weather.rain".into(),
                text: "Rain".into(),
            },
        ];
        window(
            ctx,
            "form",
            None,
            |w| w.fixed_pos(egui::pos2(20.0, 20.0)),
            |ui| {
                label(ui, "title", Some("t.form.title"), "A form");
                if button(ui, "go", Some("t.form.go"), "Go").clicked() {
                    form.clicks += 1;
                }
                button_styled(
                    ui,
                    "never",
                    None,
                    "Never",
                    ButtonStyle {
                        enabled: false,
                        ..ButtonStyle::default()
                    },
                );
                checkbox(ui, "on", Some("t.form.on"), &mut form.on, "On");
                slider(ui, "number", None, &mut form.number, 0.0..=10.0, |s| s);
                drag_value(ui, "count", None, &mut form.count, Some(1..=500), |d| d);
                text_edit(ui, "name", None, &mut form.name, |t| t);
                choice(ui, "weather", None, &mut form.pick, &items);
                for row in 0..2 {
                    group(ui, format!("row.{row}"), |ui| {
                        small_button(ui, "remove", None, "\u{2212}");
                    });
                }
            },
        );
    }

    fn form() -> Form {
        Form {
            on: false,
            number: 2.0,
            count: 40,
            name: String::new(),
            pick: 0,
            clicks: 0,
        }
    }

    #[test]
    fn a_frame_records_every_widget_with_its_path_kind_and_value() {
        let ctx = Context::default();
        let mut form = form();
        // The first frame sizes the window; the second is the settled one.
        frame(&ctx, Vec::new(), |ctx| draw(ctx, &mut form));
        let records = frame(&ctx, Vec::new(), |ctx| draw(ctx, &mut form));
        let ids: Vec<&str> = records.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "form",
                "form.title",
                "form.go",
                "form.never",
                "form.on",
                "form.number",
                "form.count",
                "form.name",
                "form.weather",
                "form.row.0.remove",
                "form.row.1.remove",
            ]
        );
        let by = |id: &str| records.iter().find(|r| r.id == id).unwrap();
        assert_eq!(by("form").kind, Kind::Panel);
        assert_eq!(by("form").parent, None);
        assert!(by("form").rect.contains_rect(by("form.go").rect));
        for r in &records[1..] {
            assert_eq!(r.parent.as_deref(), Some("form"), "{}", r.id);
            assert!(r.visible && r.rect.is_positive(), "{}", r.id);
        }
        assert_eq!(by("form.title").key.as_deref(), Some("t.form.title"));
        assert_eq!(by("form.title").text.as_deref(), Some("A form"));
        assert_eq!(by("form.go").kind, Kind::Button);
        assert!(by("form.go").enabled && !by("form.never").enabled);
        assert_eq!(by("form.on").value, Value::Bool(false));
        assert_eq!(by("form.number").value, Value::Number(2.0));
        assert_eq!(by("form.count").value, Value::Number(40.0));
        assert_eq!(by("form.name").value, Value::Text(String::new()));
        assert_eq!(by("form.weather").kind, Kind::Choice);
        assert_eq!(
            by("form.weather").value,
            Value::Text("il.weather.clear".into())
        );
        assert_eq!(by("form.weather").text.as_deref(), Some("Clear"));
        // The ids are unique.
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len());
    }

    #[test]
    fn a_value_left_for_a_widget_is_taken_by_it_in_the_next_frame() {
        let ctx = Context::default();
        let mut form = form();
        frame(&ctx, Vec::new(), |ctx| draw(ctx, &mut form));
        request_set(&ctx, "form.on", Value::Bool(true));
        request_set(&ctx, "form.number", Value::Number(25.0));
        request_set(&ctx, "form.count", Value::Number(120.0));
        request_set(&ctx, "form.name", Value::Text("ridge".into()));
        request_set(&ctx, "form.weather", Value::Text("il.weather.rain".into()));
        request_set(&ctx, "form.nowhere", Value::Bool(true));
        let records = frame(&ctx, Vec::new(), |ctx| draw(ctx, &mut form));
        assert!(form.on);
        assert_eq!(form.number, 10.0, "held to the slider's range");
        assert_eq!(form.count, 120);
        assert_eq!(form.name, "ridge");
        assert_eq!(form.pick, 1);
        let by = |id: &str| records.iter().find(|r| r.id == id).unwrap();
        assert_eq!(by("form.on").value, Value::Bool(true));
        assert_eq!(by("form.weather").text.as_deref(), Some("Rain"));
        // Taken once, and the one no widget took is gone.
        let mut again = self::form();
        again.pick = 0;
        frame(&ctx, Vec::new(), |ctx| draw(ctx, &mut again));
        assert_eq!(again.pick, 0);
        assert!(!again.on);
    }

    #[test]
    fn a_click_at_the_recorded_rectangle_presses_the_button() {
        let ctx = Context::default();
        let mut form = form();
        frame(&ctx, Vec::new(), |ctx| draw(ctx, &mut form));
        let records = frame(&ctx, Vec::new(), |ctx| draw(ctx, &mut form));
        let at = records
            .iter()
            .find(|r| r.id == "form.go")
            .unwrap()
            .rect
            .center();
        assert_eq!(ctx.layer_id_at(at), Some(records[2].layer));
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, vec![egui::Event::PointerMoved(at)], |ctx| {
            draw(ctx, &mut form);
        });
        frame(&ctx, vec![press(true)], |ctx| draw(ctx, &mut form));
        frame(&ctx, vec![press(false)], |ctx| draw(ctx, &mut form));
        assert_eq!(form.clicks, 1);
    }
}
