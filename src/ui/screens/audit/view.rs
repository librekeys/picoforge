// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Audit screen rendering.

use crate::ui::components::button::labeled_button;
use crate::ui::components::card::Card;
use crate::ui::components::page_view::{PageView, empty_state};
use crate::ui::models::device::audit;
use crate::ui::screens::audit::view_model::AuditViewModel;
use gpui_kit::component::{ActiveTheme, Icon, StyledExt, Theme, h_flex, v_flex};
use gpui_kit::component::{Disableable, button::ButtonVariants};
use gpui_kit::*;

fn mono(theme: &Theme, s: String) -> AnyElement {
    div()
        .font_family(theme.mono_font_family.clone())
        .text_xs()
        .text_color(theme.muted_foreground)
        .child(s)
        .into_any_element()
}

fn short_hex(bytes: &[u8; 32]) -> String {
    let h = hex::encode(bytes);
    format!("{}…{}", &h[..8], &h[h.len() - 8..])
}

impl AuditViewModel {
    fn entry_row(entry: &audit::AuditEntry, theme: &Theme) -> AnyElement {
        h_flex()
            .gap_3()
            .py_1()
            .text_sm()
            .child(
                div()
                    .w(px(56.))
                    .text_color(theme.muted_foreground)
                    .child(entry.seq.to_string()),
            )
            .child(
                div().w(px(72.)).text_color(theme.muted_foreground).child(
                    rust_i18n::t!(
                        "common.seconds_short",
                        seconds = format!("{:.1}", entry.uptime_s())
                    )
                    .into_owned(),
                ),
            )
            .child(
                div()
                    .w(px(160.))
                    .font_medium()
                    .child(crate::language::device_label(&entry.event_label()).to_owned()),
            )
            .child(
                div()
                    .w(px(40.))
                    .text_color(theme.muted_foreground)
                    .child(entry.aux.to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .font_family(theme.mono_font_family.clone())
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(entry.detail_hex()),
            )
            .into_any_element()
    }

    fn journal_body(&self, theme: &Theme) -> AnyElement {
        let Some(j) = &self.journal else {
            return div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(tr!("audit.read_the_journal_to_view_the"))
                .into_any_element();
        };

        let header = h_flex()
            .gap_3()
            .pb_1()
            .text_xs()
            .font_semibold()
            .text_color(theme.muted_foreground)
            .child(div().w(px(56.)).child(tr!("labels.seq")))
            .child(div().w(px(72.)).child(tr!("labels.uptime")))
            .child(div().w(px(160.)).child(tr!("labels.event")))
            .child(div().w(px(40.)).child(tr!("labels.aux")))
            .child(div().flex_1().child(tr!("labels.detail")));

        let mut rows = vec![header.into_any_element()];
        for e in &j.entries {
            rows.push(Self::entry_row(e, theme));
        }
        if j.entries.is_empty() {
            rows.push(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(tr!("audit.no_live_entries_in_the_window"))
                    .into_any_element(),
            );
        }

        v_flex()
            .gap_2()
            .child(
                v_flex()
                    .gap_1()
                    .child(
                        div().text_sm().child(
                            rust_i18n::t!(
                                "audit.window_entries_folded_into_the_epoch",
                                start = j.start,
                                end = j.seq_next,
                                count = j.entries.len(),
                                folded = j.start
                            )
                            .into_owned(),
                        ),
                    )
                    .child(mono(
                        theme,
                        rust_i18n::t!("labels.epoch", value = short_hex(&j.epoch)).into_owned(),
                    ))
                    .child(mono(
                        theme,
                        rust_i18n::t!("audit.head_chain_ok", value = short_hex(&j.head))
                            .into_owned(),
                    )),
            )
            .child(div().h(px(1.)).bg(theme.border))
            .child(v_flex().gap_0p5().children(rows))
            .into_any_element()
    }

    fn verify_body(&self, theme: &Theme) -> AnyElement {
        let Some(v) = &self.verification else {
            return div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(tr!("audit.verify_a_signed_checkpoint_to_prove"))
                .into_any_element();
        };

        let (label, color) = if v.authentic() {
            (tr!("audit.authentic"), theme.green)
        } else {
            (tr!("audit.not_trusted"), theme.danger_foreground)
        };

        let kv = |k: &str, val: String| {
            v_flex()
                .gap_0p5()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .child(k.to_string()),
                )
                .child(
                    div()
                        .font_family(theme.mono_font_family.clone())
                        .text_xs()
                        .child(val),
                )
        };

        let expected_line = match v.expected_match {
            Some(true) => Some((tr!("audit.pinned_key"), tr!("audit.key_matches").to_owned())),
            Some(false) => Some((tr!("audit.pinned_key"), tr!("audit.mismatch").to_string())),
            None => None,
        };

        let mut col = v_flex()
            .gap_3()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().w(px(10.)).h(px(10.)).rounded_full().bg(color))
                    .child(div().font_semibold().text_color(color).child(label)),
            )
            .child(
                div().text_sm().child(
                    rust_i18n::t!(
                        "audit.signature_chain_head_checkpoint_over_seq",
                        signature = if v.signature_ok {
                            tr!("audit.ok")
                        } else {
                            tr!("audit.invalid")
                        },
                        head = if v.head_matches {
                            tr!("labels.bound")
                        } else {
                            tr!("audit.mismatch_detail")
                        },
                        sequence = v.seq_signed
                    )
                    .into_owned(),
                ),
            )
            .child(kv(tr!("audit.attestation_key"), v.pubkey_hex.clone()))
            .child(kv(
                tr!("audit.fingerprint_pin_later_with_expected_key"),
                v.fingerprint.clone(),
            ));
        if let Some((k, val)) = expected_line {
            col = col.child(kv(k, val));
        }
        col.into_any_element()
    }
}

impl Render for AuditViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = rust_i18n::t!("nav.audit").into_owned();
        let subtitle = rust_i18n::t!("pages.audit").into_owned();

        if let Some((heading, body)) = self.gate(cx).message() {
            let theme = cx.theme();
            return PageView::build(title, subtitle, empty_state(&heading, body, theme), theme)
                .into_any_element();
        }

        let read_btn = labeled_button("audit-read", tr!("audit.read_journal"))
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_read(window, cx)));
        let verify_btn = labeled_button("audit-verify", tr!("audit.verify"))
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_verify(window, cx)));
        let toggle_btn = match self.enabled {
            Some(true) => Some(
                labeled_button("audit-disable", tr!("audit.disable"))
                    .danger()
                    .disabled(self.loading)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_toggle(false, window, cx)),
                    ),
            ),
            Some(false) => Some(
                labeled_button("audit-enable", tr!("audit.enable"))
                    .disabled(self.loading)
                    .on_click(
                        cx.listener(|this, _, window, cx| this.open_toggle(true, window, cx)),
                    ),
            ),
            None => None,
        };

        let theme = cx.theme();
        let journal_body = self.journal_body(theme);
        let verify_body = self.verify_body(theme);

        let (dot, status_text) = match self.enabled {
            Some(true) => (
                theme.green,
                tr!("audit.on_recording_security_events_to_the"),
            ),
            Some(false) => (
                theme.muted_foreground,
                tr!("audit.off_journalling_is_opt_in_nothing"),
            ),
            None => (theme.muted_foreground, tr!("audit.reading_status")),
        };
        let status_body = h_flex()
            .gap_2()
            .items_center()
            .child(div().w(px(10.)).h(px(10.)).rounded_full().bg(dot))
            .child(div().text_sm().child(status_text.to_string()));
        let status_card = {
            let mut c = Card::new()
                .title(tr!("audit.journalling"))
                .description(tr!("audit.turn_the_tamper_evident_journal_on"))
                .icon(Icon::default().path("icons/book-open.svg"));
            if let Some(btn) = toggle_btn {
                c = c.header_right(btn);
            }
            c.child(status_body)
        };

        let journal_card = Card::new()
            .title(tr!("audit.audit_journal"))
            .description(tr!("audit.hash_chained_security_events_boots_fido"))
            .icon(Icon::default().path("icons/scroll-text.svg"))
            .header_right(read_btn)
            .child(journal_body);

        let verify_card = Card::new()
            .title(tr!("audit.checkpoint_verification"))
            .description(tr!("audit.devk_signed_proof_of_authenticity_and"))
            .icon(Icon::default().path("icons/shield-check.svg"))
            .header_right(verify_btn)
            .child(verify_body);

        let content = v_flex()
            .gap_6()
            .child(status_card)
            .child(journal_card)
            .child(verify_card);
        PageView::build(title, subtitle, content, theme).into_any_element()
    }
}
