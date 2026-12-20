//! Accounts (OATH) screen rendering.

use crate::ui::components::button::{
    action_button, icon_button, labeled_button, outlined_button, refresh_button,
};
use crate::ui::components::card::{Card, setting_rows};
use crate::ui::components::page_view::{PageView, empty_state};
use crate::ui::models::device::oath;
use crate::ui::screens::accounts::view_model::AccountsViewModel;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::{ActiveTheme, Disableable, Icon, StyledExt, h_flex, v_flex};
use gpui_kit::*;

/// Split a numeric code into two halves for readability ("123 456").
fn format_code(code: &str) -> String {
    if code.len() >= 6 {
        let mid = code.len() / 2;
        format!("{} {}", &code[..mid], &code[mid..])
    } else {
        code.to_string()
    }
}

fn seconds_left(now: u64, period: u32) -> u32 {
    let p = period.max(1) as u64;
    (p - (now % p)) as u32
}

impl AccountsViewModel {
    fn render_account_row(
        &self,
        acc: &oath::Account,
        now: u64,
        can_rename: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let theme = cx.theme();
        let issuer = acc.issuer.clone().unwrap_or_default();
        let account = acc.account.clone();
        let id = acc.id.clone();
        let period = acc.period;

        let (primary, secondary) = if issuer.is_empty() {
            (account.clone(), String::new())
        } else {
            (issuer, account)
        };

        let identity = v_flex()
            .gap_0p5()
            .child(div().font_medium().child(primary))
            .child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(secondary),
            );

        let acc_for_rename = acc.clone();
        let rename_btn = can_rename.then(|| {
            icon_button(
                SharedString::from(format!("ren-{id}")),
                "icons/tag.svg",
                "Rename Account",
            )
            .ghost()
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_rename_dialog(&acc_for_rename, window, cx);
            }))
        });
        let acc_for_delete = acc.clone();
        let delete_btn = icon_button(
            SharedString::from(format!("del-{id}")),
            "icons/trash-2.svg",
            "Delete Account",
        )
        .danger()
        .on_click(cx.listener(move |this, _, window, cx| {
            this.open_delete_dialog(&acc_for_delete, window, cx);
        }));

        let right = match &acc.state {
            oath::CodeState::Code { value, period: p } => {
                let code = value.clone();
                let rem = seconds_left(now, *p);
                let copy_code = code.clone();
                h_flex()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .font_family(theme.mono_font_family.clone())
                            .text_xl()
                            .text_color(theme.foreground)
                            .child(format_code(&code)),
                    )
                    .child(
                        div()
                            .w_8()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{rem}s")),
                    )
                    .child(
                        icon_button(
                            SharedString::from(format!("copy-{id}")),
                            "icons/copy.svg",
                            "Copy Code",
                        )
                        .ghost()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.copy_code(copy_code.clone(), cx);
                        })),
                    )
                    .children(rename_btn)
                    .child(delete_btn)
            }
            oath::CodeState::Hotp => h_flex()
                .gap_3()
                .items_center()
                .child(
                    outlined_button(SharedString::from(format!("calc-{id}")))
                        .label(rust_i18n::t!("common.generate").into_owned())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.calculate(id.clone(), period, cx);
                        })),
                )
                .children(rename_btn)
                .child(delete_btn),
            oath::CodeState::Touch => h_flex()
                .gap_3()
                .items_center()
                .child(
                    outlined_button(SharedString::from(format!("touch-{id}")))
                        .label("Touch to reveal")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.calculate(id.clone(), period, cx);
                        })),
                )
                .children(rename_btn)
                .child(delete_btn),
        };

        h_flex()
            .justify_between()
            .items_center()
            .flex_wrap()
            .gap_2()
            .py_3()
            .child(identity)
            .child(right)
            .into_any_element()
    }
}

impl Render for AccountsViewModel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = rust_i18n::t!("nav.accounts").into_owned();
        let subtitle = rust_i18n::t!("pages.accounts").into_owned();

        let device = self.device.read(cx);
        if (device.loading && device.status.is_none())
            || (self.loading && !self.loaded && !self.needs_password)
        {
            return PageView::build(title, subtitle, "Reading accounts…", cx.theme())
                .into_any_element();
        }

        if let Some((heading, body)) = self.gate(cx).message() {
            let theme = cx.theme();
            return PageView::build(title, subtitle, empty_state(&heading, body, theme), theme)
                .into_any_element();
        }

        if self.needs_password && !self.loaded {
            let unlock = labeled_button("unlock-oath", "Unlock")
                .primary()
                .on_click(cx.listener(|this, _, window, cx| this.open_unlock_dialog(window, cx)));
            let theme = cx.theme();
            let card = Card::new()
                .title(rust_i18n::t!("nav.accounts").into_owned())
                .description("Password-protected")
                .icon(Icon::default().path("icons/key.svg"))
                .child(
                    v_flex()
                        .items_center()
                        .justify_center()
                        .gap_3()
                        .py_6()
                        .child(
                            div()
                                .font_semibold()
                                .child("Accounts are password-protected"),
                        )
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child("Enter the OATH password to view your codes."),
                        )
                        .child(unlock),
                );
            return PageView::build(title, subtitle, card, theme).into_any_element();
        }

        // Build rows first (mutable cx), then the chrome.
        let accounts = self.accounts.clone();
        let now = self.now;
        let can_rename = self
            .device
            .read(cx)
            .oath_features()
            .map(|f| f.rename)
            .unwrap_or(false);
        let mut rows = Vec::with_capacity(accounts.len());
        for acc in &accounts {
            rows.push(self.render_account_row(acc, now, can_rename, cx));
        }

        let password_label = if self.password_is_set() {
            "Change password"
        } else {
            "Set password"
        };
        let theme = cx.theme();
        let password_btn = labeled_button("oath-password", password_label)
            .danger()
            .disabled(self.loading || !self.loaded)
            .on_click(cx.listener(|this, _, window, cx| this.open_password_dialog(window, cx)));
        let refresh_btn = refresh_button("refresh-oath")
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)));
        let add_btn = labeled_button("add-account", "Add account")
            .primary()
            .disabled(self.loading || !self.loaded)
            .on_click(cx.listener(|this, _, window, cx| this.open_add_dialog(window, cx)));
        let reset_btn = action_button("reset-oath")
            .label("Reset OATH applet")
            .danger()
            .disabled(self.loading)
            .on_click(cx.listener(|this, _, window, cx| this.open_reset_dialog(window, cx)));

        let remove_password = self.password_is_set().then(|| {
            labeled_button("remove-oath-password", "Remove password")
                .danger()
                .disabled(self.loading || !self.loaded)
                .on_click(cx.listener(|this, _, window, cx| this.open_remove_password(window, cx)))
        });

        let toolbar = h_flex()
            .gap_2()
            .flex_wrap()
            .child(password_btn)
            .children(remove_password)
            .child(refresh_btn)
            .child(add_btn);
        let list = if rows.is_empty() {
            empty_state(
                "No accounts yet",
                "Add an account from an otpauth:// URI or a base32 secret.".into(),
                theme,
            )
        } else {
            setting_rows(rows, theme).into_any_element()
        };

        let accounts_card = Card::new()
            .title(rust_i18n::t!("nav.accounts").into_owned())
            .description(format!("{} stored", accounts.len()))
            .icon(Icon::default().path("icons/users-round.svg"))
            .header_right(toolbar)
            .child(list);
        let reset_card = Card::new()
            .title("Reset")
            .description("Erase all accounts and the OATH password")
            .icon(Icon::default().path("icons/trash.svg"))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        v_flex()
                            .gap_1()
                            .child(div().font_medium().child("Reset OATH applet"))
                            .child(div().text_sm().text_color(theme.muted_foreground).child(
                                "Deletes every account and the password. Cannot be undone.",
                            )),
                    )
                    .child(reset_btn),
            );

        let content = v_flex().gap_6().child(accounts_card).child(reset_card);
        PageView::build(title, subtitle, content, theme).into_any_element()
    }
}
