// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
// SPDX-FileCopyrightText: 2026 Maxim Muravev
//
// SPDX-License-Identifier: AGPL-3.0-only

//! View model for the Offboard screen — guided full-device wipe + signed receipt.

use crate::ui::app::AppModels;
use crate::ui::components::applet_gate::AppletGate;
use crate::ui::components::dialog;
use crate::ui::components::dialog::StatusContent;
use crate::ui::components::dialog::{open_modal, response_button, response_footer};
use crate::ui::components::form::Entry;
use crate::ui::models::device::{DeviceEvent, DeviceRepo, FirmwareType, OffboardReport};
use gpui_kit::component::WindowExt;
use gpui_kit::component::button::ButtonVariants;
use gpui_kit::component::input::InputState;
use gpui_kit::*;

pub struct OffboardViewModel {
    pub(super) device: Entity<DeviceRepo>,
    pub(super) report: Option<OffboardReport>,
    pub(super) loading: bool,
    _task: Option<Task<()>>,
}

pub enum OffboardEvent {
    Notification(String),
}

impl EventEmitter<OffboardEvent> for OffboardViewModel {}

impl OffboardViewModel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>, models: &AppModels) -> Self {
        let device = models.device.clone();
        cx.subscribe(&device, |this: &mut Self, _, _: &DeviceEvent, cx| {
            if this.device.read(cx).device_changed {
                this.report = None;
                cx.notify();
            }
        })
        .detach();
        Self {
            device,
            report: None,
            loading: false,
            _task: None,
        }
    }

    pub(super) fn gate(&self, cx: &App) -> AppletGate {
        let repo = self.device.read(cx);
        match &repo.status {
            None => AppletGate::Unsupported,
            Some(s) if s.firmware_type != FirmwareType::RSKey => AppletGate::Unsupported,
            Some(_) => AppletGate::Ready,
        }
    }

    pub(super) fn serial(&self, cx: &App) -> String {
        self.device
            .read(cx)
            .status
            .as_ref()
            .map(|s| s.info.serial.clone())
            .unwrap_or_default()
    }

    // ── Confirm + run ───────────────────────────────────────────────────────

    pub(super) fn open_confirm(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let serial = self.serial(cx);
        const TOKEN: &str = "OFFBOARD";
        let confirm = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(rust_i18n::t!("offboard.confirm", token = TOKEN).into_owned())
        });
        let view = cx.entity().downgrade();
        let submit = {
            let confirm = confirm.clone();
            let serial = serial.clone();
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| {
                if confirm.read(cx).text().to_string().trim() != TOKEN {
                    let _ = view.update(cx, |_, cx| {
                        cx.emit(OffboardEvent::Notification(
                            rust_i18n::t!("offboard.confirm", token = TOKEN).into_owned(),
                        ))
                    });
                    return;
                }
                window.close_dialog(cx);
                let status = dialog::open_status_dialog(tr!("offboard.in_progress"), window, cx);
                let serial = serial.clone();
                let _ = view.update(cx, |this, cx| this.run_offboard(serial, status, cx));
            })
        };
        open_modal(window, cx, move |dialog, _w, _| {
            let confirm = confirm.clone();

            let btn = submit.clone();
            let serial = serial.clone();
            dialog
                .title(rust_i18n::t!("offboard.action").into_owned())
                .child(rust_i18n::t!("offboard.warning", serial = serial).into_owned())
                .child(gpui_kit::component::v_flex().gap_2().pb_2().child(
                    Entry::new(&confirm).label(rust_i18n::t!("common.confirmation").into_owned()),
                ))
                .on_ok(|_, _, _| false)
                .footer({
                    let s = btn.clone();
                    response_footer().children(vec![
                        response_button("cancel")
                            .label(rust_i18n::t!("common.cancel").into_owned())
                            .on_click(|_, window, cx| window.close_dialog(cx)),
                        response_button("go")
                            .danger()
                            .label(rust_i18n::t!("nav.offboard").into_owned())
                            .on_click(move |_, window, cx| s(window, cx)),
                    ])
                })
        });
    }

    fn run_offboard(
        &mut self,
        serial: String,
        status: WeakEntity<StatusContent>,
        cx: &mut Context<Self>,
    ) {
        if self.loading {
            return;
        }
        self.loading = true;
        let _ = status.update(cx, |d, cx| {
            d.set_loading(tr!("offboard.wiping_touch_the_device_bootsel_when"), cx)
        });
        cx.notify();
        let weak = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let res = blocking::unblock(move || DeviceRepo::offboard_blocking(serial)).await;
            let _ = weak.update(cx, |this, cx| {
                this.loading = false;
                match res {
                    Ok(report) => {
                        let msg = if report.all_ok() {
                            if report.signed {
                                tr!("offboard.offboarded_all_applets_wiped_receipt_signed")
                                    .to_string()
                            } else {
                                tr!("offboard.offboarded_all_applets_wiped_receipt_unsigned")
                                    .to_string()
                            }
                        } else {
                            rust_i18n::t!(
                                "offboard.offboard_finished_with_failures",
                                value = report
                                    .failures()
                                    .into_iter()
                                    .map(crate::language::device_label)
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                            .into_owned()
                        };
                        this.report = Some(report);
                        let _ = status.update(cx, |d, cx| d.set_success(msg, cx));
                    }
                    Err(e) => {
                        let _ = status.update(cx, |d, cx| d.set_error(e, cx));
                    }
                }
                cx.notify();
            });
        }));
    }

    // ── Save receipt ────────────────────────────────────────────────────────

    pub(super) fn save_receipt(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(report) = self.report.clone() else {
            return;
        };
        let default_dir = std::env::var("HOME")
            .map(std::path::PathBuf::from)
            .unwrap_or_default();
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let json = report.to_json(&iso_utc(now));
        let receiver = cx.prompt_for_new_path(
            &default_dir,
            Some(&format!("offboard-{}.json", report.serial)),
        );
        let view = cx.entity().downgrade();
        self._task = Some(cx.spawn(async move |_, cx| {
            let Ok(Ok(Some(path))) = receiver.await else {
                return;
            };
            let _ = view.update(cx, |_, cx| match std::fs::write(&path, json) {
                Ok(_) => cx.emit(OffboardEvent::Notification(
                    rust_i18n::t!("offboard.receipt_saved_to", value = path.display()).into_owned(),
                )),
                Err(e) => cx.emit(OffboardEvent::Notification(
                    rust_i18n::t!("offboard.save_failed_e", e = e).into_owned(),
                )),
            });
        }));
    }
}

/// Format epoch seconds as an ISO-8601 UTC timestamp (civil date, Hinnant).
fn iso_utc(secs: u64) -> String {
    let days = (secs / 86400) as i64;
    let rem = secs % 86400;
    let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z")
}
