//! PIV screen rendering.

use crate::ui::components::button::{action_button, labeled_button, refresh_button};
use crate::ui::components::card::{Card, action_row, setting_rows};
use crate::ui::components::page_view::{PageView, empty_state};
use crate::ui::models::device::piv;
use crate::ui::screens::piv::view_model::PivViewModel;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, StyledExt, Theme, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

fn kv(label: &str, value: String, theme: &Theme) -> impl IntoElement {
    v_flex()
        .gap_1()
        .child(
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(label.to_string()),
        )
        .child(div().text_sm().font_medium().child(value))
}

fn origin_label(o: u8) -> &'static str {
    match o {
        piv::ORIGIN_GENERATED => "generated",
        piv::ORIGIN_IMPORTED => "imported",
        _ => "?",
    }
}

impl PivViewModel {
    fn render_slot_row(&self, s: piv::SlotStatus, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let slot = s.slot;
        let has_key = s.meta.is_some();
        let is_generated = s
            .meta
            .map(|m| m.origin == piv::ORIGIN_GENERATED)
            .unwrap_or(false);
        let status_text = match s.meta {
            Some(m) => format!("{} · {}", piv::algo_label(m.algo), origin_label(m.origin)),
            None => "Empty".to_string(),
        };
        let cert = if s.has_cert { " · certificate" } else { "" };
        let d = self.loading;

        macro_rules! btn {
            ($id:expr, $label:expr, $method:ident, $danger:expr) => {
                labeled_button(format!("{}-{slot:02x}", $id), $label)
                    .when($danger, |b| b.danger())
                    .disabled(d)
                    .on_click(
                        cx.listener(move |this, _, window, cx| this.$method(slot, window, cx)),
                    )
                    .into_any_element()
            };
        }

        let mut btns: Vec<AnyElement> = vec![
            labeled_button(
                format!("gen-{slot:02x}"),
                if has_key { "Regenerate" } else { "Generate" },
            )
            .when(has_key || s.has_cert, |b| b.danger())
            .disabled(d)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_generate_dialog(slot, window, cx);
            }))
            .into_any_element(),
            btn!("impk", "Import key", open_import_key, has_key || s.has_cert),
            btn!("impc", "Import cert", open_import_cert, s.has_cert),
        ];
        if s.has_cert {
            btns.push(btn!("exp", "Export cert", open_export_cert, false));
        }
        if is_generated {
            btns.push(btn!("att", "Attest", open_attest, false));
        }
        if has_key {
            btns.push(btn!("mv", "Move", open_move_key, true));
        }
        if s.has_cert {
            btns.push(btn!("delc", "Delete cert", open_delete_cert, true));
        }
        if has_key {
            btns.push(
                labeled_button(SharedString::from(format!("delk-{slot:02x}")), "Delete key")
                    .danger()
                    .disabled(d)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_delete_key(slot, window, cx);
                    }))
                    .into_any_element(),
            );
        }

        v_flex()
            .gap_3()
            .py_3()
            .child(
                v_flex()
                    .gap_0p5()
                    .child(div().font_medium().child(piv::slot_label(slot)))
                    .child(
                        div()
                            .text_sm()
                            .text_color(if has_key {
                                theme.foreground
                            } else {
                                theme.muted_foreground
                            })
                            .child(format!("{status_text}{cert}")),
                    ),
            )
            .child(h_flex().gap_2().flex_wrap().children(btns))
            .into_any_element()
    }
}

impl Render for PivViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = "PIV";
        let subtitle = rust_i18n::t!("pages.piv").into_owned();

        if let Some((heading, body)) = self.gate(cx).message() {
            let theme = cx.theme();
            return PageView::build(title, subtitle, empty_state(&heading, body, theme), theme)
                .into_any_element();
        }

        let info = self.info.clone();
        let slots = info.as_ref().map(|i| i.slots.clone()).unwrap_or_default();

        // Slot rows (mutable cx).
        let mut slot_rows = Vec::new();
        for s in slots {
            slot_rows.push(self.render_slot_row(s, cx));
        }

        // Buttons.
        let theme = cx.theme();
        let refresh_btn = refresh_button("piv-refresh")
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        let change_pin_btn =
            labeled_button("piv-change-pin", rust_i18n::t!("pin.change").into_owned()).on_click(
                cx.listener(|this, _, window, cx| this.open_change_pin(false, window, cx)),
            );
        let change_puk_btn = labeled_button("piv-change-puk", "Change PUK")
            .on_click(cx.listener(|this, _, window, cx| this.open_change_pin(true, window, cx)));
        let unblock_btn = labeled_button("piv-unblock", "Unblock PIN")
            .on_click(cx.listener(|this, _, window, cx| this.open_unblock_pin(window, cx)));
        let retries_btn = labeled_button("piv-retries", "Set retries")
            .danger()
            .on_click(cx.listener(|this, _, window, cx| this.open_set_retries(window, cx)));
        let mgm_btn = labeled_button("piv-mgm", "Change key")
            .danger()
            .on_click(cx.listener(|this, _, window, cx| this.open_change_mgm(window, cx)));
        let reset_btn = action_button("piv-reset")
            .label("Reset PIV applet")
            .danger()
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_reset_dialog(window, cx)));

        // Card information.
        let info_card = {
            let body = match &info {
                Some(i) => {
                    let pin = i
                        .pin
                        .map(|p| {
                            format!(
                                "{}/{}{}",
                                p.left,
                                p.total,
                                if p.is_default { " (default)" } else { "" }
                            )
                        })
                        .unwrap_or_else(|| "—".into());
                    let puk = i
                        .puk
                        .map(|p| {
                            format!(
                                "{}/{}{}",
                                p.left,
                                p.total,
                                if p.is_default { " (default)" } else { "" }
                            )
                        })
                        .unwrap_or_else(|| "—".into());
                    let mgm = format!(
                        "{}{}",
                        piv::algo_label(i.mgm_algo),
                        if i.mgm_default { " (default)" } else { "" }
                    );
                    div()
                        .grid()
                        .grid_cols(2)
                        .gap_4()
                        .child(kv(
                            "Firmware",
                            format!("{}.{}.{}", i.version[0], i.version[1], i.version[2]),
                            theme,
                        ))
                        .child(kv("Serial", i.serial.to_string(), theme))
                        .child(kv("PIN tries", pin, theme))
                        .child(kv("PUK tries", puk, theme))
                        .child(kv("Management key", mgm, theme))
                        .into_any_element()
                }
                None => div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("Reading card…")
                    .into_any_element(),
            };
            Card::new()
                .title("Card information")
                .description("PIV card status")
                .icon(Icon::default().path("icons/cpu.svg"))
                .header_right(refresh_btn)
                .child(body)
        };

        let slots_card = Card::new()
            .title("Key slots")
            .description("Certificate slots 9A / 9C / 9D / 9E")
            .icon(Icon::default().path("icons/key.svg"))
            .child(setting_rows(slot_rows, theme));

        let pin_card = Card::new()
            .title("PIN & PUK")
            .description("Manage the PIV PIN and PUK")
            .icon(Icon::default().path("icons/lock.svg"))
            .child(setting_rows(
                [
                    action_row("PIN", "Change the 6–8 digit PIV PIN", change_pin_btn, theme),
                    action_row("PUK", "Change the PIN Unblock Key", change_puk_btn, theme),
                    action_row(
                        "Unblock",
                        "Reset a blocked PIN using the PUK",
                        unblock_btn,
                        theme,
                    ),
                    action_row(
                        "Retry limits",
                        "Set PIN/PUK retries (resets both to defaults)",
                        retries_btn,
                        theme,
                    ),
                ],
                theme,
            ));

        let mgm_card = Card::new()
            .title("Management key")
            .description("The key that authorises key and certificate changes")
            .icon(Icon::default().path("icons/key-round.svg"))
            .child(action_row(
                "Management key",
                "Change the PIV management key",
                mgm_btn,
                theme,
            ));

        let reset_card = Card::new()
            .title("Reset")
            .description("Erase all PIV keys and certificates")
            .icon(Icon::default().path("icons/trash.svg"))
            .child(action_row(
                "Factory reset PIV",
                "Blocks PIN+PUK then wipes everything. Cannot be undone.",
                reset_btn,
                theme,
            ));

        let content = v_flex()
            .gap_6()
            .child(info_card)
            .child(slots_card)
            .child(pin_card)
            .child(mgm_card)
            .child(reset_card);

        PageView::build(title, subtitle, content, theme).into_any_element()
    }
}
