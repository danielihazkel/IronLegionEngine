//! egui context and input plumbing (T1-060, REQ-TECH-004): from a window's
//! events, or with no window at all (T4-031), where the input is injected
//! by an application script and the frame has a fixed size and scale.

use egui_winit::winit::event::WindowEvent;
use egui_winit::winit::window::Window;

use crate::widgets::{self, WidgetRecord};

/// Tessellated egui output for one frame; the renderer paints it after the
/// world (owned data, no borrows into the context).
pub struct UiOutput {
    pub textures_delta: egui::TexturesDelta,
    pub primitives: Vec<egui::ClippedPrimitive>,
    pub pixels_per_point: f32,
}

/// Where the context's input comes from.
enum Platform {
    /// A window: egui-winit translates its events.
    Window(Box<egui_winit::State>),
    /// No window (T4-031): a frame of `size` pixels at `scale` pixels per
    /// point, the events those injected since the last frame, the time
    /// the one given.
    Headless {
        size: (u32, u32),
        scale: f32,
        events: Vec<egui::Event>,
        time: f64,
    },
}

/// Owns the egui `Context` and its input, and keeps the record of the
/// widgets the last frame drew (`il_ui::widgets`).
pub struct UiContext {
    ctx: egui::Context,
    platform: Platform,
    widgets: Vec<WidgetRecord>,
    /// The last frame measured a panel it did not yet show.
    laying_out: bool,
}

impl UiContext {
    pub fn new(window: &Window) -> Self {
        let ctx = egui::Context::default();
        let state = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            window,
            Some(window.scale_factor() as f32),
            window.theme(),
            None,
        );
        Self {
            ctx,
            platform: Platform::Window(Box::new(state)),
            widgets: Vec::new(),
            laying_out: false,
        }
    }

    /// A context with no window (T4-031): frames of `size` pixels at
    /// `scale` pixels per point. Input comes from [`inject`](Self::inject)
    /// and time from [`set_time`](Self::set_time), so two runs given the
    /// same of both draw the same frames.
    pub fn headless(size: (u32, u32), scale: f32) -> Self {
        let ctx = egui::Context::default();
        // Nothing fades or slides: a frame shows what is there, and a
        // picture of it does not depend on when it was taken.
        ctx.global_style_mut(|style| {
            style.animation_time = 0.0;
            style.scroll_animation = egui::style::ScrollAnimation::none();
        });
        Self {
            ctx,
            platform: Platform::Headless {
                size,
                scale: scale.max(0.1),
                events: Vec::new(),
                time: 0.0,
            },
            widgets: Vec::new(),
            laying_out: false,
        }
    }

    pub fn is_headless(&self) -> bool {
        matches!(self.platform, Platform::Headless { .. })
    }

    pub fn ctx(&self) -> &egui::Context {
        &self.ctx
    }

    /// The platform's pixels per point before the UI's own zoom: the
    /// window's scale factor, or the headless frame's scale.
    pub fn native_scale(&self, window: Option<&Window>) -> f32 {
        match &self.platform {
            Platform::Window(_) => window.map_or(1.0, |w| w.scale_factor() as f32),
            Platform::Headless { scale, .. } => *scale,
        }
    }

    /// Feeds a window event to egui. Returns `true` when egui consumed it
    /// (pointer over a panel, text field focused), so game input skips it.
    /// For a button and the wheel the verdict is
    /// [`wants_pointer`](Self::wants_pointer), not egui-winit's, which
    /// calls the whole frame the UI's (see there).
    pub fn on_window_event(&mut self, window: &Window, event: &WindowEvent) -> bool {
        let consumed = match &mut self.platform {
            Platform::Window(state) => state.on_window_event(window, event).consumed,
            Platform::Headless { .. } => false,
        };
        match event {
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } => self.wants_pointer(),
            _ => consumed,
        }
    }

    /// Puts an event into the next frame's input, as if the platform had
    /// sent it. With a window it joins the window's own events.
    pub fn inject(&mut self, event: egui::Event) {
        match &mut self.platform {
            Platform::Window(state) => state.egui_input_mut().events.push(event),
            Platform::Headless { events, .. } => events.push(event),
        }
    }

    /// The time of the next headless frame, in seconds from the start.
    pub fn set_time(&mut self, seconds: f64) {
        if let Platform::Headless { time, .. } = &mut self.platform {
            *time = seconds;
        }
    }

    /// The size of the headless frame in pixels.
    pub fn set_size(&mut self, pixels: (u32, u32)) {
        if let Platform::Headless { size, .. } = &mut self.platform {
            *size = pixels;
        }
    }

    /// Runs one egui frame with `ui` building the panels, and keeps the
    /// record of what they drew ([`widgets`](Self::widgets)). `window` is
    /// the window of a context made with [`new`](Self::new); a headless
    /// context takes none.
    pub fn run(&mut self, window: Option<&Window>, ui: impl FnOnce(&egui::Context)) -> UiOutput {
        let raw = match (&mut self.platform, window) {
            (Platform::Window(state), Some(window)) => state.take_egui_input(window),
            (Platform::Window(_), None) => egui::RawInput::default(),
            (
                Platform::Headless {
                    size,
                    scale,
                    events,
                    time,
                },
                _,
            ) => {
                // Points are pixels over the platform's scale times the
                // UI's own zoom, as egui-winit counts them for a window.
                let per_point = *scale * self.ctx.zoom_factor();
                let mut raw = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(size.0 as f32, size.1 as f32) / per_point,
                    )),
                    time: Some(*time),
                    predicted_dt: 1.0 / 60.0,
                    events: std::mem::take(events),
                    focused: true,
                    ..Default::default()
                };
                raw.viewports
                    .entry(egui::ViewportId::ROOT)
                    .or_default()
                    .native_pixels_per_point = Some(*scale);
                raw
            }
        };
        self.ctx.begin_pass(raw);
        widgets::begin(&self.ctx);
        ui(&self.ctx);
        let out = self.ctx.end_pass();
        self.laying_out = widgets::laying_out(&self.ctx);
        self.widgets = widgets::take(&self.ctx);
        if let (Platform::Window(state), Some(window)) = (&mut self.platform, window) {
            state.handle_platform_output(window, out.platform_output);
        }
        let primitives = self.ctx.tessellate(out.shapes, out.pixels_per_point);
        UiOutput {
            textures_delta: out.textures_delta,
            primitives,
            pixels_per_point: out.pixels_per_point,
        }
    }

    /// Whether the last frame only measured a panel it will show in the
    /// next (a window that has just opened): its record is not yet what a
    /// player sees.
    pub fn laying_out(&self) -> bool {
        self.laying_out
    }

    /// The widgets the last frame drew, in draw order.
    pub fn widgets(&self) -> &[WidgetRecord] {
        &self.widgets
    }

    /// Whether a panel is under the pointer. The frame's own background
    /// is no panel: the battle is drawn there.
    pub fn over_panel(&self) -> bool {
        self.ctx
            .input(|i| i.pointer.interact_pos())
            .and_then(|at| self.ctx.layer_id_at(at))
            .is_some_and(|layer| layer.order != egui::Order::Background)
    }

    /// Whether the UI wants the pointer: a drag began on a panel, or a
    /// panel is under the pointer and no button is down.
    ///
    /// This is egui's own rule (`egui_wants_pointer_input`) with one
    /// difference. egui 0.36.2 registers the frame's background as an
    /// area and tells a panel on it from the free ground by a rectangle
    /// only `run_ui` records; a frame run with `begin_pass` and `end_pass`,
    /// as here, has none, and egui then says the pointer is over the UI
    /// everywhere, so no press and no wheel reached the battle. No panel
    /// of the engine is drawn on the background layer, so the background
    /// is never the UI's (T4-031).
    pub fn wants_pointer(&self) -> bool {
        self.using_pointer() || (self.over_panel() && !self.ctx.input(|i| i.pointer.any_down()))
    }

    /// Whether egui is using the pointer (a drag began on a panel).
    pub fn using_pointer(&self) -> bool {
        self.ctx.egui_is_using_pointer()
    }

    /// Whether egui wants keyboard input (a text field is focused).
    pub fn wants_keyboard(&self) -> bool {
        self.ctx.egui_wants_keyboard_input()
    }
}
