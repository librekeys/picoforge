// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
// SPDX-FileCopyrightText: 2026 Fabrice Bellamy
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Root application component, shared state, and screen navigation.

use crate::ui::components::button::action_button;
use crate::ui::components::dialog::{open_modal, response_button, response_footer};
use crate::ui::components::scrollbar;
use crate::ui::components::sidebar::{AppSidebar, SidebarEvent};
use crate::ui::components::toast::{self, ToastOverlay};

use crate::ui::components::window_header::window_header;
use crate::ui::models::device::{DeviceEvent, DeviceRepo};
use crate::ui::screens::{
    about::AboutViewModel, accounts::AccountsEvent, accounts::AccountsViewModel,
    attestation::AttestationEvent, attestation::AttestationViewModel, audit::AuditViewModel,
    backup::BackupViewModel, config::ConfigViewModel, firmware::FirmwareViewModel,
    home::HomeViewModel, lock::LockViewModel, offboard::OffboardEvent, offboard::OffboardViewModel,
    openpgp::OpenPgpEvent, openpgp::OpenPgpViewModel, passkeys::PasskeysEvent,
    passkeys::PasskeysViewModel, piv::PivEvent, piv::PivViewModel, slots::SlotsEvent,
    slots::SlotsViewModel,
};

use gpui_kit::component::{Disableable, WindowExt, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;

gpui_kit::actions!(picoforge, [ToggleSidebar]);

#[cfg(test)]
mod window_tests;

/// Shared reactive models accessible to every screen view-model.
pub struct AppModels {
    pub device: Entity<DeviceRepo>,
}

/// Lazily initialised registry of screen view-models, created on first navigation.
pub struct ViewModelStore {
    pub home: Option<Entity<HomeViewModel>>,
    pub about: Option<Entity<AboutViewModel>>,
    pub firmware: Option<Entity<FirmwareViewModel>>,
    pub passkeys: Option<Entity<PasskeysViewModel>>,
    pub accounts: Option<Entity<AccountsViewModel>>,
    pub slots: Option<Entity<SlotsViewModel>>,
    pub piv: Option<Entity<PivViewModel>>,
    pub openpgp: Option<Entity<OpenPgpViewModel>>,
    pub audit: Option<Entity<AuditViewModel>>,
    pub backup: Option<Entity<BackupViewModel>>,
    pub lock: Option<Entity<LockViewModel>>,
    pub attestation: Option<Entity<AttestationViewModel>>,
    pub offboard: Option<Entity<OffboardViewModel>>,
    pub config: Option<Entity<ConfigViewModel>>,
}

impl ViewModelStore {
    /// Create an empty view-model store.
    pub fn new() -> Self {
        Self {
            home: None,
            about: None,
            firmware: None,
            passkeys: None,
            accounts: None,
            slots: None,
            piv: None,
            openpgp: None,
            audit: None,
            backup: None,
            lock: None,
            attestation: None,
            offboard: None,
            config: None,
        }
    }
}

/// Which screen is currently displayed in the content area.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Destination {
    Home,
    Passkeys,
    Accounts,
    Slots,
    Piv,
    OpenPgp,
    Audit,
    Backup,
    Lock,
    Attestation,
    Offboard,
    Configuration,
    Firmware,
    About,
}

/// Top-level GPUI component — owns models, navigation, and wires sidebar + content routing.
pub struct ApplicationRoot {
    pub models: AppModels,
    pub active_destination: Destination,
    pub views_store: ViewModelStore,
    pub sidebar: Entity<AppSidebar>,
    pub focus_handle: FocusHandle,
    toasts: Entity<ToastOverlay>,
    device_picker_open: bool,
    seen_inventory_revision: u64,
}

impl ApplicationRoot {
    /// Creates the root and initializes the shared device and sidebar models.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let device = cx.new(|_| DeviceRepo::new());
        let sidebar = cx.new(|_| AppSidebar::new(Destination::Home, device.clone()));

        cx.observe(&device, |this, _, cx| {
            this.sidebar.update(cx, |_, cx| cx.notify());
            cx.notify();
        })
        .detach();

        cx.observe_button_layout_changed(window, |_, _, cx| cx.notify())
            .detach();

        // Keep screens in sync and prompt when the supported-key inventory changes.
        cx.subscribe_in(
            &device,
            window,
            |this: &mut Self,
             _device: &Entity<DeviceRepo>,
             _event: &DeviceEvent,
             window: &mut Window,
             cx: &mut Context<Self>| {
                if this.models.device.read(cx).device_changed {
                    this.views_store.passkeys = None;
                }

                let (revision, key_count) = {
                    let repo = this.models.device.read(cx);
                    (repo.inventory_revision, repo.connected_keys.len())
                };
                if revision != this.seen_inventory_revision {
                    this.seen_inventory_revision = revision;
                    if this.device_picker_open && key_count < 2 {
                        this.device_picker_open = false;
                        window.close_dialog(cx);
                    } else if key_count > 1 {
                        this.open_device_picker(window, cx);
                    }
                }
                cx.notify();
            },
        )
        .detach();

        // Subscribe to sidebar navigation events
        cx.subscribe(
            &sidebar,
            |this: &mut Self,
             _sidebar: Entity<AppSidebar>,
             event: &SidebarEvent,
             cx: &mut Context<Self>| {
                match event {
                    SidebarEvent::Navigate(dest) => {
                        this.active_destination = *dest;
                        this.sidebar.update(cx, |s, cx| {
                            s.set_active_destination(*dest);
                            cx.notify();
                        });
                        cx.notify();
                    }
                    SidebarEvent::RefreshDevice => {
                        this.models.device.update(cx, |repo, cx| repo.refresh(cx));
                    }
                }
            },
        )
        .detach();

        Self {
            models: AppModels {
                device: device.clone(),
            },
            active_destination: Destination::Home,
            views_store: ViewModelStore::new(),
            sidebar,
            focus_handle: cx.focus_handle(),
            toasts: ToastOverlay::mount(window, cx),
            device_picker_open: false,
            seen_inventory_revision: 0,
        }
    }

    fn open_device_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.device_picker_open || window.has_active_dialog(cx) {
            return;
        }

        if self.models.device.read(cx).connected_keys.len() < 2 {
            return;
        }

        self.device_picker_open = true;
        let app = cx.entity();
        open_modal(window, cx, move |dialog, window, cx| {
            // A hot-plug can replace the inventory while the picker is open.
            let device = app.read(cx).models.device.read(cx);
            let selected = device.selected_key.as_ref();
            let can_cancel = selected.is_some();
            let choices = device
                .connected_keys
                .iter()
                .enumerate()
                .map(|(index, key)| {
                    let identity = key.identity();
                    let firmware_name = &key.firmware_type;
                    let current = selected == Some(&identity);
                    let label = if current {
                        rust_i18n::t!(
                            "nav.current",
                            key = format!("{firmware_name} · {}", key.serial)
                        )
                        .into_owned()
                    } else {
                        format!("{firmware_name} · {}", key.serial)
                    };
                    let app = app.clone();
                    action_button(format!("choose-key-{index}"))
                        .disabled(device.loading)
                        .label(label)
                        .on_click(move |_, window, cx| {
                            app.update(cx, |this, cx| {
                                this.device_picker_open = false;
                                this.models
                                    .device
                                    .update(cx, |repo, cx| repo.select_key(identity.clone(), cx));
                            });
                            window.close_dialog(cx);
                        })
                });
            let choices = scrollbar::vertical(
                "key-choices",
                v_flex().gap_2().children(choices),
                window,
                cx,
            )
            .max_h(px(360.));
            let body = v_flex()
                .gap_2()
                .child(rust_i18n::t!("nav.multiple").into_owned())
                .child(choices);

            let dialog = dialog
                .title(rust_i18n::t!("nav.choose").into_owned())
                .child(body)
                .overlay_closable(false)
                .keyboard(false);
            if can_cancel {
                let app = app.clone();
                dialog.footer(response_footer().children(vec![
                        response_button("keep-current-key")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .on_click(move |_, window, cx| {
                                app.update(cx, |this, _| this.device_picker_open = false);
                                window.close_dialog(cx);
                            }),
                    ]))
            } else {
                dialog
            }
        });
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ApplicationRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let connected_key_count = self.models.device.read(cx).connected_keys.len();
        let device_switcher = if connected_key_count > 1 {
            action_button("switch-security-key")
                .disabled(self.models.device.read(cx).loading)
                .label(rust_i18n::t!("nav.count", count = connected_key_count).into_owned())
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_device_picker(window, cx);
                }))
                .into_any_element()
        } else {
            div().into_any_element()
        };

        let title_bar = {
            let collapsed = self.sidebar.read(cx).collapsed();
            let toggle = div().when(window.bounds().size.width > px(800.), |slot| {
                let (path, label) = if collapsed {
                    (
                        "icons/panel-left-open.svg",
                        rust_i18n::t!("nav.show").into_owned(),
                    )
                } else {
                    (
                        "icons/panel-left-close.svg",
                        rust_i18n::t!("nav.hide").into_owned(),
                    )
                };
                use gpui_kit::component::button::ButtonVariants;
                slot.child(
                    crate::ui::components::button::icon_button(
                        "sidebar-toggle-btn",
                        path,
                        label.clone(),
                    )
                    .ghost()
                    .tooltip_with_action(label, &ToggleSidebar, None)
                    .on_click(|_, window, cx| window.dispatch_action(Box::new(ToggleSidebar), cx)),
                )
            });
            window_header(toggle, device_switcher, window, cx)
        };
        let content = v_flex()
            .w_full()
            .min_w_0()
            .child(match self.active_destination {
                Destination::Home => {
                    let view = self.views_store.home.get_or_insert_with(|| {
                        cx.new(|cx| HomeViewModel::new(window, cx, &self.models))
                    });
                    view.clone().into_any_element()
                }
                Destination::Passkeys => {
                    let view = self.views_store.passkeys.get_or_insert_with(|| {
                        let view = cx.new(|cx| PasskeysViewModel::new(window, cx, &self.models));
                        cx.subscribe_in(
                            &view,
                            window,
                            |_, _, event: &PasskeysEvent, window, cx| match event {
                                PasskeysEvent::Notification(msg) => {
                                    toast::show(window, cx, msg.clone());
                                }
                            },
                        )
                        .detach();
                        view
                    });
                    view.clone().into_any_element()
                }
                Destination::Accounts => {
                    let view = self.views_store.accounts.get_or_insert_with(|| {
                        let view = cx.new(|cx| AccountsViewModel::new(window, cx, &self.models));
                        cx.subscribe_in(
                            &view,
                            window,
                            |_, _, event: &AccountsEvent, window, cx| match event {
                                AccountsEvent::Notification(msg) => {
                                    toast::show(window, cx, msg.clone());
                                }
                            },
                        )
                        .detach();
                        view
                    });
                    view.clone().into_any_element()
                }
                Destination::Slots => {
                    let view = self.views_store.slots.get_or_insert_with(|| {
                        let view = cx.new(|cx| SlotsViewModel::new(window, cx, &self.models));
                        cx.subscribe_in(&view, window, |_, _, event: &SlotsEvent, window, cx| {
                            match event {
                                SlotsEvent::Notification(msg) => {
                                    toast::show(window, cx, msg.clone());
                                }
                            }
                        })
                        .detach();
                        view
                    });
                    view.clone().into_any_element()
                }
                Destination::Piv => {
                    let view = self.views_store.piv.get_or_insert_with(|| {
                        let view = cx.new(|cx| PivViewModel::new(window, cx, &self.models));
                        cx.subscribe_in(&view, window, |_, _, event: &PivEvent, window, cx| {
                            match event {
                                PivEvent::Notification(msg) => {
                                    toast::show(window, cx, msg.clone());
                                }
                            }
                        })
                        .detach();
                        view
                    });
                    view.clone().into_any_element()
                }
                Destination::OpenPgp => {
                    let view = self.views_store.openpgp.get_or_insert_with(|| {
                        let view = cx.new(|cx| OpenPgpViewModel::new(window, cx, &self.models));
                        cx.subscribe_in(&view, window, |_, _, event: &OpenPgpEvent, window, cx| {
                            match event {
                                OpenPgpEvent::Notification(msg) => {
                                    toast::show(window, cx, msg.clone());
                                }
                            }
                        })
                        .detach();
                        view
                    });
                    view.clone().into_any_element()
                }
                Destination::Audit => {
                    let view = self.views_store.audit.get_or_insert_with(|| {
                        cx.new(|cx| AuditViewModel::new(window, cx, &self.models))
                    });
                    view.clone().into_any_element()
                }
                Destination::Backup => {
                    let view = self.views_store.backup.get_or_insert_with(|| {
                        cx.new(|cx| BackupViewModel::new(window, cx, &self.models))
                    });
                    view.clone().into_any_element()
                }
                Destination::Lock => {
                    let view = self.views_store.lock.get_or_insert_with(|| {
                        cx.new(|cx| LockViewModel::new(window, cx, &self.models))
                    });
                    view.clone().into_any_element()
                }
                Destination::Attestation => {
                    let view = self.views_store.attestation.get_or_insert_with(|| {
                        let view = cx.new(|cx| AttestationViewModel::new(window, cx, &self.models));
                        cx.subscribe_in(
                            &view,
                            window,
                            |_, _, event: &AttestationEvent, window, cx| match event {
                                AttestationEvent::Notification(msg) => {
                                    toast::show(window, cx, msg.clone());
                                }
                            },
                        )
                        .detach();
                        view
                    });
                    view.clone().into_any_element()
                }
                Destination::Offboard => {
                    let view = self.views_store.offboard.get_or_insert_with(|| {
                        let view = cx.new(|cx| OffboardViewModel::new(window, cx, &self.models));
                        cx.subscribe_in(
                            &view,
                            window,
                            |_, _, event: &OffboardEvent, window, cx| match event {
                                OffboardEvent::Notification(msg) => {
                                    toast::show(window, cx, msg.clone());
                                }
                            },
                        )
                        .detach();
                        view
                    });
                    view.clone().into_any_element()
                }
                Destination::Configuration => {
                    let view = self.views_store.config.get_or_insert_with(|| {
                        cx.new(|cx| ConfigViewModel::new(window, cx, &self.models))
                    });
                    view.clone().into_any_element()
                }
                Destination::Firmware => {
                    let view = self.views_store.firmware.get_or_insert_with(|| {
                        let view = cx.new(|cx| FirmwareViewModel::new(window, cx, &self.models));
                        cx.observe(&view, |this, view, cx| {
                            let hint = view.read(cx).connection_hint();
                            this.sidebar.update(cx, |sidebar, cx| {
                                sidebar.firmware_hint = hint;
                                cx.notify();
                            });
                        })
                        .detach();
                        view
                    });
                    view.clone().into_any_element()
                }
                Destination::About => {
                    let view = self.views_store.about.get_or_insert_with(|| {
                        cx.new(|cx| AboutViewModel::new(window, cx, &self.models))
                    });
                    view.clone().into_any_element()
                }
            });

        let content_area = scrollbar::vertical("page-scroll", content, window, cx)
            .flex_1()
            .min_w_0();
        let content_column = v_flex().size_full();
        #[cfg(not(target_os = "macos"))]
        let content_column = content_column.child(title_bar);
        let content_column = content_column.child(content_area);

        let main_area = h_flex()
            .id("main-area")
            .relative()
            .items_start()
            .size_full()
            .child(self.sidebar.clone().into_any_element())
            .child(content_column.h_full().flex_1().w_0());

        #[cfg(target_os = "macos")]
        let main_area = v_flex()
            .size_full()
            .child(title_bar)
            .child(main_area.flex_1().min_h_0());

        div()
            .id("application-root")
            .track_focus(&self.focus_handle)
            .key_context("ApplicationRoot")
            .on_action(cx.listener(|this, _: &ToggleSidebar, _, cx| {
                this.sidebar.update(cx, |s, cx| {
                    s.collapsed = !s.collapsed;
                    cx.notify();
                });
            }))
            .size_full()
            .overflow_hidden()
            .child(main_area)
            .child(self.toasts.clone())
    }
}
