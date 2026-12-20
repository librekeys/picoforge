//! Attestation screen rendering.

use crate::ui::components::button::{action_button, labeled_button, refresh_button};
use crate::ui::components::card::{Card, action_row, setting_rows};
use crate::ui::components::page_view::{PageView, empty_state};
use crate::ui::screens::attestation::view_model::AttestationViewModel;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

impl Render for AttestationViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = rust_i18n::t!("nav.attestation").into_owned();
        let subtitle = rust_i18n::t!("pages.attestation").into_owned();

        if let Some((heading, body)) = self.gate(cx).message() {
            let theme = cx.theme();
            return PageView::build(title, subtitle, empty_state(&heading, body, theme), theme)
                .into_any_element();
        }

        let status = self.status.clone();
        let installed = status.as_ref().map(|s| s.installed).unwrap_or(false);
        let theme = cx.theme();

        let refresh_btn = refresh_button("att-refresh")
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        let import_btn = labeled_button("att-import", if installed { "Replace" } else { "Import" })
            .when(installed, |b| b.danger())
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_import(window, cx)));
        let clear_btn = action_button("att-clear")
            .label("Remove")
            .danger()
            .disabled(self.loading || !installed)
            .on_click(cx.listener(|this, _, window, cx| this.open_clear(window, cx)));

        let status_card = {
            let body = match &status {
                Some(s) => {
                    let mut col = v_flex().gap_2().child(
                        h_flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_color(if s.installed {
                                        theme.green
                                    } else {
                                        theme.muted_foreground
                                    })
                                    .child("●"),
                            )
                            .child(div().text_sm().child(if s.installed {
                                "Org attestation installed"
                            } else {
                                "Not installed — self-signed device certificate in use"
                            })),
                    );
                    if let Some(h) = &s.chain_hash {
                        col = col.child(
                            v_flex()
                                .gap_0p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child("Chain hash"),
                                )
                                .child(
                                    div()
                                        .font_family(theme.mono_font_family.clone())
                                        .text_xs()
                                        .child(h.clone()),
                                ),
                        );
                    }
                    col.into_any_element()
                }
                None => div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("Reading attestation state…")
                    .into_any_element(),
            };
            Card::new()
                .title("Attestation status")
                .description("Whether an org attestation key + chain is installed")
                .icon(Icon::default().path("icons/building-2.svg"))
                .header_right(refresh_btn)
                .child(body)
        };

        let actions_card = Card::new()
            .title("Manage")
            .description("Provision or remove the org attestation")
            .icon(Icon::default().path("icons/shield-check.svg"))
            .child(setting_rows(
                [
                    action_row(
                        "Import key + chain",
                        "P-256 key (PEM/DER) and certificate chain (PIN or touch)",
                        import_btn,
                        theme,
                    ),
                    action_row(
                        "Remove attestation",
                        "Revert to the self-signed device certificate",
                        clear_btn,
                        theme,
                    ),
                ],
                theme,
            ));

        let content = v_flex().gap_6().child(status_card).child(actions_card);
        PageView::build(title, subtitle, content, theme).into_any_element()
    }
}
