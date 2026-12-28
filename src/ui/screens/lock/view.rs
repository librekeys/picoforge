// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Lock screen rendering.

use crate::ui::components::button::{action_button, labeled_button, refresh_button};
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
            labeled_button("lk-copy", tr!("gpui_component.Input.Copy")).on_click(cx.listener(
                move |_, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(p.clone()));
                },
            ))
        };
        let clear = labeled_button("lk-clear", tr!("backup.clear_from_screen"))
            .on_click(cx.listener(|this, _, _, cx| this.clear_lock_key(cx)));

        Card::new()
            .title(tr!("lock.lock_key"))
            .description(tr!("lock.shown_once_you_need_it_to"))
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
                            .child(tr!("lock.lose_this_and_the_only_recovery")),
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
        let title = rust_i18n::t!("nav.lock").into_owned();
        let subtitle = rust_i18n::t!("pages.lock").into_owned();

        if let Some((heading, body)) = self.gate(cx).message() {
            let theme = cx.theme();
            return PageView::build(title, subtitle, empty_state(&heading, body, theme), theme)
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
            .label(tr!("lock.engage_lock"))
            .danger()
            .disabled(self.loading || locked)
            .on_click(cx.listener(|this, _, window, cx| this.open_enable(window, cx)));
        let unlock_btn = labeled_button("lk-unlock", tr!("accounts.unlock"))
            .disabled(self.loading || !locked)
            .on_click(cx.listener(|this, _, window, cx| this.open_unlock(window, cx)));
        let disable_btn = labeled_button("lk-disable", tr!("lock.disable_lock"))
            .danger()
            .disabled(self.loading || !locked)
            .on_click(cx.listener(|this, _, window, cx| this.open_disable(window, cx)));

        let status_card = {
            let body = match status {
                Some(s) => {
                    let state = if s.locked {
                        if s.unlocked {
                            tr!("lock.locked_unlocked_for_this_power_cycle")
                        } else {
                            tr!("lock.locked_unlock_before_any_fido_login")
                        }
                    } else {
                        tr!("lock.not_locked_plaintext_seed")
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
                                .child(div().text_sm().child(
                                    rust_i18n::t!("lock.state_state", state = state).into_owned(),
                                )),
                        )
                        .child(
                            div().text_sm().text_color(theme.muted_foreground).child(
                                rust_i18n::t!(
                                    "backup.seed_present",
                                    value = if s.has_seed {
                                        tr!("labels.yes")
                                    } else {
                                        tr!("labels.no")
                                    }
                                )
                                .into_owned(),
                            ),
                        )
                        .into_any_element()
                }
                None => div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(tr!("lock.reading_lock_state"))
                    .into_any_element(),
            };
            Card::new()
                .title(tr!("lock.lock_status"))
                .description(tr!("lock.whether_the_seed_is_wrapped_at"))
                .icon(Icon::default().path("icons/lock.svg"))
                .header_right(refresh_btn)
                .child(body)
        };

        let actions_card = Card::new()
            .title(tr!("lock.actions"))
            .description(tr!("lock.engage_unlock_or_disable_the_at"))
            .icon(Icon::default().path("icons/lock-open.svg"))
            .child(setting_rows(
                [
                    action_row(
                        tr!("lock.engage_lock"),
                        tr!("lock.wrap_the_seed_and_reveal_a"),
                        enable_btn,
                        theme,
                    ),
                    action_row(
                        tr!("accounts.unlock"),
                        tr!("lock.load_the_seed_for_this_power"),
                        unlock_btn,
                        theme,
                    ),
                    action_row(
                        tr!("lock.disable_lock"),
                        tr!("lock.restore_the_plaintext_seed_lock_key"),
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

        PageView::build(title, subtitle, content, theme).into_any_element()
    }
}
