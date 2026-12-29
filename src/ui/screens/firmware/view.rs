// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

use super::{
    messages,
    view_model::{Action, FirmwareViewModel},
};
use crate::hal::firmware::Stage;
use crate::ui::components::{
    button::labeled_button,
    card::{Card, action_row, setting_rows},
    form::Picker,
    page_view::PageView,
};
use gpui_kit::component::stepper::{Stepper, StepperItem};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::{
    component::{ActiveTheme, Disableable, button::ButtonVariants, h_flex, v_flex},
    *,
};

impl Render for FirmwareViewModel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let signer = self.image.as_ref().and_then(|image| image.signer());
        let button = |id: &'static str, action: Action, enabled: bool| {
            let label = match action {
                Action::Flash if signer.is_some() => tr!("firmware.flash_signed"),
                Action::Reset if self.resetting => tr!("common.cancel"),
                _ => action.label(),
            };
            labeled_button(id, label)
                .disabled(self.busy || !enabled)
                .on_click(cx.listener(move |this, _, window, cx| this.act(action, window, cx)))
        };
        let note = |text: String| {
            div()
                .text_sm()
                .text_color(theme.muted_foreground)
                .child(text)
        };
        let serial = self.serial(cx);
        let current = self.device.read(cx).status.as_ref();
        let installed = current
            .filter(|_| serial.is_some())
            .and_then(|status| status.info.bcd_device)
            .and_then(crate::ui::screens::home::HomeViewModel::rs_key_version_from_bcd);
        let mut sources = vec![action_row(
            tr!("firmware.releases"),
            self.release.as_ref().map_or_else(
                || tr!("firmware.latest_github").to_owned(),
                |r| match installed {
                    Some(version) if version == r.tag => format!(
                        "{} · {}",
                        tr!("firmware.current"),
                        messages::isolate_ltr(version)
                    ),
                    Some(version) => format!(
                        "{} {} · {} {}",
                        tr!("firmware.installed"),
                        messages::isolate_ltr(version),
                        tr!("firmware.latest"),
                        messages::isolate_ltr(&r.tag)
                    ),
                    None => format!(
                        "{} · {}",
                        tr!("firmware.latest"),
                        messages::isolate_ltr(&r.tag)
                    ),
                },
            ),
            button("check", Action::Check, true),
            theme,
        )];
        if self.release.is_some() {
            sources.push(
                h_flex()
                    .items_center()
                    .gap_3()
                    .py_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Picker::new(&self.profile).disabled(self.busy)),
                    )
                    .child(button("download", Action::Download, true)),
            );
        }
        sources.push(action_row(
            tr!("firmware.local"),
            tr!("firmware.choose"),
            button("local", Action::Local, true),
            theme,
        ));
        if let Some(image) = &self.image {
            sources.push(
                v_flex()
                    .gap_1()
                    .py_2()
                    .child(messages::image_label(image))
                    .child(note(
                        rust_i18n::t!(
                            "firmware.source_sha256",
                            value = messages::fingerprint(image.source_hash)
                        )
                        .into_owned(),
                    )),
            );
        }
        let target = self.target.as_ref();
        let identity = if let Some(target) = target {
            let size = target.capacity.map_or_else(
                || tr!("firmware.blank").to_owned(),
                |n| rust_i18n::t!("firmware.layout_size", value = n >> 20).into_owned(),
            );
            let policy = if target.enabled() {
                tr!("firmware.secure_on")
            } else {
                tr!("firmware.secure_off")
            };
            let rollback = target.rollback().map_or_else(String::new, |v| {
                format!(
                    " · {} {}",
                    tr!("firmware.rollback"),
                    messages::isolate_ltr(v)
                )
            });
            format!(
                "{} · {size} · {policy}{rollback}",
                messages::isolate_ltr(format_args!("{:016X}", target.chip))
            )
        } else if let Some(serial) = &serial {
            let build = current
                .and_then(|s| s.info.bcd_device)
                .map_or_else(String::new, |b| {
                    format!(
                        " · {}",
                        rust_i18n::t!("firmware.build", value = format!("{b:#06X}"))
                    )
                });
            let size = current
                .and_then(|s| s.info.flash_chip_size)
                .map_or_else(String::new, |n| {
                    format!(" · {}", rust_i18n::t!("firmware.capacity", value = n >> 20))
                });
            format!("RS-Key {}{build}{size}", messages::isolate_ltr(serial))
        } else if let Some(chip) = self.expected {
            format!(
                "{} {}",
                tr!("firmware.waiting"),
                messages::isolate_ltr(format_args!("{chip:016X}"))
            )
        } else {
            tr!("firmware.connect").to_owned()
        };
        let mut board = v_flex().gap_2().child(identity).child(
            h_flex()
                .flex_wrap()
                .gap_2()
                .child(button("bootsel", Action::Restart, serial.is_some()))
                .child(button(
                    "inspect",
                    Action::Inspect,
                    self.device.read(cx).bootsel || self.expected.is_some() || current.is_none(),
                )),
        );
        if let Some(target) = target {
            let hardened = if target.hardened() {
                tr!("home.on")
            } else {
                tr!("home.off")
            };
            let signature = match self.installed.as_ref().and_then(|image| image.signer()) {
                Some(key) => messages::fingerprint(key),
                None if self.feedback.as_ref().is_some_and(|f| f.failed()) => {
                    tr!("home.unknown").to_owned()
                }
                None if target.capacity.is_none() => tr!("firmware.blank").to_owned(),
                None => tr!("firmware.unsigned").to_owned(),
            };
            board = board
                .child(note(format!("{}: {hardened}", tr!("firmware.hardening"))))
                .child(note(format!("{}: {signature}", tr!("firmware.installed"))));
        }
        if let Some(feedback) = &self.feedback {
            board = board.child(
                div()
                    .text_sm()
                    .text_color(if feedback.failed() {
                        theme.danger_foreground
                    } else {
                        theme.foreground
                    })
                    .child(feedback.text()),
            );
        }
        let mut signing = v_flex().gap_2().when(signer.is_none(), |column| {
            column
                .child(note(tr!("firmware.signing").to_owned()))
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap_2()
                        .child(button("generate", Action::Generate, signer.is_none()))
                        .child(button(
                            "sign",
                            Action::Sign,
                            self.image.is_some() && signer.is_none(),
                        )),
                )
        });
        if let Some(hash) = signer {
            signing = signing
                .child(if self.matched {
                    tr!("firmware.matched")
                } else if self.saved {
                    tr!("firmware.exported")
                } else {
                    tr!("firmware.signed")
                })
                .child(note(
                    rust_i18n::t!(
                        "firmware.signer_sha256",
                        value = messages::fingerprint(hash)
                    )
                    .into_owned(),
                ))
                .child(h_flex().child(button("export", Action::Export, true)));
        }
        let mut install = v_flex().gap_2();
        if self.complete {
            install = install.child(tr!("firmware.already_enabled"));
        } else if let (Some(booted), Some(target)) = (&self.booted, target) {
            match booted.next(target) {
                Ok(Some(_)) if !self.saved => install = install.child(tr!("firmware.save_first")),
                Ok(Some(stage)) => {
                    install = install
                        .child(note(tr!("firmware.permanent").to_owned()))
                        .child(button("provision", Action::Provision(stage), true).danger())
                }
                Ok(None) => install = install.child(tr!("firmware.already_enabled").to_owned()),
                Err(error) => install = install.child(note(messages::diagnostic(&error))),
            }
        } else if self.matched && self.flashed.is_some() && target.is_some() {
            install = install
                .child(tr!("firmware.boot_first"))
                .child(h_flex().child(button("boot", Action::Boot, true).primary()));
        } else if self.booted.is_some() {
            install = install.child(note(tr!("firmware.booted").to_owned()));
        } else if self.flashed.is_some() {
            install = install.child(if signer.is_none() {
                tr!("firmware.flashed")
            } else if serial.is_some() {
                tr!("firmware.restart")
            } else {
                tr!("firmware.resume")
            });
        } else {
            let (ready, guidance) = match (target, &self.image) {
                (Some(target), Some(image)) => match target.check_image(image) {
                    Ok(()) => (true, tr!("firmware.backup").to_owned()),
                    Err(error) => (false, messages::diagnostic(&error)),
                },
                _ => (false, tr!("firmware.ready").to_owned()),
            };
            install = install
                .child(note(guidance))
                .child(h_flex().child(button("flash", Action::Flash, ready).primary()));
        }
        let step = if self.complete {
            5
        } else if self.in_progress() && signer.is_some() {
            match self.awaiting {
                Some(Stage::Trust) if self.booted.is_some() => 2,
                Some(Stage::Trust) => 1,
                Some(Stage::Harden) => 3,
                Some(Stage::Enforce) => 4,
                None => 4,
            }
        } else if self.image.is_some() {
            1
        } else {
            0
        };
        let steps = [
            tr!("firmware.source"),
            tr!("firmware.install"),
            Action::Provision(Stage::Trust).label(),
            Action::Provision(Stage::Harden).label(),
            tr!("home.secure"),
            tr!("pin.done"),
        ];
        let progress = Stepper::new("firmware-progress")
            .disabled(true)
            .selected_index(step)
            .when(
                window.bounds().size.width < rems(80.).to_pixels(window.rem_size()),
                |s| s.vertical(),
            )
            .items(
                steps
                    .into_iter()
                    .map(|label| StepperItem::new().child(div().text_sm().child(label))),
            );
        let mut content = v_flex()
            .gap_5()
            .w_full()
            .child(progress)
            .child(Card::new().title(tr!("nav.device")).child(board))
            .when(!self.in_progress(), |column| {
                column.child(
                    Card::new()
                        .title(tr!("firmware.source"))
                        .child(setting_rows(sources, theme)),
                )
            })
            .when(self.image.is_some() && !self.complete, |column| {
                column.child(Card::new().title(tr!("firmware.prepared")).child(signing))
            })
            .when(self.image.is_some() || self.complete, |column| {
                column.child(
                    Card::new()
                        .title(if self.in_progress() && signer.is_some() {
                            tr!("firmware.setup")
                        } else {
                            tr!("firmware.install")
                        })
                        .child(install),
                )
            });
        if self.image.is_some() || self.expected.is_some() {
            content = content.child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .justify_end()
                    .when(self.resetting, |row| {
                        row.child(tr!("firmware.discard"))
                            .child(button("discard", Action::Discard, true).danger())
                    })
                    .child(button("reset", Action::Reset, true)),
            );
        }
        PageView::build(tr!("nav.firmware"), tr!("pages.firmware"), content, theme)
    }
}
