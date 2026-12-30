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
            dialog::{open_sized_modal, response_button, response_footer},
            form::Entry,
        },
        models::device::{DeviceEvent, DeviceRepo, FirmwareType},
    },
};
use gpui_kit::{
    component::{
        ActiveTheme, Disableable, IndexPath, WindowExt,
        button::ButtonVariants,
        input::InputState,
        select::{SelectEvent, SelectItem, SelectState},
        v_flex,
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
pub(super) enum Flow {
    Overview,
    Advanced,
    Update,
    Local,
    Setup,
    Resume,
}
impl Flow {
    pub(super) fn commissioning(self) -> bool {
        matches!(self, Self::Setup | Self::Resume)
    }
    pub(super) fn updating(self) -> bool {
        matches!(self, Self::Update | Self::Local)
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Action {
    Start(Flow),
    Continue,
    ChooseKey,
    Details,
    Change,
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
            Self::Start(flow) => match flow {
                Flow::Setup => tr!("firmware.setup"),
                Flow::Resume => tr!("firmware.resume_setup"),
                Flow::Update => tr!("firmware.update"),
                Flow::Local => tr!("firmware.from_file"),
                Flow::Advanced => tr!("firmware.advanced"),
                Flow::Overview => tr!("common.close"),
            },
            Self::Continue => tr!("firmware.continue"),
            Self::ChooseKey => tr!("firmware.choose_key"),
            Self::Details => tr!("firmware.details"),
            Self::Change => tr!("common.change"),
            Self::Check => tr!("firmware.check"),
            Self::Download => tr!("firmware.download"),
            Self::Local => tr!("firmware.open"),
            Self::Generate => tr!("firmware.create_key"),
            Self::Sign => tr!("firmware.sign"),
            Self::Export => tr!("firmware.export"),
            Self::Restart => tr!("firmware.restart"),
            Self::Inspect => tr!("firmware.inspect"),
            Self::Flash => tr!("firmware.flash"),
            Self::Boot => tr!("firmware.boot"),
            Self::Discard => tr!("firmware.exit"),
            Self::Provision(Stage::Trust) => tr!("firmware.trust"),
            Self::Provision(Stage::Harden) => tr!("firmware.harden"),
            Self::Provision(Stage::Enforce) => tr!("firmware.enable_secure_boot"),
            Self::Reset => tr!("firmware.exit"),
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
    Exported(PathBuf),
    RecoveryMissing(Error),
    Key(PathBuf, Option<[u8; 32]>),
    Signed(Image),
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
    pub(super) recovery: Option<PathBuf>,
    pub(super) writing: Option<Action>,
    pub(super) installed: Option<Arc<Image>>,
    pub(super) matched: bool,
    pub(super) complete: bool,
    pub(super) resetting: bool,
    observed_chip: Option<u64>,
    pub(super) flow: Flow,
    pub(super) prepared: bool,
    pub(super) credentials: bool,
    pub(super) permanent: bool,
    pub(super) backup: bool,
    pub(super) details: bool,
    pub(super) key: Option<(PathBuf, Option<[u8; 32]>)>,
    pub(super) waiting_bootsel: bool,
    pub(super) programmed: Option<Stage>,
    secure_update: bool,
    pub(super) blocked: bool,
    pub(super) busy: bool,
    pub(super) feedback: Option<Feedback>,

    task: Option<Task<()>>,
}

fn verify_recovery(path: &std::path::Path, image: &Image) -> Result<(), Error> {
    let recovered = Image::local(path)?;
    if recovered.signer().is_none()
        || recovered.signer() != image.signer()
        || recovered.digest() != image.digest()
    {
        return Err(Error::InvalidImage);
    }
    Ok(())
}

impl FirmwareViewModel {
    pub(crate) fn connection_hint(&self) -> Option<&'static str> {
        if self.busy
            && let Some(Feedback::Message(key)) = &self.feedback
        {
            return match *key {
                "pin.check_key" => Some("firmware.touch"),
                "firmware.writing" => Some("firmware.write_status"),
                "firmware.reading" => Some("firmware.check_status"),
                _ => None,
            };
        }
        if self.waiting_bootsel {
            return Some("firmware.restart_status");
        }
        (self.flashed.is_some() && self.target.is_none() && !self.complete && !self.blocked)
            .then_some("firmware.reconnect_status")
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>, models: &AppModels) -> Self {
        let device = models.device.clone();
        cx.subscribe(&device, |this, device, _: &DeviceEvent, cx| {
            let repo = device.read(cx);
            if this.complete && repo.status.as_ref().and_then(|s| s.chip_id) != this.expected {
                this.complete = false;
            }
            if !repo.bootsel || repo.status.is_some() {
                this.target = None;
                this.installed = None;
                this.matched = false;
            }
            if let Some(status) = &repo.status
                && status.firmware_type == FirmwareType::RSKey
                && let Some(chip) = status.chip_id
            {
                this.observe_boot(
                    chip,
                    status.boot_known.then_some(status.secure_boot),
                    status.hardening,
                );
            }
            this.inspect_when_ready(cx);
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
            recovery: None,
            writing: None,
            installed: None,
            matched: false,
            complete: false,
            resetting: false,
            observed_chip: device.read(cx).status.as_ref().and_then(|s| s.chip_id),
            flow: Flow::Overview,
            prepared: false,
            credentials: false,
            permanent: false,
            backup: false,
            details: false,
            key: None,
            waiting_bootsel: false,
            programmed: None,
            secure_update: false,
            blocked: false,
            busy: false,
            feedback: None,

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

    fn observe_boot(&mut self, chip: u64, secure: Option<bool>, hardening: Option<bool>) {
        if self.expected.is_some_and(|id| id != chip) {
            self.complete = false;
            self.feedback = Some(Feedback::Failure(Error::WrongChip));
            return;
        }
        if matches!(self.feedback, Some(Feedback::Failure(Error::WrongChip))) {
            self.feedback = None;
        }
        self.observed_chip = Some(chip);
        let Some(receipt) = &self.flashed else { return };
        if self.busy || self.blocked || receipt.observed(chip).is_err() {
            return;
        }
        let enforced = self.programmed == Some(Stage::Enforce);
        if !self.flow.updating() && !enforced {
            return;
        }
        self.complete = (!self.secure_update && !enforced || secure == Some(true))
            && (!enforced || hardening != Some(false));
        self.feedback = (!self.complete).then_some(Feedback::Message("firmware.unverified"));
    }

    fn inspect_when_ready(&mut self, cx: &mut Context<Self>) {
        let repo = self.device.read(cx);
        if self.waiting_bootsel
            && !self.busy
            && self.expected.is_some()
            && repo.bootsel
            && repo.status.is_none()
        {
            self.inspect(cx);
        }
    }

    fn inspect(&mut self, cx: &mut Context<Self>) {
        self.waiting_bootsel = false;
        self.target = None;
        let expected = self.expected;
        self.run(
            "firmware.reading",
            move || firmware::inspect(expected).map(Outcome::Target),
            cx,
        );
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
                this.writing = None;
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
                this.blocked |= matches!(
                    &feedback,
                    Feedback::Failure(
                        Error::OtpCopies(_)
                            | Error::IncompleteKey(_)
                            | Error::Otp(..)
                            | Error::OtpMismatch(_)
                            | Error::RebootAfterOtp(_)
                            | Error::Locked
                            | Error::NoTrustedKey
                            | Error::Occupied
                    )
                );
                this.feedback = Some(feedback);
                this.inspect_when_ready(cx);
                if this.flashed.is_some()
                    && this.target.is_none()
                    && !this.blocked
                    && this.device.read(cx).status.is_some()
                {
                    this.device.update(cx, |repo, cx| repo.refresh(cx));
                }
                cx.notify();
            });
        }));
    }

    fn clear_image(&mut self) {
        self.key = None;
        self.backup = false;
        self.details = false;
        self.image = None;
        self.flashed = None;
        self.booted = None;
        self.recovery = None;
        self.matched = false;
        self.complete = false;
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
        if self.expected.is_some_and(|chip| chip != target.chip) {
            return Feedback::Failure(Error::WrongChip);
        }
        self.expected = Some(target.chip);
        self.target = Some(target.clone());
        self.installed = None;
        self.matched = false;
        let installed = match installed {
            Ok(image) => image,
            Err(error) => {
                self.target = None;
                self.booted = None;
                self.flashed = None;
                self.complete = false;
                return Feedback::Failure(error);
            }
        };
        if self.secure_update && !target.enabled() {
            self.target = None;
            return Feedback::Failure(Error::DeviceChanged);
        }
        self.secure_update |= target.enabled();
        if self.flow == Flow::Advanced
            || (self.flow.updating() && self.flashed.is_none())
            || (self.flow.commissioning()
                && target.enabled()
                && self.programmed != Some(Stage::Enforce))
        {
            self.installed = installed;
            return Feedback::Message("firmware.inspected");
        }
        let resuming = self.flow == Flow::Resume && self.image.is_none();
        if resuming
            && let (Some(record), Some(image)) = (&checkpoint, &installed)
            && record.matches(&target, image)
        {
            self.image = Some(image.clone());
            self.recovery = None;
        }
        self.installed = installed;
        self.matched = matches!((&self.image,&self.installed),(Some(a),Some(b))
            if a.signer().is_some() && a.digest()==b.digest());
        if !self.matched {
            let mismatch = self.in_progress() || self.flow == Flow::Resume;
            self.blocked |= mismatch && self.flow != Flow::Resume;
            self.booted = None;
            self.flashed = None;
            self.complete = false;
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
                self.target = None;
                self.booted = None;
                self.flashed = None;
                self.complete = false;
                return Feedback::Failure(error);
            }
        };
        self.complete = false;
        if self.flow.commissioning()
            && (self.observed_chip == Some(target.chip) || self.booted.is_some())
        {
            self.booted = receipt.observed(target.chip).ok().map(Arc::new);
            self.flashed = None;
        } else {
            self.flashed = Some(Arc::new(receipt));
        }
        Feedback::Message("firmware.matched")
    }

    fn apply(&mut self, outcome: Outcome) -> Feedback {
        match outcome {
            Outcome::RecoveryMissing(error) => {
                self.recovery = None;
                Feedback::Failure(error)
            }
            Outcome::Exported(path) => {
                self.recovery = Some(path);
                Feedback::Message("firmware.exported")
            }
            Outcome::Release(release) => {
                self.release = Some(Arc::new(release));
                Feedback::Message("firmware.profile")
            }
            Outcome::Image(image) => {
                let signed = image.signer().is_some();
                if self.flow == Flow::Resume && !signed {
                    return Feedback::Failure(Error::SignedBootRequired);
                }
                self.clear_image();
                if self.flow == Flow::Resume {
                    self.target = None;
                }
                self.image = Some(Arc::new(image));
                Feedback::Message(if signed {
                    "firmware.signed"
                } else {
                    "firmware.loaded"
                })
            }
            Outcome::Key(path, hash) => {
                self.key = Some((path, hash));
                self.backup = false;
                hash.map_or(Feedback::Message("firmware.signing"), Feedback::KeySaved)
            }
            Outcome::Signed(image) => {
                self.key = None;
                self.image = Some(Arc::new(image));
                Feedback::Message("firmware.signed")
            }

            Outcome::Restart(chip) => {
                self.waiting_bootsel = true;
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
                self.waiting_bootsel = true;
                self.observed_chip = Some(booted.receipt().chip);
                self.booted = Some(Arc::new(booted));
                self.flashed = None;
                Feedback::Message("firmware.booted")
            }
            Outcome::Programmed(stage, receipt) => {
                self.programmed = Some(stage);
                self.observed_chip = None;
                self.installed = None;
                self.matched = false;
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
                Action::Local
                    | Action::Download
                    | Action::Generate
                    | Action::Sign
                    | Action::ChooseKey
                    | Action::Change
            )
        {
            return;
        }
        match action {
            Action::Start(flow) => {
                if self.flow != Flow::Overview {
                    return;
                }
                let status = self
                    .device
                    .read(cx)
                    .status
                    .as_ref()
                    .filter(|s| s.firmware_type == FirmwareType::RSKey);
                if flow.commissioning() && status.is_some_and(|s| s.secure_boot) {
                    return;
                }
                self.expected = status.and_then(|s| s.chip_id);
                self.observed_chip = self.expected;
                self.secure_update = status.is_some_and(|s| s.secure_boot);
                self.flow = flow;
                self.prepared = !flow.commissioning();
                cx.notify();
                if flow == Flow::Update {
                    self.act(Action::Check, window, cx)
                }
                if flow == Flow::Local {
                    self.pick(Action::Local, cx)
                }
            }
            Action::Continue => {
                if self.credentials && self.permanent {
                    self.prepared = true;
                    cx.notify();
                }
            }
            Action::Details => {
                self.details = !self.details;
                cx.notify();
            }
            Action::Change => {
                self.clear_image();
                self.feedback = None;
                cx.notify();
            }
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
            Action::Generate | Action::Local | Action::ChooseKey | Action::Export => {
                self.pick(action, cx)
            }
            Action::Sign => {
                let (Some((path, hash)), Some(image), Some(target)) =
                    (self.key.clone(), self.image.clone(), self.target.clone())
                else {
                    return;
                };
                if !self.backup {
                    return;
                }
                self.run(
                    "firmware.preparing",
                    move || {
                        let signed = image.sign(&path, target.rollback())?;
                        if hash.is_some() && signed.signer() != hash {
                            return Err(Error::InvalidPem);
                        }
                        target.check_image(&signed)?;
                        Ok(Outcome::Signed(signed))
                    },
                    cx,
                );
            }
            Action::Inspect => self.inspect(cx),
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
            Action::Reset
                if (self.in_progress() || self.programmed.is_some() || self.blocked)
                    && !self.complete
                    && self.flow.commissioning() =>
            {
                self.resetting = !self.resetting;
                cx.notify();
            }
            Action::Discard | Action::Reset => {
                self.flow = Flow::Overview;
                self.prepared = false;
                self.credentials = false;
                self.permanent = false;
                self.waiting_bootsel = false;
                self.blocked = false;
                self.programmed = None;
                self.secure_update = false;
                self.release = None;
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
        if matches!(action, Action::ChooseKey | Action::Export) && self.image.is_none() {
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
        self.feedback = None;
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

                this.run(
                    "firmware.preparing",
                    move || match action {
                        Action::Local => Image::local(&path).map(Outcome::Image),
                        Action::Generate => {
                            firmware::generate_key(&path).map(|hash| Outcome::Key(path, Some(hash)))
                        }
                        Action::ChooseKey => Ok(Outcome::Key(path, None)),
                        Action::Export => {
                            let image = image.ok_or(Error::InvalidImage)?;
                            image.save_signed(&path)?;
                            verify_recovery(&path, &image)?;
                            if let Some((chip, next)) = checkpoint {
                                Checkpoint::save(chip, &image, next, true)?;
                            }
                            Ok(Outcome::Exported(path))
                        }
                        _ => unreachable!(),
                    },
                    cx,
                );
            });
        }));
    }

    pub(super) fn allowed(&self, action: Action) -> bool {
        let (Some(target), Some(image)) = (&self.target, &self.image) else {
            return false;
        };
        if self.busy
            || self.blocked
            || self.complete
            || self.resetting
            || !self.credentials
            || self.expected != Some(target.chip)
            || target.check_image(image).is_err()
        {
            return false;
        }
        if self.flow.commissioning() && (!self.permanent || !self.prepared || target.enabled()) {
            return false;
        }
        if image.signer().is_some() && (self.recovery.is_none() || !self.backup) {
            return false;
        }
        match action {
            Action::Flash => {
                !self.in_progress()
                    && (self.flow.updating() && (!self.secure_update || target.enabled())
                        || self.flow == Flow::Setup && image.signer().is_some())
            }
            Action::Provision(stage) => {
                self.flow.commissioning()
                    && self.matched
                    && self.recovery.is_some()
                    && self.backup
                    && self.booted.as_ref().is_some_and(|b| {
                        Arc::ptr_eq(b.receipt().image(), image) && b.next(target) == Ok(Some(stage))
                    })
            }
            _ => false,
        }
    }

    fn confirm(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(target), Some(image)) = (self.target.clone(), self.image.clone()) else {
            return;
        };
        if !self.allowed(action) {
            return;
        }
        let chip = target.chip;
        let blank = target.capacity.is_none();
        let displayed = image.clone();
        let view = cx.entity().downgrade();
        let submit = move |window: &mut Window, cx: &mut App, matches: bool| {
            window.close_dialog(cx);
            let _ = view.update(cx, |this, cx| {
                if !matches
                    || !this.allowed(action)
                    || this.target.as_ref() != Some(&target)
                    || !this.image.as_ref().is_some_and(|i| Arc::ptr_eq(i, &image))
                {
                    this.feedback = Some(Feedback::Mismatch);
                    cx.notify();
                    return;
                }
                this.secure_update |= target.enabled();
                let (target, image) = (target.clone(), image.clone());
                let booted = this.booted.clone();
                let recovery = this.recovery.clone();
                let saved = recovery.is_some();
                this.writing = Some(action);
                this.target = None;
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
                            if let Err(error) = verify_recovery(
                                recovery.as_deref().ok_or(Error::SignedBootRequired)?,
                                &image,
                            ) {
                                return Ok(Outcome::RecoveryMissing(error));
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
        window
            .observe(&input, cx, |_, window, _| window.refresh())
            .detach();
        open_sized_modal(window, cx, 560., move |dialog, window, cx| {
            let theme = cx.theme();
            let (token, warning) = self.confirmation(chip, blank.then_some(image.capacity));
            let label = if self == Action::Flash && image.signer().is_some() {
                tr!("firmware.flash_signed")
            } else {
                self.label()
            };
            let mono = || div().font_family(theme.mono_font_family.clone());
            let mut details =
                v_flex().gap_1().text_sm().min_w_0().child(
                    mono().child(messages::isolate_ltr(format_args!("RP2350 · {chip:016X}"))),
                );
            if self == Self::Flash {
                details = details.child(messages::image_label(&image));
            }
            if matches!(self, Self::Flash | Self::Provision(Stage::Trust)) {
                details = if let Some(hash) = image.signer() {
                    details
                        .child(
                            div().mt_2().text_color(theme.muted_foreground).child(
                                rust_i18n::t!("firmware.signer_sha256", value = "")
                                    .trim()
                                    .to_owned(),
                            ),
                        )
                        .child(mono().child(messages::dialog_fingerprint(hash)))
                } else {
                    details.child(
                        rust_i18n::t!("firmware.signer_line", value = tr!("firmware.unsigned"))
                            .into_owned(),
                    )
                };
            }
            let mut notice = v_flex().gap_1().text_sm().child(warning);
            if self == Self::Flash && blank {
                notice = notice.child(tr!("firmware.verify_size"));
            }
            let (input, submit) = (input.clone(), submit.clone());
            let phrase = messages::isolate_ltr(&token);
            let prompt =
                rust_i18n::t!("firmware.type_confirm", token = phrase.clone()).into_owned();
            let instruction = v_flex().gap_1().text_sm();
            let instruction = if let Some(prefix) = prompt.strip_suffix(&phrase) {
                instruction
                    .child(prefix.trim_end().to_owned())
                    .child(mono().font_weight(FontWeight::SEMIBOLD).child(phrase))
            } else {
                instruction.child(prompt)
            };
            let entry = Entry::new(&input)
                .monospace()
                .label(tr!("common.confirmation"));
            let matches = move |cx: &App| exact_phrase(&input.read(cx).text().to_string(), &token);
            let cancel = response_button("cancel")
                .label(tr!("common.cancel"))
                .on_click(|_, window, cx| window.close_dialog(cx));
            let confirm = response_button("confirm")
                .danger()
                .disabled(!matches(cx))
                .label(label)
                .on_click(move |_, window, cx| submit(window, cx, matches(cx)));
            let footer = if window.viewport_size().width < px(580.) || label.chars().count() > 27 {
                response_footer()
                    .children([cancel.w_full().flex_none(), confirm.w_full().flex_none()])
            } else {
                response_footer().children([cancel, confirm])
            };
            dialog
                .title(label)
                .child(
                    v_flex()
                        .w_full()
                        .gap_5()
                        .child(notice)
                        .child(details.bg(theme.muted).rounded_lg().p_3())
                        .child(v_flex().gap_2().child(instruction).child(entry)),
                )
                .on_ok(|_, _, _| false)
                .overlay_closable(false)
                .footer(footer)
        });
    }
}

fn exact_phrase(input: &str, token: &str) -> bool {
    input == token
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
    view.update(cx, |this, cx| {
        let target = Target::example(&image, Some(Stage::Harden));
        let record = |chip: u64| {
            serde_json::from_value::<Checkpoint>(serde_json::json!({
                "version":1,"chip":chip,"capacity":image.capacity,"digest":image.digest(),
                "signer":image.signer().unwrap(),"next":Stage::Harden,"recovery_saved":true
            }))
            .unwrap()
        };
        let inspect = |chip| Inspection {
            target: target.clone(),
            installed: Ok(Some(image.clone())),
            checkpoint: Some(record(chip)),
        };
        this.flow = Flow::Resume;
        this.expected = Some(target.chip);
        this.observed_chip = None;
        assert!(this.inspected(inspect(target.chip + 1)).failed());
        assert!(this.image.is_none() && !this.in_progress());
        assert!(!this.inspected(inspect(target.chip)).failed());
        assert!(this.matched && this.flashed.is_some() && this.booted.is_none());
        assert!(this.recovery.is_none());
        assert!(!this.allowed(Action::Provision(Stage::Harden)));
        this.act(Action::Discard, window, cx);
    });
    for flow in [Flow::Setup, Flow::Resume] {
        view.update(cx, |this, cx| {
            this.flow = flow;
            this.act(Action::Continue, window, cx);
            assert!(!this.prepared);
            cx.notify();
        });
        window.draw(cx).clear(cx);
        view.update(cx, |this, cx| {
            this.credentials = true;
            this.permanent = true;
            this.act(Action::Continue, window, cx);
            assert!(this.prepared);
        });
        window.draw(cx).clear(cx);
        view.update(cx, |this, cx| this.act(Action::Reset, window, cx));
    }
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
            this.flow = Flow::Setup;
            this.prepared = true;
            this.credentials = true;
            this.permanent = true;
            this.apply(Outcome::Image((*image).clone()));
            this.observed_chip = None;
            this.inspected(inspection());
            assert!(this.booted.is_none());
            this.observed_chip = Some(target.chip);
            this.inspected(inspection());
            if next.is_none() {
                assert!(!this.complete && this.booted.is_none());
                this.flow = Flow::Update;
                this.secure_update = true;
                this.backup = true;
                this.recovery = Some("test.uf2".into());
                assert!(this.allowed(Action::Flash));
                assert!(!this.allowed(Action::Provision(Stage::Enforce)));
                this.apply(Outcome::Flashed(
                    Flashed::matched(&target, image.clone()).unwrap(),
                ));
                this.observe_boot(target.chip + 1, Some(true), None);
                assert!(!this.complete);
                this.observe_boot(target.chip, None, None);
                assert!(!this.complete);
                this.observe_boot(target.chip, Some(true), None);
                assert!(this.complete);
                cx.notify();
                return;
            }
            let action = Action::Provision(next.unwrap());
            assert!(!this.allowed(action));
            this.backup = true;
            assert!(!this.allowed(action));
            this.recovery = Some("test.uf2".into());
            assert!(this.allowed(action));
            this.credentials = false;
            assert!(!this.allowed(action));
            this.credentials = true;
            assert_eq!(this.booted.as_ref().unwrap().next(&target), Ok(next));
            assert!(!this.complete);
            if next == Some(Stage::Enforce) {
                let receipt = this.booted.as_ref().unwrap().receipt().clone();
                this.apply(Outcome::Programmed(Stage::Enforce, receipt));
                assert!(!this.complete);
                this.observe_boot(target.chip, Some(false), None);
                assert!(!this.complete);
                this.observe_boot(target.chip, Some(true), Some(false));
                assert!(!this.complete);
                this.observe_boot(target.chip, Some(true), None);
                assert!(this.complete);
            }
            cx.notify();
        });
        window.draw(cx).clear(cx);
        view.update(cx, |this, cx| {
            this.act(Action::Reset, window, cx);
            if matches!(next, Some(Stage::Trust | Stage::Harden)) {
                assert!(this.resetting && this.image.is_some());
            }
            this.act(Action::Discard, window, cx);
            assert!(!this.in_progress());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, Image, Stage, exact_phrase, verify_recovery};

    #[test]
    fn missing_recovery_cannot_authorize_provisioning() {
        assert!(verify_recovery(std::path::Path::new(""), &Image::example()).is_err());
    }

    #[test]
    fn confirmation_rejects_edits_and_wrong_chip() {
        for action in [
            Action::Flash,
            Action::Provision(Stage::Trust),
            Action::Provision(Stage::Harden),
            Action::Provision(Stage::Enforce),
        ] {
            let token = action.confirmation(0xabc, None).0;
            assert!(exact_phrase(&token, &token));
            for invalid in [
                String::new(),
                token.to_lowercase(),
                format!("{token} "),
                action.confirmation(0xabd, None).0,
            ] {
                assert!(!exact_phrase(&invalid, &token));
            }
        }
    }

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
