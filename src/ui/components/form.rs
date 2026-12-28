// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Small form helpers shared by the applet screens' dialogs.

use gpui_kit::base::{self, Easing, Transition};
use gpui_kit::component::{
    ActiveTheme,
    input::{Input, InputState},
    select::{Select, SelectDelegate, SelectItem, SelectState},
    v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

/// Labelled PIN rows already display their title in the field.
pub(crate) fn pin_field(window: &mut Window, cx: &mut App) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).masked(true))
}

/// A single edit control. GPUI owns the input, IME, selection and focus.
#[derive(IntoElement)]
pub(crate) struct Entry {
    state: Entity<InputState>,
    disabled: bool,
    password: bool,
    monospace: bool,
    label: Option<SharedString>,
}

impl Entry {
    pub(crate) fn new(state: &Entity<InputState>) -> Self {
        Self {
            state: state.clone(),
            disabled: false,
            password: false,
            monospace: false,
            label: None,
        }
    }

    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub(crate) fn monospace(mut self) -> Self {
        self.monospace = true;
        self
    }

    pub(crate) fn password(mut self) -> Self {
        self.password = true;
        self
    }

    pub(crate) fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }
}

impl RenderOnce for Entry {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // A submitted PIN must not remain visible once the reveal control
        // disappears during processing, including a subsequent retry.
        if self.password && self.disabled && !self.state.read(cx).presentation().is_masked() {
            self.state
                .update(cx, |state, cx| state.set_masked(true, window, cx));
        }
        let theme = cx.theme();
        let input = Input::new(&self.state)
            .disabled(self.disabled)
            .when(self.monospace, |input| {
                input.font_family(theme.mono_font_family.clone())
            });

        let state = self.state.read(cx);
        let focus = state.focus_handle(cx);
        let focused = !self.disabled && focus.is_focused(window);
        // An explicit hint (e.g. "leave blank to touch instead") must stay
        // visible even before focus. Otherwise let the title occupy the row.
        let floating =
            focused || state.text().len() > 0 || !state.presentation().placeholder().is_empty();
        let ring = if focused {
            theme.link.alpha(0.5)
        } else {
            theme.transparent
        };
        // Reserve the inset focus outline even while idle, so typing or moving
        // between controls never pushes the text or adjacent controls around.
        let input = input
            .appearance(false)
            .bordered(false)
            .when(self.password && !self.disabled, |entry| entry.mask_toggle())
            .when_some(self.label.clone(), |entry, label| entry.aria_label(label))
            .px(rems(7. / 16.))
            .py_0()
            .max_h(rems(30. / 16.))
            .text_size(rems(11. / 12.));
        let mut frame = v_flex()
            .w_full()
            .min_w_0()
            .flex_shrink_0()
            .relative()
            .text_left()
            .justify_center()
            .bg(theme.input)
            .rounded(theme.radius)
            .border_2()
            .border_color(ring)
            .opacity(if self.disabled { 0.5 } else { 1. });
        if let Some(label) = self.label {
            let caption = div()
                .px_2()
                .text_color(theme.muted_foreground)
                .when(floating, |label| label.text_xs())
                .when(!floating, |label| {
                    label
                        .absolute()
                        .left_0()
                        .right_6()
                        .top_0()
                        .bottom_0()
                        .flex()
                        .items_center()
                        .text_size(rems(11. / 12.))
                })
                .child(label);
            frame = frame.min_h(rems(3.5)).child(caption);
        }
        frame = frame.when(!self.disabled, |row| {
            row.cursor_text()
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    if !focus.is_focused(window) {
                        focus.focus(window, cx);
                    }
                })
        });
        frame.child(input).into_any_element()
    }
}

/// Use the shared entry surface for combo box triggers, leaving the list,
/// keyboard handling and focus outline with the kit.
#[derive(IntoElement)]
pub(crate) struct Picker<D: SelectDelegate + 'static>
where
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    select: Select<D>,
}

impl<D: SelectDelegate + 'static> Picker<D>
where
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    pub(crate) fn new(state: &Entity<SelectState<D>>) -> Self {
        Self {
            select: Select::new(state).w_full().scroll_bounce(false),
        }
    }

    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.select = self.select.disabled(disabled);
        self
    }
}

impl<D: SelectDelegate + 'static> RenderOnce for Picker<D>
where
    <D::Item as SelectItem>::Value: PartialEq + Clone,
{
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        self.select
            .bg(cx.theme().button)
            .border_color(cx.theme().transparent)
            .rounded(cx.theme().radius)
            .min_h(rems(34. / 16.))
            .px_2p5()
            .text_size(rems(11. / 12.))
    }
}

/// The base switch retains keyboard, pointer and accessibility behavior.
#[derive(IntoElement)]
pub(crate) struct SettingSwitch {
    id: ElementId,
    control: base::Switch,
    checked: bool,
    disabled: bool,
}

pub(crate) fn setting_switch(id: impl Into<ElementId>, label: &'static str) -> SettingSwitch {
    let id = id.into();
    SettingSwitch {
        control: base::Switch::new(id.clone()).accessibility_label(label),
        id,
        checked: false,
        disabled: false,
    }
}

impl SettingSwitch {
    pub(crate) fn checked(mut self, value: bool) -> Self {
        self.checked = value;
        self
    }

    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub(crate) fn on_click(
        mut self,
        handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.control = self
            .control
            .on_change(move |next, _, window, cx| handler(&next, window, cx));
        self
    }
}

impl RenderOnce for SettingSwitch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        // GtkSwitch uses ease-out cubic over 100 ms, not a spring.
        let time = if self.disabled {
            std::time::Duration::ZERO
        } else {
            cx.theme().motion.duration_fast
        };
        let offset = base::transition(
            (self.id, "thumb"),
            if self.checked { px(20.) } else { px(0.) },
            Transition::new(time)
                .easing(Easing::Custom(std::rc::Rc::new(|t| 1. - (1. - t).powi(3)))),
            window,
            cx,
        );
        let theme = cx.theme();
        let track = if self.checked {
            theme.primary
        } else {
            theme.switch
        };
        let thumb = if self.checked {
            theme.switch_thumb
        } else {
            theme.switch_thumb.opacity(0.8)
        };
        self.control
            .checked(self.checked)
            .disabled(self.disabled)
            .tab_stop(true)
            .w(px(46.))
            .h(px(26.))
            .flex_shrink_0()
            .rounded_full()
            .bg(track)
            .opacity(if self.disabled { 0.5 } else { 1. })
            .focus_visible(|s| {
                s.shadow(vec![
                    BoxShadow::new(px(0.), px(0.), theme.ring.alpha(0.5)).spread_radius(px(2.)),
                ])
            })
            .child(
                div()
                    .absolute()
                    .top(px(3.))
                    .left(px(3.) + offset)
                    .size(px(20.))
                    .rounded_full()
                    .bg(thumb)
                    .shadow(vec![
                        BoxShadow::new(px(0.), px(2.), theme.overlay.alpha(0.2))
                            .blur_radius(px(4.)),
                    ]),
            )
    }
}

/// A labelled dropdown option carrying a small integer key, such as a wire value or flag.
#[derive(Clone, PartialEq)]
pub struct LabeledU8 {
    label: SharedString,
    key: u8,
}

impl SelectItem for LabeledU8 {
    type Value = u8;
    fn title(&self) -> SharedString {
        crate::language::device_label(self.label.as_ref())
            .to_owned()
            .into()
    }
    fn value(&self) -> &Self::Value {
        &self.key
    }
}

/// Build a `Select` state from `(label, key)` options with a default row.
pub fn select_state(
    window: &mut Window,
    cx: &mut App,
    options: &[(&str, u8)],
    default_row: usize,
) -> Entity<SelectState<Vec<LabeledU8>>> {
    let opts: Vec<LabeledU8> = options
        .iter()
        .map(|(label, key)| LabeledU8 {
            label: (*label).to_owned().into(),
            key: *key,
        })
        .collect();
    cx.new(|cx| {
        SelectState::new(
            opts,
            Some(gpui_kit::component::IndexPath::default().row(default_row)),
            window,
            cx,
        )
    })
}

/// Read a select's chosen key by mapping its row back through `options`.
pub fn selected_key(
    sel: &Entity<SelectState<Vec<LabeledU8>>>,
    options: &[(&str, u8)],
    cx: &App,
) -> u8 {
    let row = sel.read(cx).selected_index(cx).map(|p| p.row).unwrap_or(0);
    options.get(row).map(|(_, k)| *k).unwrap_or(options[0].1)
}
