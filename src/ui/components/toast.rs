// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Per-window toast overlay following AdwToastOverlay and AdwToastWidget.
use crate::ui::theme::toast_colors;
use gpui_kit::base::{Toast, ToastTransitionStatus};
use gpui_kit::component::button::{Button, ButtonCustomVariant, ButtonVariants};
use gpui_kit::*;
use std::{
    collections::{HashMap, VecDeque},
    time::{Duration, Instant},
};

const TIMEOUT: Duration = Duration::from_secs(5);
const SHOW: Duration = Duration::from_millis(300);
const HIDE: Duration = Duration::from_millis(300);
const REPLACE: Duration = Duration::from_millis(500);

#[derive(Default)]
struct Hosts(HashMap<WindowId, WeakEntity<ToastOverlay>>);
impl Global for Hosts {}

pub(crate) fn show(window: &Window, cx: &mut App, message: impl Into<SharedString>) {
    let id = window.window_handle().window_id();
    if let Some(host) = cx
        .default_global::<Hosts>()
        .0
        .get(&id)
        .and_then(WeakEntity::upgrade)
    {
        host.update(cx, |overlay, cx| overlay.push(message.into(), cx));
    }
}

struct Item {
    message: SharedString,
    started: Instant,
    duration: Duration,
    id: usize,
}

pub(crate) struct ToastOverlay {
    current: Option<Item>,
    leaving: Option<Item>,
    queue: VecDeque<SharedString>,
    next_id: usize,
    timer: Option<Task<()>>,
    hovered: bool,
    focused: bool,
    focus: FocusHandle,
}

impl ToastOverlay {
    pub(crate) fn mount(window: &mut Window, cx: &mut App) -> Entity<Self> {
        let id = window.window_handle().window_id();
        let host = cx.new(|cx: &mut Context<Self>| {
            let focus = cx.focus_handle();
            cx.on_focus_in(&focus, window, |this, _, _| {
                this.focused = true;
                this.timer = None;
            })
            .detach();
            cx.on_focus_out(&focus, window, |this, _, _, cx| {
                this.focused = false;
                this.restart_timer(cx);
            })
            .detach();
            cx.on_release(move |_, cx| {
                cx.default_global::<Hosts>().0.remove(&id);
            })
            .detach();
            Self {
                current: None,
                leaving: None,
                queue: VecDeque::new(),
                next_id: 0,
                timer: None,
                hovered: false,
                focused: false,
                focus,
            }
        });
        cx.default_global::<Hosts>().0.insert(id, host.downgrade());
        host
    }

    fn push(&mut self, message: SharedString, cx: &mut Context<Self>) {
        if self
            .current
            .as_ref()
            .is_some_and(|item| item.message == message)
        {
            self.restart_timer(cx);
        } else if self.current.is_none() {
            self.present(message, cx);
        } else if !self.queue.contains(&message) {
            self.queue.push_back(message);
        }
    }

    fn present(&mut self, message: SharedString, cx: &mut Context<Self>) {
        self.next_id = self.next_id.wrapping_add(1);
        self.current = Some(Item {
            message,
            started: Instant::now(),
            id: self.next_id,
            duration: if self.leaving.is_some() {
                REPLACE
            } else {
                SHOW
            },
        });
        self.restart_timer(cx);
        cx.notify();
    }

    fn restart_timer(&mut self, cx: &mut Context<Self>) {
        self.timer = None;
        if !self.hovered && !self.focused && self.current.is_some() {
            self.timer = Some(cx.spawn(async move |host, cx| {
                cx.background_executor().timer(TIMEOUT).await;
                let _ = host.update(cx, |host, cx| host.dismiss(cx));
            }));
        }
    }

    fn dismiss(&mut self, cx: &mut Context<Self>) {
        let Some(mut item) = self.current.take() else {
            return;
        };
        self.timer = None;
        self.hovered = false;
        self.focused = false;
        item.started = Instant::now();
        item.duration = HIDE;
        self.leaving = Some(item);
        if let Some(next) = self.queue.pop_front() {
            self.present(next, cx);
        }
        cx.notify();
    }

    fn render_item(
        &self,
        item: &Item,
        leaving: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let elapsed = item.started.elapsed().as_secs_f32();
        let t = if cx.reduce_motion() {
            1.
        } else {
            (elapsed / item.duration.as_secs_f32()).min(1.)
        };
        if t < 1. {
            window.request_animation_frame();
        }
        let progress = ease(t);
        let scale = if leaving { 1. - 0.05 * progress } else { 1. };
        let opacity = if leaving { 1. - progress } else { 1. };
        // 34px close target + 6px padding on each side, plus the
        // 12px top and 24px bottom margins for the slide distance.
        let bottom = if leaving {
            24. + 23. * (1. - scale)
        } else {
            24. - 82. * (1. - progress)
        };
        let (bg, fg, shadow) = toast_colors();
        let status = if leaving {
            ToastTransitionStatus::Ending
        } else if t < 1. {
            ToastTransitionStatus::Starting
        } else {
            ToastTransitionStatus::Present
        };
        let mut toast = Toast::new(("toast", item.id))
            .transition_status(status)
            .flex()
            .items_center()
            .min_w_0()
            .max_w_full()
            .pl(px(18. * scale))
            .pr(px(6. * scale))
            .py(px(6. * scale))
            .gap(px(12. * scale))
            .bg(bg)
            .text_color(fg)
            .rounded_full()
            .opacity(opacity)
            .shadow(vec![
                BoxShadow::new(px(0.), px(1.), shadow.alpha(0.07))
                    .blur_radius(px(3.))
                    .spread_radius(px(1.)),
                BoxShadow::new(px(0.), px(2.), shadow.alpha(0.03))
                    .blur_radius(px(6.))
                    .spread_radius(px(2.)),
            ])
            .child(
                div()
                    .min_w_0()
                    .text_size(rems(11. / 12. * scale))
                    .whitespace_nowrap()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(item.message.clone()),
            );
        let icon = svg()
            .path("icons/window-close.svg")
            .size(px(16. * scale))
            .text_color(fg);
        if leaving {
            toast = toast.child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(34. * scale))
                    .child(icon),
            );
        } else {
            toast = toast
                .occlude()
                .on_hover(cx.listener(|this, over, _, cx| {
                    this.hovered = *over;
                    this.restart_timer(cx);
                }))
                .child(
                    Button::new("dismiss-toast")
                        .track_focus(&self.focus)
                        .accessibility_label(tr!("shell.dismiss_notification"))
                        .tooltip(tr!("shell.dismiss"))
                        .custom(
                            ButtonCustomVariant::new(cx)
                                .foreground(fg)
                                .hover(fg.alpha(0.1))
                                .active(fg.alpha(0.2)),
                        )
                        .border_0()
                        .rounded(px(17.))
                        .size(px(34.))
                        .p_0()
                        .flex_shrink_0()
                        .child(icon)
                        .on_click(cx.listener(|this, _, _, cx| this.dismiss(cx))),
                );
        }
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(bottom))
            .px_3()
            .flex()
            .justify_center()
            .child(toast)
            .into_any_element()
    }
}

impl Render for ToastOverlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if cx.reduce_motion()
            || self
                .leaving
                .as_ref()
                .is_some_and(|item| item.started.elapsed() >= HIDE)
        {
            self.leaving = None;
        }
        if self.leaving.is_none() && self.current.is_none() {
            return div().absolute().into_any_element();
        }
        let mut layer = div().absolute().inset_0().overflow_hidden();
        if let Some(item) = &self.leaving {
            layer = layer.child(self.render_item(item, true, window, cx));
        }
        if let Some(item) = &self.current {
            layer = layer.child(self.render_item(item, false, window, cx));
        }
        // Dialogs are deferred at priority 10 plus their layer index.
        deferred(layer).with_priority(30).into_any_element()
    }
}

// ADW_EASE is the CSS ease curve, cubic-bezier(.25, .1, .25, 1).
fn ease(x: f32) -> f32 {
    if x == 0. || x == 1. {
        return x;
    }
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..14 {
        let t = (lo + hi) * 0.5;
        if t * (0.75 * (1. - t) + t * t) < x {
            lo = t;
        } else {
            hi = t;
        }
    }
    let t = (lo + hi) * 0.5;
    t * (0.3 + t * (2.4 - 1.7 * t))
}

#[cfg(all(test, target_os = "linux"))]
pub(crate) fn check_toasts(window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let host = cx.global::<Hosts>().0[&id].upgrade().unwrap();
    show(window, cx, "Storage unlocked");
    show(window, cx, "Storage unlocked");
    show(window, cx, "Version copied");
    window.draw(cx).clear(cx);
    assert_eq!(host.read(cx).queue.len(), 1);
    host.update(cx, |host, cx| host.dismiss(cx));
    window.draw(cx).clear(cx);
    let current = host.read(cx).current.as_ref().unwrap();
    assert_eq!(current.message.as_ref(), "Version copied");
    assert_eq!(current.duration, REPLACE);
    host.update(cx, |host, cx| host.dismiss(cx));
    window.draw(cx).clear(cx);
}

#[cfg(test)]
mod tests {
    #[test]
    fn adw_ease_matches_css_curve() {
        assert_eq!(super::ease(0.), 0.);
        assert!((super::ease(0.5) - 0.8024).abs() < 0.001);
        assert_eq!(super::ease(1.), 1.);
    }
}
