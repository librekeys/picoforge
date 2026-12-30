// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

use super::{
    messages,
    view_model::{Action, FirmwareViewModel, Flow},
};
use crate::{
    error::PFError,
    hal::firmware::Stage,
    ui::{
        components::{
            button::{icon_button, labeled_button},
            card::{Card, setting_row, setting_rows},
            dialog::warning_banner,
            form::Picker,
            page_view::PageView,
            spinner::Spinner,
        },
        screens::home::HomeViewModel,
    },
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable,
        button::{Button, ButtonVariants},
        checkbox::Checkbox,
        h_flex, v_flex,
    },
    prelude::FluentBuilder,
    *,
};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Page {
    Overview,
    Intro,
    Source,
    Device,
    Key,
    Recovery,
    Install,
    Reconnect,
    Boot,
    Provision(Stage),
    Complete,
    Blocked,
    MissingCheckpoint,
    Advanced,
}

impl FirmwareViewModel {
    fn page(&self) -> Page {
        if self.flow == Flow::Overview {
            return Page::Overview;
        }
        if self.blocked {
            return Page::Blocked;
        }
        if self.flow == Flow::Advanced {
            return Page::Advanced;
        }
        if !self.prepared {
            return Page::Intro;
        }
        if self.complete {
            return Page::Complete;
        }
        if self.flow != Flow::Resume && self.image.is_none() {
            return Page::Source;
        }
        if self.flashed.is_some() {
            return if self.matched && self.target.is_some() {
                Page::Boot
            } else {
                Page::Reconnect
            };
        }
        let Some(target) = &self.target else {
            return Page::Device;
        };
        if self.flow.commissioning() && target.enabled() {
            return Page::Advanced;
        }
        if self.flow == Flow::Resume && !self.matched {
            return Page::MissingCheckpoint;
        }
        let Some(image) = &self.image else {
            return Page::Source;
        };
        if target.capacity.is_some_and(|n| n != image.capacity) {
            return Page::Install;
        }
        if image.signer().is_none()
            && (self.flow.commissioning() || target.has_trust() || target.rollback().is_some())
        {
            return Page::Key;
        }
        if image.signer().is_some() && target.check_image(image).is_err() {
            return Page::Install;
        }
        if image.signer().is_some() && (self.recovery.is_none() || !self.backup) {
            return Page::Recovery;
        }
        if self.flow.commissioning()
            && let Some(booted) = &self.booted
        {
            return match booted.next(target) {
                Ok(Some(stage)) => Page::Provision(stage),
                _ => Page::Blocked,
            };
        }
        Page::Install
    }

    fn step(&self, page: Page) -> usize {
        if let Some(action) = self.writing {
            return match action {
                Action::Provision(Stage::Trust) => 4,
                Action::Provision(Stage::Harden) => 5,
                Action::Provision(Stage::Enforce) => 6,
                _ => 3,
            };
        }
        match page {
            Page::Intro => 1,
            Page::Source | Page::Key | Page::Recovery => 2,
            Page::Provision(Stage::Trust) => 4,
            Page::Provision(Stage::Harden) => 5,
            Page::Provision(Stage::Enforce) => 6,
            Page::Complete => 7,
            _ => match self.programmed {
                Some(Stage::Trust) => 4,
                Some(Stage::Harden) => 5,
                Some(Stage::Enforce) => 7,
                None if !self.in_progress()
                    && self.image.as_ref().is_none_or(|i| i.signer().is_none()) =>
                {
                    2
                }
                None => 3,
            },
        }
    }

    fn button(&self, id: &'static str, action: Action, cx: &Context<Self>) -> Button {
        let label = match action {
            Action::Flash if self.image.as_ref().is_some_and(|i| i.signer().is_some()) => {
                tr!("firmware.flash_signed")
            }
            Action::Reset if self.resetting => tr!("common.cancel"),
            Action::Reset if self.complete => tr!("pin.done"),
            Action::Reset if !self.flow.commissioning() => tr!("common.close"),
            Action::Reset if !self.in_progress() && !self.blocked && self.programmed.is_none() => {
                tr!("firmware.cancel_setup")
            }
            Action::Details if self.details => tr!("firmware.hide"),
            Action::Restart if self.flashed.is_some() => tr!("firmware.verify_boot"),
            _ => action.label(),
        };
        let prompt = matches!(
            action,
            Action::ChooseKey
                | Action::Local
                | Action::Generate
                | Action::Export
                | Action::Flash
                | Action::Provision(_)
        );
        labeled_button(
            id,
            if prompt {
                format!("{label}…")
            } else {
                label.to_owned()
            },
        )
        .disabled(self.busy)
        .on_click(cx.listener(move |this, _, window, cx| this.act(action, window, cx)))
    }

    fn summary(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let repo = self.device.read(cx);
        let current = repo.status.as_ref().filter(|_| self.serial(cx).is_some());
        let mut rows = vec![];
        let row = |label: &'static str, value: String| {
            setting_row(theme)
                .child(label)
                .child(div().text_color(theme.muted_foreground).child(value))
        };
        if let Some(t) = &self.target {
            rows.push(row(
                "RP2350",
                messages::isolate_ltr(format_args!("{:016X}", t.chip)),
            ));
            rows.push(row(
                tr!("nav.device"),
                t.capacity.map_or_else(
                    || tr!("firmware.blank").into(),
                    |n| rust_i18n::t!("firmware.layout_size", value = n >> 20).into_owned(),
                ),
            ));
            rows.push(row(tr!("home.secure"), on_off(t.enabled()).into()));
            if self.details || self.flow == Flow::Advanced {
                rows.push(row(tr!("firmware.hardening"), on_off(t.hardened()).into()));
                if let Some(floor) = t.rollback() {
                    rows.push(row(tr!("firmware.rollback"), floor.to_string()));
                }
                if let Some(image) = &self.installed {
                    rows.push(
                        v_flex()
                            .gap_1()
                            .py_2()
                            .child(tr!("firmware.installed"))
                            .child(image.signer().map_or_else(
                                || tr!("firmware.unsigned").into(),
                                messages::fingerprint,
                            )),
                    );
                }
            }
        } else if let Some(status) = current {
            let serial = messages::isolate_ltr(&status.info.serial);
            let capacity = status.info.flash_chip_size.map_or_else(String::new, |n| {
                format!(" · {}", rust_i18n::t!("firmware.capacity", value = n >> 20))
            });
            rows.push(row("RS-Key", format!("{serial}{capacity}")));
            let build = status.info.bcd_device.map_or_else(
                || tr!("home.unknown").into(),
                |b| {
                    let build = rust_i18n::t!("firmware.build", value = format!("{b:#06X}"));
                    HomeViewModel::rs_key_version_from_bcd(b)
                        .map_or_else(|| build.to_string(), |tag| format!("{tag} · {build}"))
                },
            );
            rows.push(row(tr!("home.version"), build));
            for (label, enabled) in [
                (tr!("home.secure"), status.secure_boot),
                (tr!("home.lock"), status.secure_lock),
            ] {
                let value = if status.boot_known {
                    on_off(enabled)
                } else {
                    tr!("home.unknown")
                };
                rows.push(row(label, value.into()));
            }
            if self.flow == Flow::Advanced
                && let Some(chip) = status.chip_id
            {
                rows.push(row("RP2350", format!("{chip:016X}")));
            }
        } else {
            rows.push(div().py_2().child(if repo.bootsel {
                tr!("firmware.inspected_mode")
            } else {
                tr!("firmware.connect")
            }));
        }
        setting_rows(rows, theme)
    }

    fn overview(&self, cx: &Context<Self>) -> Div {
        let theme = cx.theme();
        let secured = self
            .device
            .read(cx)
            .status
            .as_ref()
            .is_some_and(|s| s.secure_boot && self.serial(cx).is_some());
        let entry = |id: &'static str, flow, description: &'static str| {
            let action = Action::Start(flow);
            let title = action.label();
            setting_row(theme)
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(div().font_weight(FontWeight::MEDIUM).child(title))
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child(description),
                        ),
                )
                .child(
                    icon_button(id, "icons/chevron-right.svg", title)
                        .ghost()
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.act(action, window, cx)),
                        ),
                )
        };
        v_flex()
            .gap_5()
            .child(
                Card::new()
                    .title(tr!("nav.device"))
                    .header_right(
                        self.button("advanced", Action::Start(Flow::Advanced), cx)
                            .ghost(),
                    )
                    .child(self.summary(cx)),
            )
            .child(Card::new().title(tr!("nav.firmware")).child(setting_rows(
                [
                    entry("update", Flow::Update, tr!("firmware.latest_github")),
                    entry("from-file", Flow::Local, tr!("firmware.choose")),
                ],
                theme,
            )))
            .when(!secured, |column| {
                column.child(Card::new().title(tr!("home.secure")).child(setting_rows(
                    [
                        entry("setup", Flow::Setup, tr!("firmware.protect")),
                        entry("resume", Flow::Resume, tr!("firmware.reconcile")),
                    ],
                    theme,
                )))
            })
    }

    fn credentials(&self, cx: &Context<Self>) -> Checkbox {
        Checkbox::new("credentials")
            .checked(self.credentials)
            .label(tr!("firmware.credentials"))
            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                this.credentials = *checked;
                cx.notify();
            }))
    }
    fn backup(&self, cx: &Context<Self>) -> Checkbox {
        Checkbox::new("key-backup")
            .checked(self.backup)
            .label(tr!("firmware.offline"))
            .on_click(cx.listener(|this, checked: &bool, _, cx| {
                this.backup = *checked;
                cx.notify();
            }))
    }
    fn source(&self, cx: &Context<Self>) -> Div {
        let mut column = v_flex().gap_4().child(tr!("firmware.profile"));
        if let Some(size) = self
            .device
            .read(cx)
            .status
            .as_ref()
            .and_then(|s| s.info.flash_chip_size)
        {
            column =
                column.child(rust_i18n::t!("firmware.capacity", value = size >> 20).into_owned());
        }
        if self.flow != Flow::Local {
            let release = self.release.as_ref().map_or_else(
                || tr!("firmware.latest_github").into(),
                |r| messages::isolate_ltr(&r.tag),
            );
            let mut group = Card::new().title(tr!("firmware.latest")).child(
                setting_row(cx.theme()).child(release).child(self.button(
                    "check",
                    Action::Check,
                    cx,
                )),
            );
            if self.release.is_some() {
                group = group.child(Picker::new(&self.profile)).child(
                    h_flex()
                        .justify_end()
                        .child(self.button("download", Action::Download, cx).primary()),
                );
            }
            column = column.child(group);
        }
        column.child(
            Card::new().title(tr!("firmware.local")).child(
                setting_row(cx.theme())
                    .child(div().flex_1().min_w_0().child(tr!("firmware.choose")))
                    .child(self.button("local", Action::Local, cx)),
            ),
        )
    }
    fn device_actions(&self, cx: &Context<Self>) -> Div {
        let repo = self.device.read(cx);
        let mut column = v_flex().gap_3();
        if let Some(chip) = self.expected {
            column = column.child(format!("RP2350 · {chip:016X}"));
        }
        if self.waiting_bootsel {
            column = column.child(wait(tr!("firmware.restarting")));
        } else if self.serial(cx).is_some() {
            column = column
                .child(tr!("firmware.inspected_mode"))
                .child(tr!("pin.check_key"))
                .child(h_flex().child(self.button("bootsel", Action::Restart, cx).primary()));
        } else if !repo.bootsel {
            column = column.child(tr!("firmware.connect"));
        }
        if repo.bootsel || repo.status.is_none() {
            column = column.child(
                h_flex().child(
                    self.button("inspect", Action::Inspect, cx)
                        .disabled(!repo.bootsel),
                ),
            );
        }
        column
    }
    fn image_summary(&self, cx: &Context<Self>) -> Div {
        let mut column = v_flex().gap_2();
        if let Some(image) = &self.image {
            column = column.child(messages::image_label(image));
            if let Some(hash) = image.signer() {
                column = column.child(
                    rust_i18n::t!(
                        "firmware.signer_sha256",
                        value = messages::fingerprint(hash)
                    )
                    .into_owned(),
                );
            }
            if !image.name.is_empty() && (image.is_local || self.details) {
                column = column.child(
                    div().text_sm().child(
                        rust_i18n::t!(
                            "firmware.source_sha256",
                            value = messages::fingerprint(image.source_hash)
                        )
                        .into_owned(),
                    ),
                );
            }
            let mut actions = h_flex()
                .flex_wrap()
                .gap_2()
                .child(self.button("details", Action::Details, cx).ghost());
            if !self.in_progress() && self.flow != Flow::Resume {
                actions = actions.child(self.button("change", Action::Change, cx));
            }
            column = column.child(actions);
            if self.details {
                column = column.child(self.summary(cx));
            }
        }
        column
    }
    fn stage(&self, page: Page, cx: &Context<Self>) -> Div {
        let column = v_flex().gap_4();
        match page {
            Page::Overview => self.overview(cx),
            Page::Intro => column
                .child(div().text_center().child(if self.flow == Flow::Resume {
                    tr!("firmware.reconcile")
                } else {
                    tr!("firmware.protect")
                }))
                .child(
                    Card::new()
                        .title(tr!("firmware.before"))
                        .child(tr!("firmware.prerequisites"))
                        .child(self.credentials(cx))
                        .child(
                            Checkbox::new("permanent")
                                .checked(self.permanent)
                                .label(tr!("firmware.acknowledge"))
                                .on_click(cx.listener(|this, checked: &bool, _, cx| {
                                    this.permanent = *checked;
                                    cx.notify();
                                })),
                        ),
                )
                .child(warning_banner(tr!("firmware.permanent").into(), cx))
                .child(
                    h_flex()
                        .flex_wrap()
                        .justify_between()
                        .gap_2()
                        .child(self.button("reset", Action::Reset, cx))
                        .child(
                            self.button("continue", Action::Continue, cx)
                                .primary()
                                .disabled(!self.credentials || !self.permanent),
                        ),
                ),
            Page::Source => self.source(cx),
            Page::Advanced => column
                .child(Card::new().child(self.summary(cx)))
                .when(self.target.is_none(), |c| c.child(self.device_actions(cx)))
                .when(self.target.as_ref().is_some_and(|t| t.enabled()), |c| {
                    c.child(tr!("firmware.already_enabled"))
                }),
            Page::Device => column
                .when(self.image.is_some(), |c| {
                    c.child(Card::new().child(self.image_summary(cx)))
                })
                .child(self.device_actions(cx)),
            Page::MissingCheckpoint => column
                .child(tr!("firmware.changed_image"))
                .child(h_flex().child(self.button("recovery", Action::Local, cx))),
            Page::Key => {
                let trusted = self.target.as_ref().is_some_and(|t| t.has_trust());
                let mut group = Card::new()
                    .title(tr!("firmware.key"))
                    .child(tr!("firmware.signing"));
                if trusted {
                    group = group.child(tr!("firmware.need_trust"));
                }
                if let Some((path, hash)) = &self.key {
                    let name = path
                        .file_name()
                        .and_then(|n| n.to_str())
                        .filter(|name| {
                            !name.chars().any(|c| {
                                c.is_control()
                                    || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                            })
                        })
                        .unwrap_or("PEM");
                    group = group.child(messages::isolate_ltr(name));
                    if let Some(hash) = hash {
                        group = group.child(messages::fingerprint(*hash));
                    }
                    group = group.child(self.backup(cx)).child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .child(self.button("replace", Action::ChooseKey, cx))
                            .child(
                                self.button("sign", Action::Sign, cx)
                                    .primary()
                                    .disabled(!self.backup),
                            ),
                    );
                } else {
                    group = group.child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .when(!trusted, |r| {
                                r.child(self.button("generate", Action::Generate, cx))
                            })
                            .child(self.button("select", Action::ChooseKey, cx)),
                    );
                }
                column
                    .child(self.image_summary(cx))
                    .child(group)
                    .child(warning_banner(tr!("firmware.loss").into(), cx))
            }
            Page::Recovery => column
                .child(self.image_summary(cx))
                .child(tr!("firmware.recovery"))
                .when(!self.backup, |c| c.child(self.backup(cx)))
                .child(
                    h_flex().child(
                        self.button("export", Action::Export, cx)
                            .primary()
                            .disabled(!self.backup),
                    ),
                ),
            Page::Install => {
                let mut column = column.child(self.image_summary(cx));
                if let (Some(t), Some(i)) = (&self.target, &self.image)
                    && let Err(e) = t.check_image(i)
                {
                    return column.child(warning_banner(messages::diagnostic(&e).into(), cx));
                }
                if self.flow.updating() {
                    column = column
                        .child(tr!("firmware.prerequisites"))
                        .child(self.credentials(cx));
                }
                column.child(tr!("firmware.backup")).child(
                    h_flex().justify_end().child(
                        self.button("flash", Action::Flash, cx)
                            .danger()
                            .disabled(!self.allowed(Action::Flash)),
                    ),
                )
            }
            Page::Reconnect => {
                let message = match self.programmed {
                    Some(Stage::Harden) => tr!("firmware.hardened"),
                    Some(Stage::Trust) => tr!("firmware.trusted"),
                    Some(Stage::Enforce) => tr!("firmware.enforced"),
                    None => tr!("firmware.flashed"),
                };
                let mut column = column.child(message);
                if self.serial(cx).is_some()
                    && self.flow.commissioning()
                    && self.programmed != Some(Stage::Enforce)
                {
                    return column.child(self.device_actions(cx));
                }
                if self.device.read(cx).bootsel
                    && self.programmed != Some(Stage::Harden)
                    && self.programmed != Some(Stage::Enforce)
                    && self
                        .image
                        .as_ref()
                        .is_some_and(|image| image.signer().is_some())
                {
                    column =
                        column.child(h_flex().child(self.button("inspect", Action::Inspect, cx)));
                }
                column
                    .child(wait(if self.device.read(cx).loading {
                        tr!("firmware.check_status")
                    } else {
                        tr!("firmware.wait_normal")
                    }))
                    .child(
                        h_flex().child(
                            labeled_button("verify-refresh", tr!("common.refresh"))
                                .disabled(self.device.read(cx).loading)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.device.update(cx, |repo, cx| repo.refresh(cx))
                                })),
                        ),
                    )
            }
            Page::Boot => column
                .child(tr!("firmware.matched"))
                .child(tr!("firmware.boot_first"))
                .child(h_flex().child(self.button("boot", Action::Boot, cx).primary())),
            Page::Provision(stage) => {
                let action = Action::Provision(stage);
                let mut group = Card::new()
                    .title(action.label())
                    .child(tr!("firmware.boot_verified"))
                    .child(tr!("firmware.matched"))
                    .child(tr!("firmware.exported"));
                if stage == Stage::Trust {
                    group = group.child(self.image_summary(cx));
                } else {
                    group = group.child(self.summary(cx));
                }
                let warning = match stage {
                    Stage::Trust => tr!("firmware.warn_trust"),
                    Stage::Harden => tr!("firmware.warn_harden"),
                    Stage::Enforce => tr!("firmware.warn_enforce"),
                };
                column
                    .child(group)
                    .child(warning_banner(warning.into(), cx))
                    .child(
                        h_flex().justify_end().child(
                            self.button("provision", action, cx)
                                .danger()
                                .disabled(!self.allowed(action)),
                        ),
                    )
            }
            Page::Complete => column
                .child(
                    div()
                        .text_center()
                        .text_xl()
                        .child(if self.flow.commissioning() {
                            tr!("firmware.success")
                        } else {
                            tr!("firmware.updated")
                        }),
                )
                .child(Card::new().child(self.summary(cx)))
                .child(if self.flow.commissioning() {
                    tr!("firmware.keep")
                } else {
                    tr!("firmware.verify_update")
                }),
            Page::Blocked => {
                let mut column = column;
                if let (Some(b), Some(t)) = (&self.booted, &self.target)
                    && let Err(e) = b.next(t)
                {
                    column = column.child(messages::diagnostic(&e));
                }
                column.child(tr!("firmware.stop"))
            }
        }
    }
}
fn on_off(value: bool) -> &'static str {
    if value {
        tr!("home.on")
    } else {
        tr!("home.off")
    }
}
fn wait(text: impl Into<SharedString>) -> Div {
    h_flex()
        .justify_center()
        .gap_3()
        .py_4()
        .child(Spinner)
        .child(div().min_w_0().child(text.into()))
}
impl Render for FirmwareViewModel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.page();
        let theme = cx.theme();
        let title = if page == Page::Overview {
            tr!("nav.firmware")
        } else {
            Action::Start(self.flow).label()
        };
        let subtitle = if self.flow.commissioning() {
            rust_i18n::t!("firmware.step", value = self.step(page)).into_owned()
        } else if page == Page::Overview
            && !self
                .device
                .read(cx)
                .status
                .as_ref()
                .is_some_and(|s| s.secure_boot)
        {
            tr!("pages.firmware").into()
        } else if self.flow == Flow::Advanced {
            tr!("nav.firmware").into()
        } else {
            tr!("firmware.update_note").into()
        };
        let mut content = v_flex().gap_4().w_full();
        let repo = self.device.read(cx);
        if let Some(error) = &repo.error
            && repo.status.is_none()
            && !matches!(error, PFError::NoDevice)
        {
            content = content.child(warning_banner(
                crate::language::device_error(error).into(),
                cx,
            ));
        }
        if self.busy {
            content = content.child(wait(self.feedback.as_ref().map_or_else(
                || tr!("firmware.preparing").into(),
                messages::Feedback::text,
            )));
        } else if self.resetting {
            content = content
                .child(warning_banner(tr!("firmware.discard").into(), cx))
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap_2()
                        .child(self.button("cancel-exit", Action::Reset, cx))
                        .child(self.button("discard", Action::Discard, cx)),
                );
        } else {
            if let Some(f) = &self.feedback
                && f.failed()
                && !matches!(
                    (page, f),
                    (
                        Page::MissingCheckpoint,
                        messages::Feedback::Message("firmware.changed_image")
                    )
                )
            {
                content = content.child(warning_banner(f.text().into(), cx));
            }
            content = content.child(self.stage(page, cx));
            if !matches!(page, Page::Overview | Page::Intro) {
                content = content.child(h_flex().child(self.button("reset", Action::Reset, cx)));
            }
        }
        PageView::preferences(title, subtitle, content, theme)
    }
}
