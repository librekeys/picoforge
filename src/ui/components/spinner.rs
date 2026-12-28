// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Adwaita's indeterminate activity indicator, painted at the current scale.

use gpui_kit::*;
use std::f32::consts::{PI, TAU};
use std::time::Duration;

// GNOME/libadwaita, src/adw-spinner-paintable.c. The rotation and the
// growing/shrinking arc meet at the same phase every 53 revolutions.
const TURNS: u64 = 53;
const TURN_MS: u64 = 1200;

fn arc(turns: f32) -> (f32, f32) {
    // 40 expansion cycles span 53 turns. Reduce each phase before
    // converting to radians so the final frame matches the first.
    let phase = (turns * 40. / TURNS as f32).fract() * 2.65;
    let ease = |t: f32| 0.5 - 0.5 * (PI * t.clamp(0., 1.)).cos();
    let base = TAU * turns.fract() + PI * (0.35 - phase * 0.9 / 2.65);
    let tail = base + PI * 0.885 * ease((phase - 0.4) / 1.35);
    let head = base + PI * (0.015 + 0.885 * ease(phase / 1.1));
    (tail, head)
}

#[derive(IntoElement)]
pub(crate) struct Spinner;

impl RenderOnce for Spinner {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let frame = |container: Div, turns| {
            container.child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let color = window.text_style().color;
                        let width = bounds.size.width / 8.;
                        let radius = (bounds.size.width - width) / 2.;
                        let center = bounds.center();
                        let at = |r: f32| center + point(radius * r.cos(), radius * r.sin());
                        window.paint_quad(
                            outline(bounds, color.opacity(0.15), BorderStyle::Solid)
                                .corner_radii(bounds.size.width / 2.)
                                .border_widths(width),
                        );
                        let (tail, head) = arc(turns);
                        let mut stroke = PathBuilder::stroke(width);
                        stroke.move_to(at(tail));
                        stroke.arc_to(point(radius, radius), px(0.), false, true, at(head));
                        if let Ok(path) = stroke.build() {
                            window.paint_path(path, color);
                        }
                        for end in [tail, head] {
                            let dot = Bounds::centered_at(at(end), size(width, width));
                            window.paint_quad(fill(dot, color).corner_radii(width / 2.));
                        }
                    },
                )
                .size_full(),
            )
        };
        let container = div().size_4().flex_shrink_0();
        if cx.reduce_motion() {
            return frame(container, 0.375).into_any_element();
        }
        container
            .with_animation(
                "activity",
                Animation::new(Duration::from_millis(TURN_MS * TURNS)).repeat(),
                move |container, t| frame(container, TURNS as f32 * t),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{PI, TURNS, arc};

    #[test]
    fn arc_stays_positive_and_loops_without_a_jump() {
        for i in 0..=5300 {
            let (tail, head) = arc(i as f32 / 100.);
            assert!(head > tail && head - tail < PI);
        }
        let (tail, head) = arc(0.);
        let (end_tail, end_head) = arc(TURNS as f32);
        assert!((end_tail.cos() - tail.cos()).abs() < 0.0001);
        assert!((end_head.sin() - head.sin()).abs() < 0.0001);
    }
}
