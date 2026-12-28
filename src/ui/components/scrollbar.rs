// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Adwaita overlay indicators. The kit owns scrolling, hit testing, dragging
//! and idle wakeups. Its track is rectangular, so paint both pills together.
use gpui_kit::base::{self, Scrollbar};
use gpui_kit::component::{ActiveTheme, InteractiveElementExt as _, v_flex};
use gpui_kit::*;
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

// GNOME/libadwaita src/stylesheet/widgets/_scrolling.scss
const HIT_WIDTH: f32 = 24.;
const END: f32 = 9.;
const MIN_LENGTH: f32 = 40. + END * 2.;

#[derive(Default)]
struct Transition {
    start: Option<Instant>,
    from: f32,
    to: f32,
}

impl Transition {
    fn sample(
        &mut self,
        target: f32,
        duration: Duration,
        cubic: bool,
        now: Instant,
        window: &mut Window,
    ) -> f32 {
        if duration.is_zero() {
            self.start = None;
            self.to = target;
            return target;
        }
        let t = self.start.map_or(1., |start| {
            (now.duration_since(start).as_secs_f32() / duration.as_secs_f32()).min(1.)
        });
        let progress = if cubic { 1. - (1. - t).powi(3) } else { t };
        let value = if t >= 1. {
            self.to
        } else {
            self.from + (self.to - self.from) * progress
        };
        if self.to != target {
            self.start = Some(now);
            self.from = value;
            self.to = target;
        }
        if value != target {
            window.request_animation_frame();
        }
        value
    }
}

#[derive(Default)]
struct Indicator {
    offset: Pixels,
    last_activity: Option<Instant>,
    over: bool,
    pressed: bool,
    fade: Transition,
    expand: Transition,
    hover: Transition,
    press: Transition,
}

impl Indicator {
    fn paint(
        &mut self,
        bounds: Bounds<Pixels>,
        handle: &ScrollHandle,
        over: bool,
        window: &mut Window,
        cx: &App,
    ) {
        let extent = handle.max_offset().y;
        let height = bounds.size.height;
        if extent <= px(0.) || height <= px(END * 2.) {
            *self = Self::default();
            return;
        }
        let now = Instant::now();
        let offset = -handle.offset().y;
        let motion = base::Theme::global(cx).scrollbar.motion();
        if !window.is_window_active() {
            self.pressed = false;
        }
        let over = over || self.pressed;
        if offset != self.offset || self.over != over {
            self.last_activity = Some(now);
        }
        self.over = over;
        self.offset = offset;
        let visible = over
            || self
                .last_activity
                .is_some_and(|at| now.duration_since(at) < motion.idle());
        let duration = |d| {
            if cx.reduce_motion() {
                Duration::ZERO
            } else {
                d
            }
        };
        // GTK gtk/gtkscrolledwindow.c uses ease-out cubic for visibility.
        // Adwaita changes geometry and colors linearly, independently of it.
        let alpha = self.fade.sample(
            if visible { 1. } else { 0. },
            duration(if visible {
                motion.enter()
            } else {
                motion.exit()
            }),
            true,
            now,
            window,
        );
        let pointer = window.mouse_position().y;
        let mut linear = |state: &mut Transition, on: bool| {
            state.sample(
                if on { 1. } else { 0. },
                duration(motion.expand()),
                false,
                now,
                window,
            )
        };
        let expanded = linear(&mut self.expand, over);
        let length = (height * (height / (height + extent)))
            .max(px(MIN_LENGTH))
            .min(height);
        let y = bounds.top() + (height - length) * (offset / extent).clamp(0., 1.);
        let hover = linear(
            &mut self.hover,
            self.pressed || (over && pointer >= y && pointer <= y + length),
        );
        let press = linear(&mut self.press, self.pressed);
        if alpha <= 0. {
            return;
        }

        let theme = cx.theme();
        let width = px(3. + 5. * expanded);
        let x = bounds.right() - px(4. + 4. * expanded) - width;
        let pill =
            |top, length| Bounds::new(point(x, top + px(END)), size(width, length - px(END * 2.)));
        let radius = width / 2.;
        let trough = pill(bounds.top(), height);
        let thumb = pill(y, length);
        let color = theme.foreground;
        window
            .paint_quad(fill(trough, color.opacity(0.10 * expanded * alpha)).corner_radii(radius));
        window.paint_quad(
            outline(
                thumb.dilate(px(1.)),
                theme.background.opacity((0.35 + 0.25 * expanded) * alpha),
                BorderStyle::Solid,
            )
            .corner_radii(radius + px(1.))
            .border_widths(px(1.)),
        );
        window.paint_quad(
            fill(
                thumb,
                color.opacity((0.20 + 0.20 * hover + 0.20 * press) * alpha),
            )
            .corner_radii(radius),
        );
    }
}

pub(crate) fn vertical(id: &'static str, content: Div, window: &mut Window, cx: &mut App) -> Div {
    let state = window.use_keyed_state(id, cx, |_, _| {
        (
            ScrollHandle::new(),
            Rc::new(RefCell::new(Indicator::default())),
        )
    });
    let (handle, indicator) = state.read(cx).clone();
    let clear = cx.theme().transparent;
    let input = Scrollbar::vertical(&handle)
        .id((ElementId::from(id), "bar"))
        .viewport_from_layout()
        .styles(|s| {
            s.track(|t| t.width(px(HIT_WIDTH)).bg(clear).border_color(clear))
                .thumb(|t| t.bg(clear).inset(px(0.)).min_length(px(MIN_LENGTH)))
        });
    let viewport = v_flex()
        .id((ElementId::from(id), "viewport"))
        .size_full()
        .track_scroll(&handle)
        .overflow_y_scroll()
        .lock_scroll_axis()
        .child(content.flex_none().h_auto().min_h_full());
    let overlay = canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hit, window, cx| {
            let over = hit.is_hovered(window);
            indicator
                .borrow_mut()
                .paint(bounds, &handle, over, window, cx);
            if handle.max_offset().y <= px(0.) {
                return;
            }
            // Mouse events run outside paint. Capture the owner now, while
            // GPUI has a current view, and invalidate it from the callbacks.
            let view_id = window.current_view();
            let down = indicator.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left && hit.is_hovered(window) {
                    down.borrow_mut().pressed = true;
                    cx.notify(view_id);
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase.capture()
                    && event.button == MouseButton::Left
                    && indicator.borrow().pressed
                {
                    indicator.borrow_mut().pressed = false;
                    cx.notify(view_id);
                }
            });
        },
    )
    .absolute()
    .right_0()
    .top_0()
    .bottom_0()
    .w(px(HIT_WIDTH));
    v_flex()
        .relative()
        .w_full()
        .min_h_0()
        .child(viewport)
        .child(div().absolute().inset_0().child(input))
        .child(overlay)
}
