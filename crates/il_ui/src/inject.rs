//! Input that did not come from a window (T4-031, Agent Interface Spec
//! §7.2): what an application script's steps turn into.
//!
//! One [`Injected`] event goes both ways a window's event goes: into the
//! UI's input, and into [`InputState`] through the typed entry points
//! `on_window_event` dispatches to, with the same rule for which of the
//! two a press belongs to. The UI is asked whether it wants the pointer or
//! the keyboard at the moment the event arrives, exactly as egui-winit
//! asks for a window's event, so a click on a panel does not reach the
//! battle under it and a click on the ground does.

use egui_winit::winit::keyboard::KeyCode;
use glam::Vec2;

use crate::bindings::{Button, Mods};
use crate::context::UiContext;
use crate::input::InputState;

/// One event of a mouse or a keyboard.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Injected {
    /// The pointer moves to a point, in pixels from the frame's top left.
    Move(Vec2),
    /// A mouse button goes down or comes up where the pointer is.
    Button { button: Button, pressed: bool },
    /// A key goes down or comes up.
    Key { code: KeyCode, pressed: bool },
    /// The modifier keys held from now on.
    Mods(Mods),
    /// The wheel turns by this many lines, away from the player positive.
    Wheel(f32),
}

fn egui_mods(mods: Mods) -> egui::Modifiers {
    egui::Modifiers {
        alt: mods.alt,
        ctrl: mods.ctrl,
        shift: mods.shift,
        mac_cmd: false,
        command: mods.ctrl,
    }
}

/// Delivers `event` to the UI and to the game's input. Returns whether the
/// UI consumed it (a press over a panel, a key while a text field has the
/// focus): the game's input then skipped a press, and only a press, so no
/// button sticks when a panel takes the pointer in the middle of a
/// gesture.
pub fn inject(ui: &mut UiContext, input: &mut InputState, event: Injected) -> bool {
    let scale = ui.ctx().pixels_per_point().max(0.1);
    match event {
        Injected::Move(to) => {
            let consumed = ui.using_pointer();
            ui.inject(egui::Event::PointerMoved(egui::pos2(
                to.x / scale,
                to.y / scale,
            )));
            input.cursor_moved(to);
            consumed
        }
        Injected::Button { button, pressed } => {
            let consumed = ui.wants_pointer();
            let at = input.cursor().unwrap_or(Vec2::ZERO);
            ui.inject(egui::Event::PointerButton {
                pos: egui::pos2(at.x / scale, at.y / scale),
                button: match button {
                    Button::Left => egui::PointerButton::Primary,
                    Button::Right => egui::PointerButton::Secondary,
                    Button::Middle => egui::PointerButton::Middle,
                },
                pressed,
                modifiers: egui_mods(input.mods()),
            });
            if !(pressed && consumed) {
                input.button(button, pressed);
            }
            consumed
        }
        Injected::Key { code, pressed } => {
            // The key reaches the game's bindings; a text field takes its
            // characters from a value set on it, not from keys.
            let consumed = ui.wants_keyboard();
            if !(pressed && consumed) {
                input.key(code, pressed, false);
            }
            consumed
        }
        Injected::Mods(mods) => {
            ui.inject(egui::Event::ModifiersChanged(egui_mods(mods)));
            input.set_modifiers(mods);
            false
        }
        Injected::Wheel(lines) => {
            let consumed = ui.wants_pointer();
            ui.inject(egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: egui::vec2(0.0, lines),
                phase: egui::TouchPhase::Move,
                modifiers: egui_mods(input.mods()),
            });
            if !consumed {
                input.wheel(lines);
            }
            consumed
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bindings::{Action, Bindings};
    use crate::input::Gesture;
    use crate::widgets;

    /// A panel in the top left corner with one button; the rest of the
    /// frame is ground.
    fn frame(ui: &mut UiContext, clicks: &mut u32) {
        ui.run(None, |ctx| {
            widgets::window(
                ctx,
                "panel",
                None,
                |w| w.fixed_pos(egui::pos2(10.0, 10.0)),
                |ui| {
                    if widgets::button(ui, "go", None, "Go").clicked() {
                        *clicks += 1;
                    }
                },
            );
        })
        .textures_delta
        .clear();
    }

    fn click(
        ui: &mut UiContext,
        input: &mut InputState,
        at: Vec2,
        clicks: &mut u32,
    ) -> Vec<Gesture> {
        let mut gestures = Vec::new();
        for event in [
            Some(Injected::Move(at)),
            Some(Injected::Button {
                button: Button::Left,
                pressed: true,
            }),
            Some(Injected::Button {
                button: Button::Left,
                pressed: false,
            }),
            None,
        ] {
            input.begin_frame(0.0);
            if let Some(event) = event {
                inject(ui, input, event);
            }
            frame(ui, clicks);
            gestures.extend_from_slice(input.gestures());
            input.end_frame();
        }
        gestures
    }

    #[test]
    fn a_click_on_a_panel_is_the_panels_and_one_on_the_ground_is_the_games() {
        let mut ui = UiContext::headless((800, 600), 1.0);
        let mut input = InputState::new();
        let mut clicks = 0;
        frame(&mut ui, &mut clicks);
        frame(&mut ui, &mut clicks);
        let button = ui
            .widgets()
            .iter()
            .find(|w| w.id == "panel.go")
            .expect("the button was recorded")
            .rect
            .center();

        // On the button: the panel's click, no gesture for the game.
        let gestures = click(
            &mut ui,
            &mut input,
            Vec2::new(button.x, button.y),
            &mut clicks,
        );
        assert_eq!(clicks, 1);
        assert!(gestures.is_empty(), "{gestures:?}");

        // On the ground: the game's click, and the button is not pressed.
        let gestures = click(&mut ui, &mut input, Vec2::new(600.0, 400.0), &mut clicks);
        assert_eq!(clicks, 1);
        assert!(
            matches!(gestures[..], [Gesture::Click { button: Button::Left, pos, double: false, .. }] if pos == Vec2::new(600.0, 400.0)),
            "{gestures:?}"
        );
    }

    #[test]
    fn a_scaled_frame_takes_pixels_and_gives_the_ui_points() {
        let mut ui = UiContext::headless((1600, 1200), 2.0);
        let mut input = InputState::new();
        let mut clicks = 0;
        frame(&mut ui, &mut clicks);
        frame(&mut ui, &mut clicks);
        assert_eq!(ui.ctx().pixels_per_point(), 2.0);
        let button = ui
            .widgets()
            .iter()
            .find(|w| w.id == "panel.go")
            .unwrap()
            .rect
            .center();
        // The record is in points; the pointer is in pixels.
        click(
            &mut ui,
            &mut input,
            Vec2::new(button.x * 2.0, button.y * 2.0),
            &mut clicks,
        );
        assert_eq!(clicks, 1);
    }

    #[test]
    fn a_key_and_the_wheel_reach_the_bindings() {
        let regs_bindings = il_data::InputBindings::default();
        let (bindings, _) = Bindings::from_content(&regs_bindings);
        let mut ui = UiContext::headless((800, 600), 1.0);
        let mut input = InputState::new();
        let mut clicks = 0;
        frame(&mut ui, &mut clicks);
        input.begin_frame(0.0);
        inject(
            &mut ui,
            &mut input,
            Injected::Key {
                code: KeyCode::KeyP,
                pressed: true,
            },
        );
        assert_eq!(input.key_presses().len(), 1);
        inject(&mut ui, &mut input, Injected::Move(Vec2::new(600.0, 400.0)));
        inject(&mut ui, &mut input, Injected::Wheel(2.0));
        inject(&mut ui, &mut input, Injected::Mods(Mods::SHIFT));
        assert_eq!(input.mods(), Mods::SHIFT);
        // No binding is needed to see the state took them; one that is
        // bound answers through the same calls the window's events use.
        let _ = input.pressed(&bindings, Action::Pause);
        input.end_frame();
    }
}
