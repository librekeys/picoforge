//! Lock screen rendering.

use crate::ui::components::button::{PFButton, action_button, refresh_button};
use crate::ui::components::card::{Card, action_row, setting_rows};
use crate::ui::components::page_view::{PageView, empty_state};
use crate::ui::screens::lock::view_model::LockViewModel;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, h_flex, v_flex};
use gpui_kit::*;

impl LockViewModel {
    fn lock_key_card(&self, phrase: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let copy = {
            let p = phrase.to_string();
            PFButton::new("Copy")
                .id("lk-copy")
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(p.clone()));
                }))
        };
        let clear = PFButton::new("Clear from screen")
            .id("lk-clear")
            .on_click(cx.listener(|this, _, _, cx| this.clear_lock_key(cx)));

        Card::new()
            .title("Lock key")
            .description("Shown once — you need it to unlock after every power-cycle")
            .icon(Icon::default().path("icons/key-round.svg"))
            .header_right(h_flex().gap_2().child(copy).child(clear))
            .child(
                v_flex()
                    .gap_3()
                    .child(
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(theme.warning)
                            .text_color(theme.warning_foreground)
                            .text_sm()
                            .child("Lose this and the only recovery is a FIDO factory reset, which destroys this identity. Store it offline."),
                    )
                    .child(
                        div()
                            .p_4()
                            .rounded_lg()
                            .border_1()
                            .border_color(theme.border)
                            .font_family(theme.mono_font_family.clone())
                            .text_sm()
                            .child(phrase.to_string()),
                    ),
            )
            .into_any_element()
    }
}

impl Render for LockViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        const TITLE: &str = "Lock";
        const SUBTITLE: &str = "At-rest soft-lock of the FIDO seed.";

        if let Some((heading, body)) = self.gate(cx).message() {
            let theme = cx.theme();
            return PageView::build(TITLE, SUBTITLE, empty_state(heading, body, theme), theme)
                .into_any_element();
        }

        let status = self.status;
        let locked = status.map(|s| s.locked).unwrap_or(false);
        let lock_key = self.lock_key.clone();
        let lock_key_card = lock_key.map(|p| self.lock_key_card(&p, cx));
        let theme = cx.theme();

        let refresh_btn = refresh_button("lk-refresh")
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        let enable_btn = action_button("lk-enable")
            .label("Engage lock")
            .danger()
            .disabled(self.loading || locked)
            .on_click(cx.listener(|this, _, window, cx| this.open_enable(window, cx)));
        let unlock_btn = PFButton::new("Unlock")
            .id("lk-unlock")
            .disabled(self.loading || !locked)
            .on_click(cx.listener(|this, _, window, cx| this.open_unlock(window, cx)));
        let disable_btn = PFButton::new("Disable lock")
            .id("lk-disable")
            .disabled(self.loading || !locked)
            .on_click(cx.listener(|this, _, window, cx| this.open_disable(window, cx)));

        let status_card = {
            let body =
                match status {
                    Some(s) => {
                        let state = if s.locked {
                            if s.unlocked {
                                "locked, unlocked for this power-cycle"
                            } else {
                                "locked — unlock before any FIDO login"
                            }
                        } else {
                            "not locked (plaintext seed)"
                        };
                        let (dot, color) = if s.locked && !s.unlocked {
                            ("●", theme.danger_foreground)
                        } else if s.locked {
                            ("●", theme.green)
                        } else {
                            ("●", theme.muted_foreground)
                        };
                        v_flex()
                            .gap_2()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .items_center()
                                    .child(div().text_color(color).child(dot))
                                    .child(div().text_sm().child(format!("State: {state}"))),
                            )
                            .child(div().text_sm().text_color(theme.muted_foreground).child(
                                format!("Seed present: {}", if s.has_seed { "yes" } else { "no" }),
                            ))
                            .into_any_element()
                    }
                    None => div()
                        .text_sm()
                        .text_color(theme.muted_foreground)
                        .child("Reading lock state…")
                        .into_any_element(),
                };
            Card::new()
                .title("Lock status")
                .description("Whether the seed is wrapped at rest")
                .icon(Icon::default().path("icons/lock.svg"))
                .header_right(refresh_btn)
                .child(body)
        };

        let actions_card = Card::new()
            .title("Actions")
            .description("Engage, unlock, or disable the at-rest lock")
            .icon(Icon::default().path("icons/lock-open.svg"))
            .child(setting_rows(
                [
                    action_row(
                        "Engage lock",
                        "Wrap the seed and reveal a new lock key (PIN + touch)",
                        enable_btn,
                        theme,
                    ),
                    action_row(
                        "Unlock",
                        "Load the seed for this power-cycle (lock key)",
                        unlock_btn,
                        theme,
                    ),
                    action_row(
                        "Disable lock",
                        "Restore the plaintext seed (lock key + PIN)",
                        disable_btn,
                        theme,
                    ),
                ],
                theme,
            ));

        let content = v_flex()
            .gap_6()
            .child(status_card)
            .children(lock_key_card)
            .child(actions_card);

        PageView::build(TITLE, SUBTITLE, content, theme).into_any_element()
    }
}
