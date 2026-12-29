// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

use super::messages::{self, Feedback};
use crate::{
    hal::firmware::{
        self, Booted, Checkpoint, Error, Flashed, Image, Inspection, Release, Stage, Target,
    },
    ui::{
        app::AppModels,
        components::{
            dialog::{
                StatusContent, open_modal, open_status_dialog, response_button, response_footer,
                warning_banner,
            },
            form::Entry,
        },
        models::device::{DeviceEvent, DeviceRepo, FirmwareType},
    },
};
use gpui_kit::{
    component::{
        IndexPath, WindowExt,
        button::ButtonVariants,
        input::InputState,
        select::{SelectEvent, SelectItem, SelectState},
    },
    *,
};
use std::{path::PathBuf, sync::Arc};

#[derive(Clone, PartialEq)]
pub(super) struct Profile {
    variant: &'static str,
    label: &'static str,
}

impl Profile {
    const fn new(variant: &'static str, label: &'static str) -> Self {
        Self { variant, label }
    }
}

impl SelectItem for Profile {
    type Value = &'static str;

    fn title(&self) -> SharedString {
        rust_i18n::t!(self.label).into_owned().into()
    }

    fn value(&self) -> &Self::Value {
        &self.variant
    }
}

const PROFILES: &[Profile] = &[
    Profile::new("default", "firmware.standard_4"),
    Profile::new("2mb", "firmware.standard_2"),
    Profile::new("16mb", "firmware.standard_16"),
    Profile::new("display", "firmware.display_16"),
    Profile::new("romu", "firmware.romu_2"),
    Profile::new("pqc", "firmware.pqc_4"),
    Profile::new("fips", "firmware.fips_4"),
    Profile::new("fips-pqc", "firmware.fips_pqc"),
    Profile::new("strong-pin", "firmware.strong_4"),
    Profile::new("strong-pin-pqc", "firmware.strong_pqc"),
    Profile::new("always-uv", "firmware.uv_4"),
    Profile::new("always-uv-pqc", "firmware.uv_pqc"),
    Profile::new("strict-up", "firmware.up_4"),
    Profile::new("strict-up-pqc", "firmware.up_pqc"),
    Profile::new("strict-config", "firmware.strict_4"),
];

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Check,
    Download,
    Local,
    Generate,
    Sign,
    Export,
    Restart,
    Inspect,
    Flash,
    Boot,
    Discard,
    Provision(Stage),
    Reset,
}

impl Action {
    pub fn label(self) -> &'static str {
        let label = match self {
            Self::Check => tr!("firmware.check"),
            Self::Download => tr!("firmware.download"),
            Self::Local => tr!("firmware.open"),
            Self::Generate => tr!("common.generate"),
            Self::Sign => tr!("firmware.sign"),
            Self::Export => tr!("firmware.export"),
            Self::Restart => tr!("firmware.restart"),
            Self::Inspect => tr!("firmware.inspect"),
            Self::Flash => tr!("firmware.flash"),
            Self::Boot => tr!("firmware.boot"),
            Self::Discard => tr!("pin.confirm"),
            Self::Provision(Stage::Trust) => tr!("firmware.trust"),
            Self::Provision(Stage::Harden) => tr!("firmware.harden"),
            Self::Provision(Stage::Enforce) => tr!("firmware.enable_secure_boot"),
            Self::Reset => tr!("firmware.reset"),
        };
        label.trim_end_matches(['…', '.'])
    }

    fn confirmation(self, chip: u64, blank_capacity: Option<u32>) -> (String, &'static str) {
        let (verb, warning) = match self {
            Self::Flash => ("FLASH", tr!("firmware.warn_flash")),
            Self::Provision(Stage::Trust) => ("BACKED UP", tr!("firmware.warn_trust")),
            Self::Provision(Stage::Harden) => ("HARDEN", tr!("firmware.warn_harden")),
            Self::Provision(Stage::Enforce) => ("ENFORCE", tr!("firmware.warn_enforce")),
            _ => unreachable!(),
        };
        let token = match (self, blank_capacity) {
            (Self::Flash, Some(bytes)) => format!("{verb} {}MB {chip:016X}", bytes >> 20),
            _ => format!("{verb} {chip:016X}"),
        };
        (token, warning)
    }
}

enum Outcome {
    Release(Release),
    Image(Image),
    Exported,
    Key([u8; 32]),
    Restart(u64),
    Target(Inspection),
    Flashed(Flashed),
    Booted(Booted),
    Programmed(Stage, Flashed),
}

pub struct FirmwareViewModel {
    pub(super) device: Entity<DeviceRepo>,
    pub(super) release: Option<Arc<Release>>,
    pub(super) profile: Entity<SelectState<Vec<Profile>>>,
    pub(super) image: Option<Arc<Image>>,
    pub(super) target: Option<Target>,
    pub(super) expected: Option<u64>,
    pub(super) flashed: Option<Arc<Flashed>>,
    pub(super) booted: Option<Arc<Booted>>,
    pub(super) saved: bool,
    pub(super) installed: Option<Arc<Image>>,
    pub(super) matched: bool,
    pub(super) awaiting: Option<Stage>,
    pub(super) complete: bool,
    pub(super) resetting: bool,
    observed_chip: Option<u64>,
    ignore_checkpoint: bool,
    pub(super) busy: bool,
    pub(super) feedback: Option<Feedback>,
    progress: Option<WeakEntity<StatusContent>>,
    task: Option<Task<()>>,
}

impl FirmwareViewModel {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, models: &AppModels) -> Self {
        let device = models.device.clone();
        cx.subscribe(&device, |this, device, _: &DeviceEvent, cx| {
            let repo = device.read(cx);
            if let Some(status) = &repo.status
                && let Some(chip) = status.chip_id
            {
                this.observed_chip = Some(chip);
                this.target = None;
                this.installed = None;
                this.matched = false;
                if this.expected == Some(chip)
                    && this.flashed.is_some()
                    && status.secure_boot
                    && this.awaiting.is_none()
                {
                    this.complete = true;
                    this.awaiting = None;
                }
            }
            cx.notify()
        })
        .detach();
        let size = device
            .read(cx)
            .status
            .as_ref()
            .and_then(|s| s.info.flash_chip_size);
        let row = match size.map(|s| s >> 20) {
            Some(2) => 1,
            Some(16) => 2,
            _ => 0,
        };
        let profile = cx.new(|cx| {
            SelectState::new(
                PROFILES.to_vec(),
                Some(IndexPath::default().row(row)),
                window,
                cx,
            )
        });
        cx.subscribe(&profile, |this, _, event, cx| {
            if !this.busy
                && !this.in_progress()
                && let SelectEvent::Confirm(Some(variant)) = event
                && let (Some(release), Some(image)) = (&this.release, &this.image)
                && !image.is_local
                && image.name != release.filename(variant)
            {
                this.clear_image();
                this.feedback = Some(Feedback::Message("firmware.profile"));
                cx.notify();
            }
        })
        .detach();
        Self {
            device: device.clone(),
            profile,
            release: None,
            image: None,
            target: None,
            expected: None,
            flashed: None,
            booted: None,
            saved: false,
            installed: None,
            matched: false,
            awaiting: None,
            complete: false,
            resetting: false,
            observed_chip: device.read(cx).status.as_ref().and_then(|s| s.chip_id),
            ignore_checkpoint: false,
            busy: false,
            feedback: None,
            progress: None,
            task: None,
        }
    }

    pub(super) fn serial(&self, cx: &App) -> Option<String> {
        self.device
            .read(cx)
            .status
            .as_ref()
            .filter(|s| s.firmware_type == FirmwareType::RSKey)
            .map(|s| s.info.serial.clone())
    }

    fn run(
        &mut self,
        status: &'static str,
        work: impl FnOnce() -> Result<Outcome, Error> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.feedback = Some(Feedback::Message(status));
        cx.notify();
        self.task = Some(cx.spawn(async move |view, cx| {
            let result = blocking::unblock(work).await;
            let _ = view.update(cx, |this, cx| {
                this.busy = false;
                let feedback = match result {
                    Ok(outcome) => this.apply(outcome),
                    Err(Error::FlashMismatch(address)) => {
                        this.booted = None;
                        this.flashed = None;
                        this.matched = false;
                        this.installed = None;
                        Feedback::Failure(Error::FlashMismatch(address))
                    }
                    Err(error) => Feedback::Failure(error),
                };
                if let Some(progress) = this.progress.take() {
                    let _ = progress.update(cx, |dialog, cx| {
                        if feedback.failed() {
                            dialog.set_error(feedback.text(), cx);
                        } else {
                            dialog.set_success(feedback.text(), cx);
                        }
                    });
                }
                this.feedback = Some(feedback);
                cx.notify();
            });
        }));
    }

    fn clear_image(&mut self) {
        self.image = None;
        self.flashed = None;
        self.booted = None;
        self.saved = false;
        self.matched = false;
        self.complete = false;
        self.awaiting = None;
        self.resetting = false;
    }

    pub(super) fn in_progress(&self) -> bool {
        self.flashed.is_some() || self.booted.is_some() || self.complete
    }

    fn inspected(&mut self, inspection: Inspection) -> Feedback {
        let Inspection {
            target,
            installed,
            checkpoint,
        } = inspection;
        self.expected = Some(target.chip);
        self.target = Some(target.clone());
        self.installed = None;
        self.matched = false;
        let installed = match installed {
            Ok(image) => image,
            Err(error) => {
                self.booted = None;
                self.flashed = None;
                self.complete = false;
                self.awaiting = None;
                return Feedback::Failure(error);
            }
        };
        let resuming = !self.ignore_checkpoint && self.image.is_none() && checkpoint.is_some();
        if resuming
            && let (Some(record), Some(image)) = (&checkpoint, &installed)
            && record.matches(&target, image)
        {
            self.image = Some(image.clone());
            self.saved = record.recovery_saved;
        }
        self.installed = installed;
        self.matched =
            matches!((&self.image,&self.installed),(Some(a),Some(b)) if a.digest()==b.digest());
        if !self.matched {
            let mismatch = self.in_progress()
                || resuming
                || (self.installed.is_some() && self.image.is_some());
            self.booted = None;
            self.flashed = None;
            self.complete = false;
            self.awaiting = None;
            return if mismatch {
                Feedback::Message("firmware.changed_image")
            } else {
                Feedback::Message("firmware.inspected")
            };
        }
        let Some(image) = self.image.clone() else {
            return Feedback::Failure(Error::InvalidImage);
        };
        let receipt = match Flashed::matched(&target, image) {
            Ok(receipt) => receipt,
            Err(error) => {
                self.booted = None;
                self.flashed = None;
                self.complete = false;
                self.awaiting = None;
                return Feedback::Failure(error);
            }
        };
        self.complete = target.enabled();
        self.awaiting = target.stage();
        if self.observed_chip == Some(target.chip) || self.booted.is_some() {
            self.booted = receipt.observed(target.chip).ok().map(Arc::new);
            self.flashed = None;
        } else {
            self.flashed = Some(Arc::new(receipt));
        }
        Feedback::Message("firmware.matched")
    }

    fn apply(&mut self, outcome: Outcome) -> Feedback {
        match outcome {
            Outcome::Exported => {
                self.saved = true;
                Feedback::Message("firmware.exported")
            }
            Outcome::Release(release) => {
                self.release = Some(Arc::new(release));
                Feedback::Message("firmware.profile")
            }
            Outcome::Image(image) => {
                let signed = image.signer().is_some();
                self.clear_image();
                self.image = Some(Arc::new(image));
                Feedback::Message(if signed {
                    "firmware.signed"
                } else {
                    "firmware.loaded"
                })
            }
            Outcome::Key(hash) => Feedback::KeySaved(hash),
            Outcome::Restart(chip) => {
                self.expected = Some(chip);
                self.observed_chip = Some(chip);
                Feedback::Message("firmware.restarted")
            }
            Outcome::Target(inspection) => self.inspected(inspection),
            Outcome::Flashed(receipt) => {
                self.observed_chip = None;
                self.matched = false;
                self.installed = None;
                self.expected = Some(receipt.chip);
                self.flashed = Some(Arc::new(receipt));
                self.booted = None;
                self.target = None;
                Feedback::Message("firmware.flashed")
            }
            Outcome::Booted(booted) => {
                self.observed_chip = Some(booted.receipt().chip);
                self.booted = Some(Arc::new(booted));
                self.flashed = None;
                Feedback::Message("firmware.booted")
            }
            Outcome::Programmed(stage, receipt) => {
                self.observed_chip = None;
                self.installed = None;
                self.matched = false;
                self.awaiting = match stage {
                    Stage::Trust => Some(Stage::Harden),
                    Stage::Harden => Some(Stage::Enforce),
                    Stage::Enforce => None,
                };
                self.booted = None;
                self.target = None;
                self.flashed = Some(Arc::new(receipt));
                Feedback::Message(match stage {
                    Stage::Trust => "firmware.trusted",
                    Stage::Harden => "firmware.hardened",
                    Stage::Enforce => "firmware.enforced",
                })
            }
        }
    }

    pub(super) fn act(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if self.in_progress()
            && matches!(
                action,
                Action::Local | Action::Download | Action::Generate | Action::Sign
            )
        {
            return;
        }
        match action {
            Action::Check => self.run(
                "firmware.checking",
                || Release::latest().map(Outcome::Release),
                cx,
            ),
            Action::Download => {
                let Some(release) = self.release.clone() else {
                    return;
                };
                let Some(&variant) = self.profile.read(cx).selected_value() else {
                    return;
                };
                self.clear_image();
                self.run(
                    "firmware.downloading",
                    move || release.download(variant).map(Outcome::Image),
                    cx,
                );
            }
            Action::Generate | Action::Local | Action::Sign | Action::Export => {
                self.pick(action, cx)
            }
            Action::Inspect => {
                let expected = self.expected;
                self.target = None;
                self.run(
                    "firmware.reading",
                    move || firmware::inspect(expected).map(Outcome::Target),
                    cx,
                );
            }
            Action::Boot => {
                let (Some(receipt), Some(target)) = (self.flashed.clone(), self.target.take())
                else {
                    return;
                };
                self.run(
                    "firmware.reading",
                    move || {
                        receipt.reboot(&target)?;
                        Ok(Outcome::Flashed((*receipt).clone()))
                    },
                    cx,
                )
            }
            Action::Restart => {
                let Some(serial) = self.serial(cx) else {
                    return;
                };
                let flashed = self
                    .flashed
                    .clone()
                    .filter(|_| self.image.as_ref().is_some_and(|i| i.signer().is_some()));
                let expected = self.expected;
                self.target = None;
                self.run(
                    "pin.check_key",
                    move || match flashed {
                        Some(receipt) => receipt.confirm_boot(&serial).map(Outcome::Booted),
                        None => firmware::enter_bootsel(&serial, expected).map(Outcome::Restart),
                    },
                    cx,
                );
            }
            Action::Reset if self.in_progress() => {
                self.resetting = !self.resetting;
                cx.notify();
            }
            Action::Discard | Action::Reset => {
                self.ignore_checkpoint = true;
                self.clear_image();
                self.installed = None;
                self.observed_chip = None;
                self.target = None;
                self.expected = None;
                self.feedback = None;
                cx.notify();
            }
            Action::Flash | Action::Provision(_) => self.confirm(action, window, cx),
        }
    }

    fn pick(&mut self, action: Action, cx: &mut Context<Self>) {
        if matches!(action, Action::Sign | Action::Export) && self.image.is_none() {
            self.feedback = Some(Feedback::Message("firmware.choose_first"));
            cx.notify();
            return;
        }
        let path: Task<Result<Option<PathBuf>, String>> =
            if matches!(action, Action::Generate | Action::Export) {
                let dir = std::env::home_dir().unwrap_or_default();
                let name = if action == Action::Generate {
                    "rs-key-signing.pem"
                } else {
                    "rs-key-signed.uf2"
                };
                let receiver = cx.prompt_for_new_path(&dir, Some(name));
                cx.spawn(async move |_, _| {
                    receiver
                        .await
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())
                })
            } else {
                let receiver = cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(action.label().into()),
                });
                cx.spawn(async move |_, _| {
                    receiver
                        .await
                        .map_err(|e| e.to_string())?
                        .map(|paths| paths.and_then(|p| p.into_iter().next()))
                        .map_err(|e| e.to_string())
                })
            };
        self.busy = true;
        cx.notify();
        self.task = Some(cx.spawn(async move |view, cx| {
            let result = path.await;
            let _ = view.update(cx, |this, cx| {
                this.busy = false;
                cx.notify();
                let path = match result {
                    Ok(Some(path)) => path,
                    Ok(None) => return,
                    Err(error) => {
                        this.feedback = Some(Feedback::Failure(Error::File(error)));
                        return;
                    }
                };
                if action == Action::Local {
                    this.clear_image();
                }
                let image = this.image.clone();
                let checkpoint = this
                    .target
                    .as_ref()
                    .filter(|_| this.matched)
                    .map(|target| (target.chip, target.stage()));
                let rollback = this.target.as_ref().and_then(Target::rollback);
                this.run(
                    "firmware.preparing",
                    move || match action {
                        Action::Local => Image::local(&path).map(Outcome::Image),
                        Action::Generate => firmware::generate_key(&path).map(Outcome::Key),
                        Action::Sign => image
                            .ok_or(Error::InvalidImage)?
                            .sign(&path, rollback)
                            .map(Outcome::Image),
                        Action::Export => {
                            let image = image.ok_or(Error::InvalidImage)?;
                            image.save_signed(&path)?;
                            if let Some((chip, next)) = checkpoint {
                                Checkpoint::save(chip, &image, next, true)?;
                            }
                            Ok(Outcome::Exported)
                        }
                        _ => unreachable!(),
                    },
                    cx,
                );
            });
        }));
    }

    fn confirm(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(target), Some(image)) = (self.target.clone(), self.image.clone()) else {
            return;
        };
        let chip = target.chip;
        let blank = target.capacity.is_none();
        let displayed = image.clone();
        let view = cx.entity().downgrade();
        let submit = move |window: &mut Window, cx: &mut App, matches: bool| {
            window.close_dialog(cx);
            let _ = view.update(cx, |this, cx| {
                if this.busy {
                    return;
                }
                let progress = open_status_dialog(action.label(), window, cx);
                if !matches {
                    let feedback = Feedback::Mismatch;
                    let message = feedback.text();
                    this.feedback = Some(feedback);
                    let _ = progress.update(cx, |dialog, cx| dialog.set_error(message, cx));
                    cx.notify();
                    return;
                }
                let (target, image) = (target.clone(), image.clone());
                let booted = this.booted.clone();
                let saved = this.saved;
                this.awaiting = target.stage();
                this.target = None;
                let message = tr!("firmware.writing");
                let _ = progress.update(cx, |dialog, cx| dialog.set_loading(message, cx));
                this.progress = Some(progress);
                this.run(
                    "firmware.writing",
                    move || match action {
                        Action::Flash => {
                            target.check_image(&image)?;
                            if image.signer().is_some() {
                                Checkpoint::save(target.chip, &image, target.stage(), saved)?;
                            }
                            firmware::flash(&target, image).map(Outcome::Flashed)
                        }
                        Action::Provision(stage) => {
                            let booted = booted.ok_or(Error::SignedBootRequired)?;
                            if !saved || booted.receipt().image().digest() != image.digest() {
                                return Err(Error::SignedBootRequired);
                            }
                            let receipt = booted.provision(&target, stage)?;
                            let next = match stage {
                                Stage::Trust => Some(Stage::Harden),
                                Stage::Harden => Some(Stage::Enforce),
                                Stage::Enforce => None,
                            };
                            if let Err(e) = Checkpoint::save(target.chip, &image, next, saved) {
                                log::warn!("Could not save verified provisioning stage: {e:?}");
                            }
                            Ok(Outcome::Programmed(stage, receipt))
                        }
                        _ => unreachable!(),
                    },
                    cx,
                );
            });
        };
        action.open_confirmation(chip, blank, displayed, window, cx, submit);
    }
}

impl Action {
    fn open_confirmation(
        self,
        chip: u64,
        blank: bool,
        image: Arc<Image>,
        window: &mut Window,
        cx: &mut App,
        submit: impl Fn(&mut Window, &mut App, bool) + Clone + 'static,
    ) {
        let input = cx.new(|cx| InputState::new(window, cx));
        open_modal(window, cx, move |dialog, _, cx| {
            let (token, warning) = self.confirmation(chip, blank.then_some(image.capacity));
            let signer_line = match image.signer() {
                Some(hash) => rust_i18n::t!(
                    "firmware.signer_sha256",
                    value = messages::fingerprint(hash)
                ),
                None => rust_i18n::t!("firmware.signer_line", value = tr!("firmware.unsigned")),
            };
            let label = if self == Action::Flash && image.signer().is_some() {
                tr!("firmware.flash_signed")
            } else {
                self.label()
            };
            let mut dialog = dialog
                .title(label)
                .child(messages::image_label(&image))
                .child(signer_line.into_owned());
            if self == Self::Flash && blank {
                dialog = dialog.child(tr!("firmware.verify_size"));
            }
            let (input, submit) = (input.clone(), submit.clone());
            dialog
                .child(warning_banner(warning.into(), cx))
                .child(rust_i18n::t!("firmware.type_confirm", token = token).into_owned())
                .child(
                    Entry::new(&input)
                        .monospace()
                        .label(tr!("common.confirmation")),
                )
                .on_ok(|_, _, _| false)
                .overlay_closable(false)
                .footer(response_footer().children(vec![
                    response_button("cancel")
                        .label(tr!("common.cancel"))
                        .on_click(|_, window, cx| window.close_dialog(cx)),
                    response_button("confirm")
                        .danger()
                        .w_full()
                        .flex_none()
                        .label(label)
                        .on_click(move |_, window, cx| {
                            submit(window, cx, *input.read(cx).text() == token);
                        }),
                ]))
        });
    }
}

#[cfg(test)]
pub(crate) fn check_localization(
    view: &Entity<FirmwareViewModel>,
    window: &mut Window,
    cx: &mut App,
) {
    let profile = &view.read(cx).profile;
    assert!(
        PROFILES
            .iter()
            .any(|p| Some(p.value()) == profile.read(cx).selected_value())
    );
    for profile in PROFILES {
        let title = profile.title();
        assert_ne!(title.as_ref(), profile.label);
        let size = match profile.variant {
            "romu" | "2mb" => "2 MB",
            "display" | "16mb" => "16 MB",
            _ => "4 MB",
        };
        assert!(title.contains(size), "{title}");
    }
    let image = Arc::new(Image::example());
    view.update(cx, |this, cx| {
        this.image = Some(image.clone());
        this.feedback = Some(Feedback::Failure(Error::Checksum(image.name.clone())));
        cx.notify();
    });
    window.draw(cx).clear(cx);
    for action in [
        Action::Flash,
        Action::Provision(Stage::Trust),
        Action::Provision(Stage::Harden),
        Action::Provision(Stage::Enforce),
    ] {
        action.open_confirmation(
            0x0100554d454b5352,
            action == Action::Flash,
            image.clone(),
            window,
            cx,
            |_, _, _| panic!("unexpected firmware submission"),
        );
        window.draw(cx).clear(cx);
        assert!(window.has_active_dialog(cx));
        window.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
        window.draw(cx).clear(cx);
        assert!(!window.has_active_dialog(cx));
    }
    view.update(cx, |this, cx| this.act(Action::Reset, window, cx));
    assert!(view.read(cx).image.is_none());
    for next in [
        Some(Stage::Trust),
        Some(Stage::Harden),
        Some(Stage::Enforce),
        None,
    ] {
        view.update(cx, |this, cx| {
            let target = Target::example(&image, next);
            let inspection = || Inspection {
                target: target.clone(),
                installed: Ok(Some(image.clone())),
                checkpoint: None,
            };
            this.apply(Outcome::Image((*image).clone()));
            this.observed_chip = None;
            this.inspected(inspection());
            assert!(this.booted.is_none());
            this.observed_chip = Some(target.chip);
            this.saved = true;
            this.inspected(inspection());
            assert_eq!(this.booted.as_ref().unwrap().next(&target), Ok(next));
            assert_eq!(this.complete, next.is_none());
            cx.notify();
        });
        window.draw(cx).clear(cx);
        view.update(cx, |this, cx| {
            this.act(Action::Reset, window, cx);
            assert!(this.resetting && this.image.is_some());
            this.act(Action::Discard, window, cx);
            assert!(!this.in_progress());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Stage};

    #[test]
    fn confirmation_tokens_preserve_exact_words_and_chip_id() {
        let chip = 0x1234_5678_9abc_def0;
        assert_eq!(
            Action::Flash.confirmation(chip, Some(16 << 20)).0,
            "FLASH 16MB 123456789ABCDEF0"
        );
        assert_eq!(
            Action::Flash.confirmation(chip, None).0,
            "FLASH 123456789ABCDEF0"
        );
        assert_eq!(
            Action::Provision(Stage::Trust).confirmation(chip, None).0,
            "BACKED UP 123456789ABCDEF0"
        );
        assert_eq!(
            Action::Provision(Stage::Harden).confirmation(0xab, None).0,
            "HARDEN 00000000000000AB"
        );
        assert_eq!(
            Action::Provision(Stage::Enforce).confirmation(chip, None).0,
            "ENFORCE 123456789ABCDEF0"
        );
    }
}
