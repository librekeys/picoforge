// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Application sidebar with navigation items and collapse support.

use crate::ui::app::Destination;
use crate::ui::components::button::{busy_button, labeled_button, refresh_button, square_button};
use crate::ui::models::device::{DeviceMethod, DeviceRepo};
use gpui_kit::base::TestSupportExt;
use gpui_kit::component::{
    ActiveTheme, Icon, IconName, Side, button::ButtonVariants, h_flex, sidebar::*, v_flex,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

/// Events emitted by [`AppSidebar`] to its subscribers.
pub enum SidebarEvent {
    /// Navigate to the given destination screen.
    Navigate(Destination),
    /// Re-poll device hardware.
    RefreshDevice,
}

impl EventEmitter<SidebarEvent> for AppSidebar {}

/// Self-contained navigation sidebar owning collapse, width animation and device status.
pub struct AppSidebar {
    pub(crate) collapsed: bool,

    active_destination: Destination,
    pub(crate) firmware_hint: Option<&'static str>,
    device: Entity<DeviceRepo>,
}

impl AppSidebar {
    pub fn new(active_destination: Destination, device: Entity<DeviceRepo>) -> Self {
        Self {
            collapsed: false,

            active_destination,
            firmware_hint: None,
            device,
        }
    }

    /// Whether the sidebar is currently collapsed.
    pub fn collapsed(&self) -> bool {
        self.collapsed
    }

    /// Update which nav item is highlighted.
    pub fn set_active_destination(&mut self, dest: Destination) {
        self.active_destination = dest;
    }

    fn menu_item(
        &self,
        cx: &mut Context<Self>,
        label: impl Into<SharedString>,
        icon_path: &'static str,
        dest: Destination,
    ) -> SidebarMenuItem {
        SidebarMenuItem::new(label)
            .icon(Icon::default().path(icon_path))
            .min_h_9()
            .active(self.active_destination == dest)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(SidebarEvent::Navigate(dest));
            }))
    }

    fn menu_item_icon_name(
        &self,
        cx: &mut Context<Self>,
        label: impl Into<SharedString>,
        icon: IconName,
        dest: Destination,
    ) -> SidebarMenuItem {
        SidebarMenuItem::new(label)
            .icon(icon)
            .min_h_9()
            .active(self.active_destination == dest)
            .on_click(cx.listener(move |_, _, _, cx| {
                cx.emit(SidebarEvent::Navigate(dest));
            }))
    }
}

impl Render for AppSidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_window_wide = window.bounds().size.width > px(800.0);
        let is_collapsed = self.collapsed || !is_window_wide;

        let target_width = if is_collapsed { px(48.) } else { px(255.) };

        // AdwOverlaySplitView: mass 0.5, stiffness 500, critical damping.
        // GPUI parameterizes the spring by period, 2π / sqrt(k / m).
        let sidebar_width = gpui_kit::base::spring(
            "sidebar-width",
            target_width,
            gpui_kit::base::Spring::new(std::time::Duration::from_secs_f32(
                std::f32::consts::TAU / 1000_f32.sqrt(),
            ))
            .with_damping(1.)
            .with_epsilon(0.207),
            window,
            cx,
        );

        let state = self.device.read(cx);
        let status_owned = state.status.clone();
        let hint = self.firmware_hint.filter(|_| {
            self.active_destination == Destination::Firmware
                && matches!(state.error, None | Some(crate::error::PFError::NoDevice))
        });
        let has_error = state.error.is_some()
            && !(self.active_destination == Destination::Firmware
                && matches!(state.error, Some(crate::error::PFError::NoDevice)));
        let bootsel = state.bootsel;
        let timeout = matches!(state.error, Some(crate::error::PFError::DeviceTimeout));
        let refreshing = state.loading;

        let sidebar_bg = cx.theme().sidebar;
        let sidebar_fg = cx.theme().sidebar_foreground;
        let border_color = cx.theme().sidebar_border;
        let muted_foreground = cx.theme().muted_foreground;

        let collapsed = is_collapsed;

        // ── Header ────────────────────────────────────────────────────

        let header = {
            h_flex()
                .w_full()
                .h(super::window_header::HEADER_HEIGHT)
                .flex_shrink_0()
                .justify_center()
                // GNOME's 11pt window title at 96 dpi, relative to the 16px base.
                .text_size(rems(11. / 12.))
                .font_weight(FontWeight::BOLD)
                .text_color(sidebar_fg)
                .when(sidebar_width > px(120.), |header| header.child("PicoForge"))
                .when(sidebar_width <= px(120.), |header| {
                    header.child(img("appIcons/in.suyogtandel.picoforge.svg").size_8())
                })
        };
        // ── Navigation items (gpui-component Sidebar) ────────────────
        let nav_collapsed = sidebar_width < px(120.);
        // Adwaita navigation rows leave 2px between adjacent selections.
        let menu = || SidebarMenu::new().gap_0p5().mb_0p5();
        let nav_sidebar = Sidebar::new("navigation")
            .side(Side::Left)
            .collapsed(nav_collapsed)
            .collapsible(SidebarCollapsible::Icon)
            .w_full()
            .bg(sidebar_bg)
            .border_0()
            // Grouped so the panel reads as sections, not one long list: the
            // device overview, the credential applets, RS-Key's protection
            // features, then device-wide system actions (Offboard sits just
            // above About as a bottom-of-list decommission action).
            .child(
                SidebarGroup::new(rust_i18n::t!("nav.device").into_owned()).child(menu().child(
                    self.menu_item(
                        cx,
                        rust_i18n::t!("nav.home").into_owned(),
                        "icons/house.svg",
                        Destination::Home,
                    ),
                )),
            )
            .child(
                SidebarGroup::new(rust_i18n::t!("nav.credentials").into_owned()).child(
                    menu()
                        .child(self.menu_item(
                            cx,
                            rust_i18n::t!("nav.passkeys").into_owned(),
                            "icons/key-round.svg",
                            Destination::Passkeys,
                        ))
                        .child(self.menu_item(
                            cx,
                            rust_i18n::t!("nav.accounts").into_owned(),
                            "icons/users-round.svg",
                            Destination::Accounts,
                        ))
                        .child(self.menu_item(
                            cx,
                            rust_i18n::t!("nav.slots").into_owned(),
                            "icons/touch-app.svg",
                            Destination::Slots,
                        ))
                        .child(self.menu_item(cx, "PIV", "icons/shield.svg", Destination::Piv))
                        .child(self.menu_item(
                            cx,
                            "OpenPGP",
                            "icons/scroll-text.svg",
                            Destination::OpenPgp,
                        )),
                ),
            )
            .child(
                SidebarGroup::new(rust_i18n::t!("nav.protection").into_owned()).child(
                    menu()
                        .child(self.menu_item(
                            cx,
                            rust_i18n::t!("nav.audit").into_owned(),
                            "icons/book-open.svg",
                            Destination::Audit,
                        ))
                        .child(self.menu_item(
                            cx,
                            rust_i18n::t!("nav.backup").into_owned(),
                            "icons/save.svg",
                            Destination::Backup,
                        ))
                        .child(self.menu_item(
                            cx,
                            rust_i18n::t!("nav.lock").into_owned(),
                            "icons/lock.svg",
                            Destination::Lock,
                        ))
                        .child(self.menu_item(
                            cx,
                            rust_i18n::t!("nav.attestation").into_owned(),
                            "icons/building-2.svg",
                            Destination::Attestation,
                        )),
                ),
            )
            .child(
                SidebarGroup::new(rust_i18n::t!("nav.system").into_owned()).child(
                    menu()
                        .child(self.menu_item(
                            cx,
                            rust_i18n::t!("nav.configuration").into_owned(),
                            "icons/settings.svg",
                            Destination::Configuration,
                        ))
                        .child(self.menu_item(
                            cx,
                            rust_i18n::t!("nav.firmware").into_owned(),
                            "icons/shield-check.svg",
                            Destination::Firmware,
                        ))
                        .child(self.menu_item(
                            cx,
                            rust_i18n::t!("nav.offboard").into_owned(),
                            "icons/trash-2.svg",
                            Destination::Offboard,
                        ))
                        .child(self.menu_item_icon_name(
                            cx,
                            rust_i18n::t!("nav.about").into_owned(),
                            IconName::Info,
                            Destination::About,
                        )),
                ),
            );

        // ── Footer (device status + refresh) ─────────────────────────
        let theme = cx.theme();
        let (status_label, status_bg, status_fg) = match &status_owned {
            _ if hint.is_some()
                && (status_owned.is_none()
                    || refreshing
                    || hint != Some("firmware.reconnect_status")) =>
            {
                (
                    rust_i18n::t!(hint.unwrap_or("nav.offline")).into_owned(),
                    theme.muted,
                    theme.muted_foreground,
                )
            }
            Some(status) if status.method == DeviceMethod::Fido => (
                rust_i18n::t!("nav.online_fido").into_owned(),
                theme.warning,
                theme.warning_foreground,
            ),
            Some(_) => (
                rust_i18n::t!("nav.online").into_owned(),
                theme.success,
                theme.success_foreground,
            ),
            None if bootsel => ("BOOTSEL".into(), theme.warning, theme.warning_foreground),
            None if timeout => (
                tr!("firmware.timeout").to_owned(),
                theme.danger,
                theme.danger_foreground,
            ),
            None if has_error => (
                rust_i18n::t!("nav.error").into_owned(),
                theme.danger,
                theme.danger_foreground,
            ),
            None => (
                rust_i18n::t!("nav.offline").into_owned(),
                theme.muted,
                theme.muted_foreground,
            ),
        };
        let footer = v_flex()
            .w_full()
            .mt_1()
            .border_t_1()
            .border_color(border_color)
            .p_2()
            .px_1p5()
            .when(!collapsed, |footer| footer.p_3())
            .gap_3()
            .child(if collapsed {
                v_flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .child(
                        (if refreshing {
                            busy_button(
                                square_button("refresh-btn-collapsed").accessibility_label(
                                    rust_i18n::t!("nav.refreshing").into_owned(),
                                ),
                            )
                        } else {
                            refresh_button("refresh-btn-collapsed")
                        })
                        .primary()
                        .tooltip(rust_i18n::t!("nav.refresh_data").into_owned())
                        .on_click(cx.listener(|_, _, _, cx| {
                            cx.emit(SidebarEvent::RefreshDevice);
                        })),
                    )
                    .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(status_fg))
            } else {
                v_flex()
                    .gap_3()
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(gpui_kit::FontWeight::MEDIUM)
                                    .text_color(muted_foreground)
                                    .child(rust_i18n::t!("nav.status").into_owned()),
                            )
                            .child(
                                div()
                                    .px(px(6.))
                                    .h(px(20.))
                                    .flex()
                                    .items_center()
                                    .rounded(px(10.))
                                    .bg(status_bg)
                                    .child(
                                        div()
                                            .text_size(px(10.))
                                            .font_weight(gpui_kit::FontWeight::BOLD)
                                            .text_color(status_fg)
                                            .child(status_label),
                                    ),
                            ),
                    )
                    .child(
                        labeled_button(
                            "refresh-device",
                            rust_i18n::t!("common.refresh").into_owned(),
                        )
                        .primary()
                        .w_full()
                        .when(refreshing, busy_button)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(SidebarEvent::RefreshDevice))),
                    )
            });

        // ── Sidebar content column (header + nav + footer) ──────────
        let sidebar_column = v_flex()
            .h_full()
            .bg(sidebar_bg)
            .map(|column| {
                let corners = gpui_kit::component::window_corner_radii(window, cx);
                column
                    .rounded_tl(corners.top_left)
                    .rounded_bl(corners.bottom_left)
            })
            .relative()
            .w(sidebar_width)
            .when(
                !cfg!(target_os = "macos") || sidebar_width > px(120.),
                |column| column.child(header),
            )
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_hidden()
                    .child(nav_sidebar),
            )
            .child(footer)
            // Paint the divider without subtracting from the shared 48px icon
            // column; header, nav and footer must have the same horizontal center.
            .child(
                div()
                    .absolute()
                    .right_0()
                    .top_0()
                    .bottom_0()
                    .w(px(1.))
                    .bg(border_color),
            );

        div()
            .id("sidebar-section")
            .test_support()
            .h_full()
            .w(sidebar_width)
            .flex_shrink_0()
            .child(sidebar_column)
    }
}
