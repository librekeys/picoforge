//! Modal dialog components for PIN prompts, confirmations, and status display.

use crate::ui::components::button::action_button;
use crate::ui::components::form::{Entry, pin_field};
use gpui_kit::component::{
    ActiveTheme, Disableable, IconName, Sizable, WindowExt,
    button::{Button, ButtonVariant, ButtonVariants},
    dialog::{Dialog, DialogEntrance, DialogFooter, DialogId},
    h_flex,
    input::{InputEvent, InputState},
    v_flex,
};
use gpui_kit::*;

use std::cell::Cell;
use std::time::Instant;

// adw-floating-sheet.c: unit mass, stiffness 500, damping ratio 0.62.
const DECAY_RATIO: f32 = 0.62;
const STIFFNESS: f32 = 500.;
const EPSILON: f32 = 0.01;
pub(crate) const FADE_MS: u64 = 126;

// adw-spring-animation.c truncates -ln(epsilon)/decay to whole milliseconds.
// A closing sheet instead clamps on the first millisecond within epsilon.
fn sheet_progress(seconds: f32) -> f32 {
    let decay = DECAY_RATIO * STIFFNESS.sqrt();
    if seconds >= (-EPSILON.ln() / decay * 1000.).floor() / 1000. {
        return 1.;
    }
    let frequency = (STIFFNESS - decay * decay).sqrt();
    let (sin, cos) = (frequency * seconds).sin_cos();
    1. - (-decay * seconds).exp() * (cos + decay / frequency * sin)
}

pub(crate) fn sheet_opacity(t: f32) -> f32 {
    if t >= 1. {
        1.
    } else {
        sheet_progress(t * FADE_MS as f32 / 1000.).clamp(0., 1.)
    }
}

/// Keep the kit's focus trap, dismissal, scrolling and accessibility.
/// Animate the centered frame around the editor to avoid reflow during typing.
pub(crate) fn open_modal(
    window: &mut Window,
    cx: &mut App,
    build: impl Fn(Dialog, &mut Window, &mut App) -> Dialog + 'static,
) -> DialogId {
    let opened = std::cell::OnceCell::new();
    let closing = Cell::new(None);
    window.open_dialog(cx, move |dialog, window, cx| {
        let dialog = build(dialog, window, cx);
        let mut progress = 1.;
        if !cx.reduce_motion() && !cx.theme().motion_tokens().duration_normal.is_zero() {
            let now = Instant::now();
            let opened = *opened.get_or_init(|| now);
            if !window.has_active_dialog(cx) && closing.get().is_none() {
                closing.set(Some(now));
            }
            let elapsed = (now - closing.get().unwrap_or(opened)).as_secs_f32();
            let sample = sheet_progress(elapsed);
            progress = if let Some(start) = closing.get() {
                sheet_progress((start - opened).as_secs_f32())
                    * if 1. - sample <= EPSILON {
                        0.
                    } else {
                        1. - sample
                    }
            } else {
                sample
            };
            if (closing.get().is_none() && sample != 1.)
                || (closing.get().is_some() && progress > 0.)
            {
                window.request_animation_frame();
            }
        }
        let theme = cx.theme();
        let shade = theme.overlay;
        let scale = 0.8 + 0.2 * progress;
        let width = px(448. * scale);
        let inset = ((width - px(400.)) / 2.).max(px(4.));
        dialog
            .centered()
            .entrance(DialogEntrance::Fade)
            .close_button(false)
            .w(width)
            .px(inset)
            .py(px(4. + 20. * progress))
            .gap_3()
            .rounded(px(18.))
            .border_0()
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .shadow(vec![
                BoxShadow::new(px(0.), px(0.), shade.alpha(0.03))
                    .blur_radius(px(14.))
                    .spread_radius(px(2.)),
                BoxShadow::new(px(0.), px(0.), shade.alpha(0.10))
                    .blur_radius(px(5.))
                    .spread_radius(px(2.)),
                BoxShadow::new(px(0.), px(0.), shade.alpha(0.05)).spread_radius(px(1.)),
            ])
    })
}

pub(crate) fn response_footer() -> DialogFooter {
    DialogFooter::new().w_full().flex_wrap().gap_3()
}

// Adwaita alert responses share the available width and use larger targets
// than toolbar buttons. Keep the standard GPUI action behavior and focus.
fn response_area() -> Div {
    h_flex().justify_end().w_full().flex_wrap().gap_3()
}

pub(crate) fn response_button(id: &'static str) -> Button {
    action_button(id)
        .flex_1()
        .min_w_32()
        .min_h_11()
        .px_5()
        .rounded_xl()
}

type PinPromptCallback = std::rc::Rc<dyn Fn(String, WeakEntity<PinPromptContent>, &mut App)>;
type ConfirmCallback = std::rc::Rc<dyn Fn(WeakEntity<ConfirmContent>, &mut Window, &mut App)>;
type ChangePinCallback =
    std::rc::Rc<dyn Fn(String, String, WeakEntity<ChangePinContent>, &mut App)>;
type SetPinCallback = std::rc::Rc<dyn Fn(String, WeakEntity<SetPinContent>, &mut App)>;

#[derive(Clone)]
enum DialogPhase {
    Input,
    Loading,
    /// Dialog state for an asynchronous background task showing a dynamic status message.
    LoadingWithMessage(String),
    Success(String),
    Error(String),
}

/// Dialog content for collecting the FIDO PIN from the user.
pub struct PinPromptContent {
    phase: DialogPhase,
    title: SharedString,
    description: SharedString,
    warning: Option<SharedString>,
    confirm_label: SharedString,
    pin_input: Entity<InputState>,
    on_confirm: PinPromptCallback,
    _subscription: Subscription,
}

impl PinPromptContent {
    /// Transition the dialog to a loading state with the given message.
    pub fn set_loading_msg(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.phase = DialogPhase::LoadingWithMessage(msg.into());
        cx.notify();
    }

    fn set_loading(&mut self, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Loading;
        cx.notify();
    }

    /// Transition the dialog to a success state.
    pub fn set_success(&mut self, msg: String, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Success(msg);
        cx.notify();
    }

    /// Transition the dialog to an error state with the given message.
    pub fn set_error(&mut self, msg: String, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Error(msg);
        cx.notify();
    }

    fn trigger_confirm(&mut self, cx: &mut Context<Self>) {
        if matches!(self.phase, DialogPhase::Loading | DialogPhase::Success(_)) {
            return;
        }
        let pin = self.pin_input.read(cx).text().to_string();
        if !pin.is_empty() {
            let handle = cx.entity().downgrade();
            self.set_loading(cx);
            (self.on_confirm)(pin, handle, cx);
        }
    }
}

impl Render for PinPromptContent {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let phase = self.phase.clone();

        match &phase {
            DialogPhase::Success(msg) => {
                v_flex()
                    .gap_4()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                gpui_kit::component::Icon::new(
                                    gpui_kit::component::IconName::CircleCheck,
                                )
                                .text_color(cx.theme().green)
                                .with_size(gpui_kit::component::Size::Large),
                            )
                            .child(self.title.clone()),
                    )
                    .child(msg.clone())
                    .child(response_area().child(
                        response_button("done").primary().label("Done").on_click(
                            |_, window, cx| {
                                window.close_dialog(cx);
                            },
                        ),
                    ))
                    .into_any_element()
            }

            DialogPhase::Loading | DialogPhase::LoadingWithMessage(_) => {
                let text = match &self.phase {
                    DialogPhase::LoadingWithMessage(msg) => msg.clone(),
                    _ => self.description.to_string(),
                };
                v_flex()
                    .gap_4()
                    .child(text)
                    .child(Entry::new(&self.pin_input).password().disabled(true))
                    .child(
                        response_area()
                            .child(response_button("cancel").label("Cancel").disabled(true))
                            .child(
                                response_button("confirm")
                                    .primary()
                                    .label("Loading...")
                                    .icon(IconName::Loader)
                                    .loading(true),
                            ),
                    )
                    .into_any_element()
            }

            DialogPhase::Error(err_msg) => {
                let pin_input = self.pin_input.clone();
                let confirm_label = self.confirm_label.clone();
                let on_confirm = self.on_confirm.clone();
                let handle = cx.entity().downgrade();

                let mut container = v_flex().gap_4().child(self.description.clone());

                if let Some(warning) = &self.warning {
                    container = container.child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_2()
                            .items_start()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(cx.theme().danger)
                            .child(
                                div().flex_shrink_0().child(
                                    gpui_kit::component::Icon::new(
                                        gpui_kit::component::IconName::TriangleAlert,
                                    )
                                    .text_color(cx.theme().danger_foreground)
                                    .with_size(gpui_kit::component::Size::Medium),
                                ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .text_color(cx.theme().danger_foreground)
                                    .text_sm()
                                    .child(warning.clone()),
                            ),
                    );
                }

                container
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(cx.theme().danger)
                            .text_color(cx.theme().danger_foreground)
                            .text_sm()
                            .child(render_error_message(err_msg.clone(), cx.theme().link)),
                    )
                    .child(Entry::new(&pin_input).password())
                    .child(
                        response_area()
                            .child(response_button("cancel").label("Cancel").on_click(
                                |_, window, cx| {
                                    window.close_dialog(cx);
                                },
                            ))
                            .child(
                                response_button("confirm")
                                    .primary()
                                    .label(confirm_label)
                                    .on_click(move |_, _, cx| {
                                        let pin = pin_input.read(cx).text().to_string();
                                        if !pin.is_empty() {
                                            if let Some(h) = handle.upgrade() {
                                                h.update(cx, |this, cx| this.set_loading(cx));
                                            }
                                            on_confirm(pin, handle.clone(), cx);
                                        }
                                    }),
                            ),
                    )
                    .into_any_element()
            }

            DialogPhase::Input => {
                let pin_input = self.pin_input.clone();
                let confirm_label = self.confirm_label.clone();
                let on_confirm = self.on_confirm.clone();
                let handle = cx.entity().downgrade();

                let mut container = v_flex().gap_4().child(self.description.clone());

                if let Some(warning) = &self.warning {
                    container = container.child(
                        div()
                            .flex()
                            .flex_row()
                            .gap_2()
                            .items_start()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(cx.theme().danger)
                            .child(
                                div().flex_shrink_0().child(
                                    gpui_kit::component::Icon::new(
                                        gpui_kit::component::IconName::TriangleAlert,
                                    )
                                    .text_color(cx.theme().danger_foreground)
                                    .with_size(gpui_kit::component::Size::Medium),
                                ),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .text_color(cx.theme().danger_foreground)
                                    .text_sm()
                                    .child(warning.clone()),
                            ),
                    );
                }

                container
                    .child(Entry::new(&pin_input).password())
                    .child(
                        response_area()
                            .child(response_button("cancel").label("Cancel").on_click(
                                |_, window, cx| {
                                    window.close_dialog(cx);
                                },
                            ))
                            .child(
                                response_button("confirm")
                                    .primary()
                                    .label(confirm_label)
                                    .on_click(move |_, _, cx| {
                                        let pin = pin_input.read(cx).text().to_string();
                                        if !pin.is_empty() {
                                            if let Some(h) = handle.upgrade() {
                                                h.update(cx, |this, cx| this.set_loading(cx));
                                            }
                                            on_confirm(pin, handle.clone(), cx);
                                        }
                                    }),
                            ),
                    )
                    .into_any_element()
            }
        }
    }
}

/// Open a PIN prompt dialog and return the submitted PIN.
#[allow(clippy::too_many_arguments)]
pub fn open_pin_prompt(
    title: &str,
    description: &str,
    placeholder: &str,
    warning: Option<&str>,
    confirm_label: &str,
    window: &mut Window,
    cx: &mut App,
    on_confirm: impl Fn(String, WeakEntity<PinPromptContent>, &mut App) + 'static,
) {
    let title_str = SharedString::from(title.to_string());
    let description = SharedString::from(description.to_string());
    let placeholder_str = SharedString::from(placeholder.to_string());
    let warning = warning.map(|w| SharedString::from(w.to_string()));
    let confirm_label = SharedString::from(confirm_label.to_string());

    let pin_input = cx.new(|cx| {
        InputState::new(window, cx)
            .placeholder(placeholder_str)
            .masked(true)
    });

    let dialog_title = title_str.clone();
    let pin_for_sub = pin_input.clone();

    let content = cx.new(|cx| {
        let sub = cx.subscribe(&pin_for_sub, |this: &mut PinPromptContent, _, event, cx| {
            if matches!(event, InputEvent::PressEnter { .. }) {
                this.trigger_confirm(cx);
            }
        });

        PinPromptContent {
            phase: DialogPhase::Input,
            title: title_str,
            description,
            warning,
            confirm_label,
            pin_input: pin_for_sub,
            on_confirm: std::rc::Rc::new(on_confirm),
            _subscription: sub,
        }
    });

    open_modal(window, cx, move |dialog, _, _| {
        dialog
            .text_center()
            .title(dialog_title.clone())
            .child(content.clone())
            .overlay_closable(false)
            .close_button(false)
    });
}

/// Dialog content for confirming a destructive or irreversible action.
pub struct ConfirmContent {
    phase: DialogPhase,
    title: SharedString,
    message: String,
    ok_label: SharedString,
    ok_variant: ButtonVariant,
    on_ok: ConfirmCallback,
}

impl ConfirmContent {
    fn set_loading(&mut self, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Loading;
        cx.notify();
    }

    /// Transition the dialog to a success state.
    pub fn set_success(&mut self, msg: String, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Success(msg);
        cx.notify();
    }

    /// Transition the dialog to an error state with the given message.
    pub fn set_error(&mut self, msg: String, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Error(msg);
        cx.notify();
    }
}

impl Render for ConfirmContent {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let phase = self.phase.clone();

        match &phase {
            DialogPhase::Success(msg) => {
                v_flex()
                    .gap_4()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                gpui_kit::component::Icon::new(
                                    gpui_kit::component::IconName::CircleCheck,
                                )
                                .text_color(cx.theme().green)
                                .with_size(gpui_kit::component::Size::Large),
                            )
                            .child(self.title.clone()),
                    )
                    .child(msg.clone())
                    .child(response_area().child(
                        response_button("done").primary().label("Done").on_click(
                            |_, window, cx| {
                                window.close_dialog(cx);
                            },
                        ),
                    ))
                    .into_any_element()
            }

            DialogPhase::Loading | DialogPhase::LoadingWithMessage(_) => v_flex()
                .gap_4()
                .child(self.message.clone())
                .child(
                    response_area()
                        .child(response_button("cancel").label("Cancel").disabled(true))
                        .child(
                            response_button("ok")
                                .with_variant(self.ok_variant)
                                .label("Loading...")
                                .icon(IconName::Loader)
                                .loading(true),
                        ),
                )
                .into_any_element(),

            DialogPhase::Error(err_msg) => {
                let ok_label = self.ok_label.clone();
                let ok_variant = self.ok_variant;
                let on_ok = self.on_ok.clone();
                let handle = cx.entity().downgrade();

                v_flex()
                    .gap_4()
                    .child(self.message.clone())
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(cx.theme().danger)
                            .text_color(cx.theme().danger_foreground)
                            .text_sm()
                            .child(render_error_message(err_msg.clone(), cx.theme().link)),
                    )
                    .child(
                        response_area()
                            .child(response_button("cancel").label("Cancel").on_click(
                                |_, window, cx| {
                                    window.close_dialog(cx);
                                },
                            ))
                            .child(
                                response_button("ok")
                                    .with_variant(ok_variant)
                                    .label(ok_label)
                                    .on_click(move |_, window, cx| {
                                        if let Some(h) = handle.upgrade() {
                                            h.update(cx, |this, cx| this.set_loading(cx));
                                        }
                                        on_ok(handle.clone(), window, cx);
                                    }),
                            ),
                    )
                    .into_any_element()
            }

            DialogPhase::Input => {
                let ok_label = self.ok_label.clone();
                let ok_variant = self.ok_variant;
                let on_ok = self.on_ok.clone();
                let handle = cx.entity().downgrade();

                v_flex()
                    .gap_4()
                    .child(self.message.clone())
                    .child(
                        response_area()
                            .child(response_button("cancel").label("Cancel").on_click(
                                |_, window, cx| {
                                    window.close_dialog(cx);
                                },
                            ))
                            .child(
                                response_button("ok")
                                    .with_variant(ok_variant)
                                    .label(ok_label)
                                    .on_click(move |_, window, cx| {
                                        if let Some(h) = handle.upgrade() {
                                            h.update(cx, |this, cx| this.set_loading(cx));
                                        }
                                        on_ok(handle.clone(), window, cx);
                                    }),
                            ),
                    )
                    .into_any_element()
            }
        }
    }
}

/// Open a confirmation dialog and return whether the user accepted.
pub fn open_confirm(
    title: &str,
    message: String,
    ok_label: &str,
    ok_variant: ButtonVariant,
    window: &mut Window,
    cx: &mut App,
    on_ok: impl Fn(WeakEntity<ConfirmContent>, &mut Window, &mut App) + 'static,
) {
    let title_str = SharedString::from(title.to_string());
    let dialog_title = title_str.clone();

    let content = cx.new(|_cx| ConfirmContent {
        phase: DialogPhase::Input,
        title: title_str,
        message,
        ok_label: SharedString::from(ok_label.to_string()),
        ok_variant,
        on_ok: std::rc::Rc::new(on_ok),
    });

    open_modal(window, cx, move |dialog, _, _| {
        dialog
            .text_center()
            .title(dialog_title.clone())
            .child(content.clone())
            .overlay_closable(false)
            .close_button(false)
    });
}

/// Dialog content for changing an existing FIDO PIN.
pub struct ChangePinContent {
    phase: DialogPhase,
    current_pin: Entity<InputState>,
    new_pin: Entity<InputState>,
    confirm_pin: Entity<InputState>,
    on_confirm: ChangePinCallback,
    _subscriptions: Vec<Subscription>,
}

impl ChangePinContent {
    fn set_loading(&mut self, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Loading;
        cx.notify();
    }

    /// Transition the dialog to a success state.
    pub fn set_success(&mut self, msg: String, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Success(msg);
        cx.notify();
    }

    /// Transition the dialog to an error state with the given message.
    pub fn set_error(&mut self, msg: String, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Error(msg);
        cx.notify();
    }

    fn trigger_confirm(&mut self, cx: &mut Context<Self>) {
        if matches!(self.phase, DialogPhase::Loading | DialogPhase::Success(_)) {
            return;
        }

        let current_pin_text = self.current_pin.read(cx).text().to_string();
        let new_pin_text = self.new_pin.read(cx).text().to_string();
        let confirm_pin_text = self.confirm_pin.read(cx).text().to_string();

        if current_pin_text.is_empty() {
            return;
        }

        if new_pin_text != confirm_pin_text {
            self.set_error("PINs do not match".to_string(), cx);
            return;
        }

        if new_pin_text.len() < 4 {
            self.set_error("PIN must be at least 4 characters".to_string(), cx);
            return;
        }

        let handle = cx.entity().downgrade();
        self.set_loading(cx);
        (self.on_confirm)(current_pin_text, new_pin_text, handle, cx);
    }
}

impl Render for ChangePinContent {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let phase = self.phase.clone();

        match &phase {
            DialogPhase::Success(msg) => {
                v_flex()
                    .gap_4()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                gpui_kit::component::Icon::new(
                                    gpui_kit::component::IconName::CircleCheck,
                                )
                                .text_color(cx.theme().green)
                                .with_size(gpui_kit::component::Size::Large),
                            )
                            .child("Change PIN"),
                    )
                    .child(msg.clone())
                    .child(response_area().child(
                        response_button("done").primary().label("Done").on_click(
                            |_, window, cx| {
                                window.close_dialog(cx);
                            },
                        ),
                    ))
                    .into_any_element()
            }

            DialogPhase::Loading | DialogPhase::LoadingWithMessage(_) => v_flex()
                .gap_4()
                .child("Enter your current PIN and choose a new one.")
                .child(
                    v_flex()
                        .gap_4()
                        .gap_2()
                        .child(
                            Entry::new(&self.current_pin)
                                .password()
                                .label("Current PIN")
                                .disabled(true),
                        )
                        .child(
                            Entry::new(&self.new_pin)
                                .password()
                                .label("New PIN")
                                .disabled(true),
                        )
                        .child(
                            Entry::new(&self.confirm_pin)
                                .password()
                                .label("Confirm New PIN")
                                .disabled(true),
                        ),
                )
                .child(
                    response_area()
                        .child(response_button("cancel").label("Cancel").disabled(true))
                        .child(
                            response_button("confirm")
                                .primary()
                                .label("Changing PIN...")
                                .icon(IconName::Loader)
                                .loading(true),
                        ),
                )
                .into_any_element(),

            DialogPhase::Error(err_msg) => {
                let current_pin_entity = self.current_pin.clone();
                let new_pin_entity = self.new_pin.clone();
                let confirm_pin_entity = self.confirm_pin.clone();
                let on_confirm = self.on_confirm.clone();
                let handle = cx.entity().downgrade();

                v_flex()
                    .gap_4()
                    .child("Enter your current PIN and choose a new one.")
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(cx.theme().danger)
                            .text_color(cx.theme().danger_foreground)
                            .text_sm()
                            .child(render_error_message(err_msg.clone(), cx.theme().link)),
                    )
                    .child(
                        v_flex()
                            .gap_4()
                            .gap_2()
                            .child(
                                Entry::new(&current_pin_entity)
                                    .password()
                                    .label("Current PIN"),
                            )
                            .child(Entry::new(&new_pin_entity).password().label("New PIN"))
                            .child(
                                Entry::new(&confirm_pin_entity)
                                    .password()
                                    .label("Confirm New PIN"),
                            ),
                    )
                    .child(
                        response_area()
                            .child(
                                response_button("cancel")
                                    .label("Cancel")
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                response_button("confirm")
                                    .primary()
                                    .label("Confirm")
                                    .on_click(move |_, _, cx| {
                                        let current_pin_text =
                                            current_pin_entity.read(cx).text().to_string();
                                        let new_pin_text =
                                            new_pin_entity.read(cx).text().to_string();
                                        let confirm_pin_text =
                                            confirm_pin_entity.read(cx).text().to_string();

                                        if current_pin_text.is_empty() {
                                            return;
                                        }

                                        if new_pin_text != confirm_pin_text {
                                            if let Some(h) = handle.upgrade() {
                                                h.update(cx, |this, cx| {
                                                    this.set_error(
                                                        "PINs do not match".to_string(),
                                                        cx,
                                                    );
                                                });
                                            }
                                            return;
                                        }

                                        if new_pin_text.len() < 4 {
                                            if let Some(h) = handle.upgrade() {
                                                h.update(cx, |this, cx| {
                                                    this.set_error(
                                                        "PIN must be at least 4 characters"
                                                            .to_string(),
                                                        cx,
                                                    );
                                                });
                                            }
                                            return;
                                        }

                                        if let Some(h) = handle.upgrade() {
                                            h.update(cx, |this, cx| this.set_loading(cx));
                                        }
                                        on_confirm(
                                            current_pin_text,
                                            new_pin_text,
                                            handle.clone(),
                                            cx,
                                        );
                                    }),
                            ),
                    )
                    .into_any_element()
            }

            DialogPhase::Input => {
                let current_pin_entity = self.current_pin.clone();
                let new_pin_entity = self.new_pin.clone();
                let confirm_pin_entity = self.confirm_pin.clone();
                let on_confirm = self.on_confirm.clone();
                let handle = cx.entity().downgrade();

                v_flex()
                    .gap_4()
                    .child("Enter your current PIN and choose a new one.")
                    .child(
                        v_flex()
                            .gap_4()
                            .gap_2()
                            .child(
                                Entry::new(&current_pin_entity)
                                    .password()
                                    .label("Current PIN"),
                            )
                            .child(Entry::new(&new_pin_entity).password().label("New PIN"))
                            .child(
                                Entry::new(&confirm_pin_entity)
                                    .password()
                                    .label("Confirm New PIN"),
                            ),
                    )
                    .child(
                        response_area()
                            .child(
                                response_button("cancel")
                                    .label("Cancel")
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                response_button("confirm")
                                    .primary()
                                    .label("Confirm")
                                    .on_click(move |_, _, cx| {
                                        let current_pin_text =
                                            current_pin_entity.read(cx).text().to_string();
                                        let new_pin_text =
                                            new_pin_entity.read(cx).text().to_string();
                                        let confirm_pin_text =
                                            confirm_pin_entity.read(cx).text().to_string();

                                        if current_pin_text.is_empty() {
                                            return;
                                        }

                                        if new_pin_text != confirm_pin_text {
                                            if let Some(h) = handle.upgrade() {
                                                h.update(cx, |this, cx| {
                                                    this.set_error(
                                                        "PINs do not match".to_string(),
                                                        cx,
                                                    );
                                                });
                                            }
                                            return;
                                        }

                                        if new_pin_text.len() < 4 {
                                            if let Some(h) = handle.upgrade() {
                                                h.update(cx, |this, cx| {
                                                    this.set_error(
                                                        "PIN must be at least 4 characters"
                                                            .to_string(),
                                                        cx,
                                                    );
                                                });
                                            }
                                            return;
                                        }

                                        if let Some(h) = handle.upgrade() {
                                            h.update(cx, |this, cx| this.set_loading(cx));
                                        }
                                        on_confirm(
                                            current_pin_text,
                                            new_pin_text,
                                            handle.clone(),
                                            cx,
                                        );
                                    }),
                            ),
                    )
                    .into_any_element()
            }
        }
    }
}

/// Open a dialog to change the FIDO PIN.
pub fn open_change_pin(
    window: &mut Window,
    cx: &mut App,
    on_confirm: impl Fn(String, String, WeakEntity<ChangePinContent>, &mut App) + 'static,
) {
    let current_pin = pin_field(window, cx);
    let new_pin = pin_field(window, cx);
    let confirm_pin = pin_field(window, cx);

    let confirm_for_sub = confirm_pin.clone();

    let content = cx.new(|cx| {
        let sub = cx.subscribe(
            &confirm_for_sub,
            |this: &mut ChangePinContent, _, event, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.trigger_confirm(cx);
                }
            },
        );

        ChangePinContent {
            phase: DialogPhase::Input,
            current_pin,
            new_pin,
            confirm_pin: confirm_for_sub,
            on_confirm: std::rc::Rc::new(on_confirm),
            _subscriptions: vec![sub],
        }
    });

    open_modal(window, cx, move |dialog, _, _| {
        dialog
            .text_center()
            .title("Change PIN")
            .child(content.clone())
            .overlay_closable(false)
            .close_button(false)
    });
}

/// Dialog content for setting an initial FIDO PIN.
pub struct SetPinContent {
    phase: DialogPhase,
    new_pin: Entity<InputState>,
    confirm_pin: Entity<InputState>,
    on_confirm: SetPinCallback,
    _subscriptions: Vec<Subscription>,
}

impl SetPinContent {
    fn set_loading(&mut self, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Loading;
        cx.notify();
    }

    /// Transition the dialog to a success state.
    pub fn set_success(&mut self, msg: String, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Success(msg);
        cx.notify();
    }

    /// Transition the dialog to an error state with the given message.
    pub fn set_error(&mut self, msg: String, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Error(msg);
        cx.notify();
    }

    fn trigger_confirm(&mut self, cx: &mut Context<Self>) {
        if matches!(self.phase, DialogPhase::Loading | DialogPhase::Success(_)) {
            return;
        }

        let new_pin_text = self.new_pin.read(cx).text().to_string();
        let confirm_pin_text = self.confirm_pin.read(cx).text().to_string();

        if new_pin_text != confirm_pin_text {
            self.set_error("PINs do not match".to_string(), cx);
            return;
        }

        if new_pin_text.len() < 4 {
            self.set_error("PIN must be at least 4 characters".to_string(), cx);
            return;
        }

        let handle = cx.entity().downgrade();
        self.set_loading(cx);
        (self.on_confirm)(new_pin_text, handle, cx);
    }
}

impl Render for SetPinContent {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let phase = self.phase.clone();

        match &phase {
            DialogPhase::Success(msg) => {
                v_flex()
                    .gap_4()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                gpui_kit::component::Icon::new(
                                    gpui_kit::component::IconName::CircleCheck,
                                )
                                .text_color(cx.theme().green)
                                .with_size(gpui_kit::component::Size::Large),
                            )
                            .child("Set Up PIN"),
                    )
                    .child(msg.clone())
                    .child(response_area().child(
                        response_button("done").primary().label("Done").on_click(
                            |_, window, cx| {
                                window.close_dialog(cx);
                            },
                        ),
                    ))
                    .into_any_element()
            }

            DialogPhase::Loading | DialogPhase::LoadingWithMessage(_) => v_flex()
                .gap_4()
                .child("Choose a PIN for your pico-key.")
                .child(
                    v_flex()
                        .gap_4()
                        .gap_2()
                        .child(
                            Entry::new(&self.new_pin)
                                .password()
                                .label("New PIN")
                                .disabled(true),
                        )
                        .child(
                            Entry::new(&self.confirm_pin)
                                .password()
                                .label("Confirm New PIN")
                                .disabled(true),
                        ),
                )
                .child(
                    response_area()
                        .child(response_button("cancel").label("Cancel").disabled(true))
                        .child(
                            response_button("confirm")
                                .primary()
                                .label("Setting PIN...")
                                .icon(IconName::Loader)
                                .loading(true),
                        ),
                )
                .into_any_element(),

            DialogPhase::Error(err_msg) => {
                let new_pin_entity = self.new_pin.clone();
                let confirm_pin_entity = self.confirm_pin.clone();
                let on_confirm = self.on_confirm.clone();
                let handle = cx.entity().downgrade();

                v_flex()
                    .gap_4()
                    .child("Choose a PIN for your pico-key.")
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .bg(cx.theme().danger)
                            .text_color(cx.theme().danger_foreground)
                            .text_sm()
                            .child(render_error_message(err_msg.clone(), cx.theme().link)),
                    )
                    .child(
                        v_flex()
                            .gap_4()
                            .gap_2()
                            .child(Entry::new(&new_pin_entity).password().label("New PIN"))
                            .child(
                                Entry::new(&confirm_pin_entity)
                                    .password()
                                    .label("Confirm New PIN"),
                            ),
                    )
                    .child(
                        response_area()
                            .child(
                                response_button("cancel")
                                    .label("Cancel")
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                response_button("confirm")
                                    .primary()
                                    .label("Confirm")
                                    .on_click(move |_, _, cx| {
                                        let new_pin_text =
                                            new_pin_entity.read(cx).text().to_string();
                                        let confirm_pin_text =
                                            confirm_pin_entity.read(cx).text().to_string();

                                        if new_pin_text != confirm_pin_text {
                                            if let Some(h) = handle.upgrade() {
                                                h.update(cx, |this, cx| {
                                                    this.set_error(
                                                        "PINs do not match".to_string(),
                                                        cx,
                                                    );
                                                });
                                            }
                                            return;
                                        }

                                        if new_pin_text.len() < 4 {
                                            if let Some(h) = handle.upgrade() {
                                                h.update(cx, |this, cx| {
                                                    this.set_error(
                                                        "PIN must be at least 4 characters"
                                                            .to_string(),
                                                        cx,
                                                    );
                                                });
                                            }
                                            return;
                                        }

                                        if let Some(h) = handle.upgrade() {
                                            h.update(cx, |this, cx| this.set_loading(cx));
                                        }
                                        on_confirm(new_pin_text, handle.clone(), cx);
                                    }),
                            ),
                    )
                    .into_any_element()
            }

            DialogPhase::Input => {
                let new_pin_entity = self.new_pin.clone();
                let confirm_pin_entity = self.confirm_pin.clone();
                let on_confirm = self.on_confirm.clone();
                let handle = cx.entity().downgrade();

                v_flex()
                    .gap_4()
                    .child("Choose a PIN for your pico-key.")
                    .child(
                        v_flex()
                            .gap_4()
                            .gap_2()
                            .child(Entry::new(&new_pin_entity).password().label("New PIN"))
                            .child(
                                Entry::new(&confirm_pin_entity)
                                    .password()
                                    .label("Confirm New PIN"),
                            ),
                    )
                    .child(
                        response_area()
                            .child(
                                response_button("cancel")
                                    .label("Cancel")
                                    .on_click(|_, window, cx| window.close_dialog(cx)),
                            )
                            .child(
                                response_button("confirm")
                                    .primary()
                                    .label("Confirm")
                                    .on_click(move |_, _, cx| {
                                        let new_pin_text =
                                            new_pin_entity.read(cx).text().to_string();
                                        let confirm_pin_text =
                                            confirm_pin_entity.read(cx).text().to_string();

                                        if new_pin_text != confirm_pin_text {
                                            if let Some(h) = handle.upgrade() {
                                                h.update(cx, |this, cx| {
                                                    this.set_error(
                                                        "PINs do not match".to_string(),
                                                        cx,
                                                    );
                                                });
                                            }
                                            return;
                                        }

                                        if new_pin_text.len() < 4 {
                                            if let Some(h) = handle.upgrade() {
                                                h.update(cx, |this, cx| {
                                                    this.set_error(
                                                        "PIN must be at least 4 characters"
                                                            .to_string(),
                                                        cx,
                                                    );
                                                });
                                            }
                                            return;
                                        }

                                        if let Some(h) = handle.upgrade() {
                                            h.update(cx, |this, cx| this.set_loading(cx));
                                        }
                                        on_confirm(new_pin_text, handle.clone(), cx);
                                    }),
                            ),
                    )
                    .into_any_element()
            }
        }
    }
}

/// Open a dialog to set an initial FIDO PIN.
pub fn open_setup_pin(
    window: &mut Window,
    cx: &mut App,
    on_confirm: impl Fn(String, WeakEntity<SetPinContent>, &mut App) + 'static,
) {
    let new_pin = pin_field(window, cx);
    let confirm_pin = pin_field(window, cx);

    let confirm_for_sub = confirm_pin.clone();

    let content = cx.new(|cx| {
        let sub = cx.subscribe(
            &confirm_for_sub,
            |this: &mut SetPinContent, _, event, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.trigger_confirm(cx);
                }
            },
        );

        SetPinContent {
            phase: DialogPhase::Input,
            new_pin,
            confirm_pin: confirm_for_sub,
            on_confirm: std::rc::Rc::new(on_confirm),
            _subscriptions: vec![sub],
        }
    });

    open_modal(window, cx, move |dialog, _, _| {
        dialog
            .text_center()
            .title("Set Up PIN")
            .child(content.clone())
            .overlay_closable(false)
            .close_button(false)
    });
}
/// Dialog content for showing operation progress, success, or error.
pub struct StatusContent {
    phase: DialogPhase,
    title: SharedString,
}

impl StatusContent {
    /// Transition the dialog into a loading state with a custom dynamic status message.
    pub fn set_loading(&mut self, msg: impl Into<String>, cx: &mut Context<Self>) {
        self.phase = DialogPhase::LoadingWithMessage(msg.into());
        cx.notify();
    }

    pub fn set_success(&mut self, msg: String, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Success(msg);
        cx.notify();
    }

    pub fn set_error(&mut self, msg: String, cx: &mut Context<Self>) {
        self.phase = DialogPhase::Error(msg);
        cx.notify();
    }
}

impl Render for StatusContent {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let phase = self.phase.clone();

        match &phase {
            DialogPhase::Success(msg) => {
                v_flex()
                    .gap_4()
                    .child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                gpui_kit::component::Icon::new(
                                    gpui_kit::component::IconName::CircleCheck,
                                )
                                .text_color(cx.theme().green)
                                .with_size(gpui_kit::component::Size::Large),
                            )
                            .child(self.title.clone()),
                    )
                    .child(msg.clone())
                    .child(response_area().child(
                        response_button("done").primary().label("Done").on_click(
                            |_, window, cx| {
                                window.close_dialog(cx);
                            },
                        ),
                    ))
                    .into_any_element()
            }

            DialogPhase::Error(err_msg) => v_flex()
                .gap_4()
                .child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            gpui_kit::component::Icon::new(gpui_kit::component::IconName::CircleX)
                                .text_color(cx.theme().danger_foreground)
                                .with_size(gpui_kit::component::Size::Large),
                        )
                        .child(self.title.clone()),
                )
                .child(
                    div()
                        .px_3()
                        .py_2()
                        .rounded_md()
                        .bg(cx.theme().danger)
                        .text_color(cx.theme().danger_foreground)
                        .text_sm()
                        .child(render_error_message(err_msg.clone(), cx.theme().link)),
                )
                .child(
                    response_area().child(response_button("close").label("Close").on_click(
                        |_, window, cx| {
                            window.close_dialog(cx);
                        },
                    )),
                )
                .into_any_element(),

            DialogPhase::LoadingWithMessage(msg) => v_flex()
                .gap_4()
                .items_center()
                .child(msg.clone())
                .child(
                    action_button("loading")
                        .primary()
                        .label("Applying...")
                        .icon(IconName::Loader)
                        .loading(true),
                )
                .into_any_element(),

            _ => v_flex()
                .gap_4()
                .items_center()
                .child("Applying configuration...")
                .child(
                    action_button("loading")
                        .primary()
                        .label("Applying...")
                        .icon(IconName::Loader)
                        .loading(true),
                )
                .into_any_element(),
        }
    }
}

/// Open a status dialog showing progress, success, or error state.
pub fn open_status_dialog(
    title: &str,
    window: &mut Window,
    cx: &mut App,
) -> WeakEntity<StatusContent> {
    let title_str = SharedString::from(title.to_string());
    let dialog_title = title_str.clone();

    let content = cx.new(|_cx| StatusContent {
        phase: DialogPhase::Loading,
        title: title_str,
    });

    let handle = content.downgrade();

    open_modal(window, cx, move |dialog, _, _| {
        dialog
            .text_center()
            .title(dialog_title.clone())
            .child(content.clone())
            .overlay_closable(false)
            .close_button(false)
    });

    handle
}

fn render_error_message(msg: String, link_color: Hsla) -> impl IntoElement {
    let troubleshooting_phrase = "troubleshooting guide";
    let url = "https://github.com/librekeys/picoforge/wiki/Troubleshooting#1-my-key-is-not-detected-by-picoforge-or-picoforge-displays-a-device-status-of-online---fido-and-there-are-some-settings-that-i-cannot-configure";

    if msg.contains(troubleshooting_phrase) {
        v_flex()
            .child("The device firmware does not support being configured in fido only communication mode.")
            .child(
                h_flex()
                    .gap_1()
                    .child("Have a look at the")
                    .child(
                        div()
                            .text_color(link_color)
                            .cursor_pointer()
                            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                                cx.open_url(url);
                            })
                            .child(troubleshooting_phrase.to_string()),
                    )
                    .child("to fix this"),
            )
    } else {
        div().child(msg)
    }
}

#[cfg(test)]
mod tests {
    use super::{EPSILON, FADE_MS, sheet_opacity, sheet_progress};
    #[test]
    fn floating_sheet_opens_overshoots_and_settles() {
        assert_eq!(sheet_progress(0.), 0.);
        assert!((0.8..1.).contains(&sheet_progress(0.1)));
        assert!((1.07..1.09).contains(&sheet_progress(0.18)));
        assert_ne!(sheet_progress(0.331), 1.);
        assert_eq!(sheet_progress(0.332), 1.);
        let first = (1..500).find(|ms| 1. - sheet_progress(*ms as f32 / 1000.) <= EPSILON);
        assert_eq!(first, Some(FADE_MS));
        assert_eq!(sheet_opacity(0.), 0.);
        assert_eq!(sheet_opacity(1.), 1.);
        assert_eq!(sheet_progress(1.), 1.);
    }
}
