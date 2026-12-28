// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Backup screen rendering.

use crate::ui::components::button::{action_button, labeled_button, refresh_button};
use crate::ui::components::card::{Card, action_row, setting_rows};
use crate::ui::components::page_view::{PageView, empty_state};
use crate::ui::screens::backup::view_model::BackupViewModel;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, h_flex, v_flex};
use gpui_kit::*;

impl BackupViewModel {
    fn exported_card(&self, phrase: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme();
        let copy = {
            let p = phrase.to_string();
            action_button("bk-copy")
                .label(rust_i18n::t!("common.copy").into_owned())
                .on_click(cx.listener(move |_, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(p.clone()));
                }))
        };
        let clear = action_button("bk-clear")
            .label(tr!("backup.clear_from_screen"))
            .on_click(cx.listener(|this, _, _, cx| this.clear_exported(cx)));

        Card::new()
            .title(tr!("backup.recovery_phrase"))
            .description(tr!("backup.shown_once_write_it_down_now"))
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
                            .child(tr!("backup.anyone_with_this_phrase_can_clone")),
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

impl Render for BackupViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = rust_i18n::t!("nav.backup").into_owned();
        let subtitle = rust_i18n::t!("pages.backup").into_owned();

        if let Some((heading, body)) = self.gate(cx).message() {
            let theme = cx.theme();
            return PageView::build(title, subtitle, empty_state(&heading, body, theme), theme)
                .into_any_element();
        }

        let status = self.status;
        let exported = self.exported.clone();

        let exported_card = exported.map(|p| self.exported_card(&p, cx));
        let theme = cx.theme();

        let refresh_btn = refresh_button("bk-refresh")
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        let export_btn = action_button("bk-export")
            .label(tr!("backup.export_seed"))
            .danger()
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_export(window, cx)));
        let seal_btn = labeled_button("bk-seal", tr!("backup.seal_window"))
            .danger()
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_finalize(window, cx)));
        let restore_btn = action_button("bk-restore")
            .label(tr!("backup.restore_seed"))
            .danger()
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_restore(window, cx)));

        let status_card = {
            let body = match status {
                Some(s) => {
                    let yn = |b: bool| {
                        if b {
                            tr!("labels.yes")
                        } else {
                            tr!("labels.no")
                        }
                    };
                    let export_state = if s.sealed {
                        tr!("backup.sealed_export_refused_until_a_factory")
                    } else if s.has_seed {
                        tr!("backup.open_seed_can_be_exported_once")
                    } else {
                        tr!("backup.no_seed_present")
                    };
                    v_flex()
                        .gap_2()
                        .child(
                            div().text_sm().child(
                                rust_i18n::t!("backup.seed_present", value = yn(s.has_seed))
                                    .into_owned(),
                            ),
                        )
                        .child(
                            div().text_sm().child(
                                rust_i18n::t!(
                                    "backup.export_window_export_state",
                                    export_state = export_state
                                )
                                .into_owned(),
                            ),
                        )
                        .into_any_element()
                }
                None => div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(tr!("backup.reading_backup_state"))
                    .into_any_element(),
            };
            Card::new()
                .title(tr!("backup.backup_status"))
                .description(tr!("backup.whether_a_seed_is_present_and"))
                .icon(Icon::default().path("icons/cpu.svg"))
                .header_right(refresh_btn)
                .child(body)
        };

        let export_card = Card::new()
            .title(tr!("backup.export"))
            .description(tr!("backup.reveal_the_seed_as_a_24"))
            .icon(Icon::default().path("icons/lock-open.svg"))
            .child(setting_rows(
                [
                    action_row(
                        tr!("backup.export_seed"),
                        tr!("backup.show_the_recovery_phrase_offline_pin"),
                        export_btn,
                        theme,
                    ),
                    action_row(
                        tr!("backup.seal_export_window"),
                        tr!("backup.refuse_further_exports_until_a_factory"),
                        seal_btn,
                        theme,
                    ),
                ],
                theme,
            ));

        let restore_card = Card::new()
            .title(tr!("shell.restore"))
            .description(tr!("backup.install_a_seed_from_a_24"))
            .icon(Icon::default().path("icons/lock.svg"))
            .child(action_row(
                tr!("backup.restore_seed"),
                tr!("backup.replace_the_fido_identity_from_a"),
                restore_btn,
                theme,
            ));

        let content = v_flex()
            .gap_6()
            .child(status_card)
            .children(exported_card)
            .child(export_card)
            .child(restore_card);

        PageView::build(title, subtitle, content, theme).into_any_element()
    }
}
