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
            .label("Clear from screen")
            .on_click(cx.listener(|this, _, _, cx| this.clear_exported(cx)));

        Card::new()
            .title("Recovery phrase")
            .description("Shown once — write it down now, then seal the window")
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
                            .child("Anyone with this phrase can clone your FIDO identity. Store it offline; never paste it into a website."),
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
            .label("Export seed")
            .danger()
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_export(window, cx)));
        let seal_btn = labeled_button("bk-seal", "Seal window")
            .danger()
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_finalize(window, cx)));
        let restore_btn = action_button("bk-restore")
            .label("Restore seed")
            .danger()
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_restore(window, cx)));

        let status_card = {
            let body = match status {
                Some(s) => {
                    let yn = |b: bool| if b { "yes" } else { "no" };
                    let export_state = if s.sealed {
                        "sealed (export refused until a factory reset)"
                    } else if s.has_seed {
                        "open — seed can be exported once"
                    } else {
                        "no seed present"
                    };
                    v_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .child(format!("Seed present: {}", yn(s.has_seed))),
                        )
                        .child(
                            div()
                                .text_sm()
                                .child(format!("Export window: {export_state}")),
                        )
                        .into_any_element()
                }
                None => div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("Reading backup state…")
                    .into_any_element(),
            };
            Card::new()
                .title("Backup status")
                .description("Whether a seed is present and the export window is open")
                .icon(Icon::default().path("icons/cpu.svg"))
                .header_right(refresh_btn)
                .child(body)
        };

        let export_card = Card::new()
            .title("Export")
            .description("Reveal the seed as a 24-word phrase, then seal the window")
            .icon(Icon::default().path("icons/lock-open.svg"))
            .child(setting_rows(
                [
                    action_row(
                        "Export seed",
                        "Show the recovery phrase (offline; PIN or touch)",
                        export_btn,
                        theme,
                    ),
                    action_row(
                        "Seal export window",
                        "Refuse further exports until a factory reset",
                        seal_btn,
                        theme,
                    ),
                ],
                theme,
            ));

        let restore_card = Card::new()
            .title("Restore")
            .description("Install a seed from a 24-word phrase")
            .icon(Icon::default().path("icons/lock.svg"))
            .child(action_row(
                "Restore seed",
                "Replace the FIDO identity from a recovery phrase",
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
