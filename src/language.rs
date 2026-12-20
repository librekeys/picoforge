//! Application-wide language selection and persistent preference.
use gpui_kit::{
    component::{
        self as gpui_component,
        button::ButtonVariants,
        menu::{DropdownMenu, PopupMenuItem},
    },
    *,
};
use rust_i18n::t;

pub(crate) struct Preference(&'static str);
impl Global for Preference {}

pub(crate) const LANGUAGES: [(&str, &str); 3] =
    [("en", "English"), ("mr", "मराठी"), ("hi", "हिन्दी")];

fn resolve(tag: &str) -> Option<&'static str> {
    let base = tag.split(['-', '_', '.', '@']).next()?;
    LANGUAGES
        .iter()
        .find(|(code, _)| code.eq_ignore_ascii_case(base))
        .map(|p| p.0)
}

fn path() -> std::io::Result<std::path::PathBuf> {
    directories::ProjectDirs::from("in", "suyogtandel", "picoforge")
        .map(|d| d.config_dir().join("language"))
        .ok_or_else(|| std::io::Error::other("Missing configuration directory"))
}

pub(crate) fn apply(choice: &'static str, cx: &mut App) {
    let locale = resolve(choice)
        .or_else(|| sys_locale::get_locale().as_deref().and_then(resolve))
        .unwrap_or("en");
    gpui_component::set_locale(locale);
    cx.set_global(Preference(choice));
}

pub(crate) fn init(cx: &mut App) {
    rust_i18n::extend!(gpui_component);
    let saved = path().and_then(std::fs::read_to_string).unwrap_or_default();
    apply(resolve(saved.trim()).unwrap_or("system"), cx);
}

fn save(choice: &str) -> std::io::Result<()> {
    let file = path()?;
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, choice)
}

pub(crate) fn picker() -> impl IntoElement {
    crate::ui::components::button::action_button("app-language")
        .ghost()
        .label(t!("language.label").into_owned())
        .dropdown_menu_with_anchor(Anchor::TopRight, |menu, _, cx| {
            let current = cx.global::<Preference>().0;
            let system = t!("language.system");
            std::iter::once(("system", system.as_ref()))
                .chain(LANGUAGES)
                .fold(menu, |menu, (code, name)| {
                    menu.item(
                        PopupMenuItem::new(name.to_owned())
                            .checked(current == code)
                            .on_click(move |_, window, cx| {
                                apply(code, cx);
                                cx.refresh_windows();
                                if let Err(err) = save(code) {
                                    log::warn!("Failed to save language: {err}");
                                    crate::ui::components::toast::show(
                                        window,
                                        cx,
                                        t!("language.unsaved").into_owned(),
                                    );
                                }
                            }),
                    )
                })
        })
}

// Some GPUI callbacks retain static labels. Cache each literal separately for
// each supported locale so switching languages never reuses a previous label.
macro_rules! tr {
    ($key:literal) => {{
        static LABELS: [std::sync::OnceLock<String>; crate::language::LANGUAGES.len()] =
            [const { std::sync::OnceLock::new() }; crate::language::LANGUAGES.len()];
        let index = crate::language::locale_index();
        LABELS[index]
            .get_or_init(|| rust_i18n::t!($key).into_owned())
            .as_str()
    }};
}

pub(crate) fn locale_index() -> usize {
    let locale = rust_i18n::locale();
    LANGUAGES
        .iter()
        .position(|(code, _)| *code == &*locale)
        .unwrap_or(0)
}

// Keep protocol labels and select values stable. Translate only their presentation.
pub(crate) fn device_label(label: &str) -> &str {
    match label {
        "20 seconds" => tr!("labels.20_seconds"),
        "30 seconds" => tr!("labels.30_seconds"),
        "45 seconds" => tr!("labels.45_seconds"),
        "6 digits" => tr!("labels.6_digits"),
        "60 seconds" => tr!("labels.60_seconds"),
        "8 digits" => tr!("labels.8_digits"),
        "Unknown" | "unknown" => tr!("home.unknown"),
        "Always" => tr!("piv.always"),
        "Append Enter" => tr!("slots.append_enter"),
        "Authentication" => tr!("labels.authentication"),
        "Authentication (9A)" => tr!("piv.authentication_9a"),
        "Blue" => tr!("labels.blue"),
        "Boot" => tr!("labels.boot"),
        "Cached" => tr!("piv.cached"),
        "Card Authentication (9E)" => tr!("piv.card_authentication_9e"),
        "Challenge-response" => tr!("slots.challenge_response"),
        "Counter-based (HOTP)" => tr!("accounts.counter_based_hotp"),
        "Cyan" => tr!("labels.cyan"),
        "Default" => tr!("piv.default"),
        "Empty" => tr!("openpgp.empty"),
        "Encryption" => tr!("labels.encryption"),
        "Female" => tr!("openpgp.female"),
        "Green" => tr!("labels.green"),
        "Idle" => tr!("labels.idle"),
        "Key Management (9D)" => tr!("piv.key_management_9d"),
        "Magenta" => tr!("labels.magenta"),
        "Male" => tr!("openpgp.male"),
        "Never" => tr!("piv.never"),
        "No" => tr!("home.no"),
        "Not announced" => tr!("openpgp.not_announced"),
        "Not required" => tr!("accounts.not_required"),
        "Off" => tr!("home.off"),
        "On" => tr!("home.on"),
        "Once" => tr!("piv.once"),
        "Processing" => tr!("labels.processing"),
        "Red" => tr!("labels.red"),
        "Signature" => tr!("labels.signature"),
        "Signature (9C)" => tr!("piv.signature_9c"),
        "Slot" => tr!("labels.slot"),
        "Static password" => tr!("slots.static_password"),
        "Time-based (TOTP)" => tr!("accounts.time_based_totp"),
        "Touch" => tr!("accounts.touch"),
        "Touch required" => tr!("accounts.touch_required"),
        "White" => tr!("labels.white"),
        "Yellow" => tr!("labels.yellow"),
        "BOOT" => tr!("events.boot"),
        "MAKE_CREDENTIAL" => tr!("events.make_credential"),
        "GET_ASSERTION" => tr!("events.get_assertion"),
        "RESET" => tr!("events.reset"),
        "PIN_SET" => tr!("events.pin_set"),
        "PIN_CHANGE" => tr!("events.pin_change"),
        "PIN_LOCKOUT" => tr!("events.pin_lockout"),
        "CFG_MIN_PIN" => tr!("events.cfg_min_pin"),
        "CFG_ENTERPRISE_ATT" => tr!("events.cfg_enterprise_att"),
        "LOCK_ENGAGE" => tr!("events.lock_engage"),
        "LOCK_RELEASE" => tr!("events.lock_release"),
        "BACKUP_EXPORT" => tr!("events.backup_export"),
        "BACKUP_LOAD" => tr!("events.backup_load"),
        "BACKUP_FINALIZE" => tr!("events.backup_finalize"),
        "U2F_REGISTER" => tr!("events.u2f_register"),
        "U2F_AUTH" => tr!("events.u2f_auth"),
        "CHECKPOINT" => tr!("events.checkpoint"),
        "ATT_IMPORT" => tr!("events.att_import"),
        "ATT_CLEAR" => tr!("events.att_clear"),
        "CFG_ALWAYS_UV" => tr!("events.cfg_always_uv"),
        "CONFIG_WRITE" => tr!("events.config_write"),
        "otp" => "OTP",
        "oath" => "OATH",
        "piv" => "PIV",
        "openpgp" => "OpenPGP",
        "fido_reset" => tr!("offboard.reset"),
        "org_attestation" => tr!("attestation.attestation_status"),
        _ => label,
    }
}

// Keep unrecognized device diagnostics intact, including status codes.
pub(crate) fn diagnostic(message: &str) -> String {
    for (prefix, key) in [
        ("Device Error: ", "errors.device"),
        ("PCSC Error: ", "errors.pcsc"),
        ("IO/Hex Error: ", "errors.io"),
        ("status unavailable: ", "offboard.unavailable"),
    ] {
        if let Some(reason) = message.strip_prefix(prefix) {
            return t!(key, reason = diagnostic(reason)).into_owned();
        }
    }
    match message {
        "Invalid base32 secret" => tr!("accounts.invalid_base32_secret"),
        "Missing account name" => tr!("accounts.enter_an_account_name"),
        "Empty secret" | "Missing secret" => tr!("errors.missing_secret"),
        "Missing credential type" | "Type must be totp or hotp" => tr!("errors.otp_type"),
        "chain is neither PEM nor DER" => tr!("errors.chain_format"),
        "truncated PEM certificate" => tr!("errors.pem_incomplete"),
        "bad base64 in certificate" => tr!("errors.certificate_base64"),
        "attestation key must be P-256" => tr!("errors.attestation_curve"),
        "Unsupported key algorithm" => tr!("errors.key_algo"),
        "Unsupported RSA key size" => tr!("errors.rsa_size"),
        "Unsupported EC curve (only P-256/P-384)" => tr!("errors.ec_curve"),
        "No device found" => tr!("errors.no_device"),
        "device requires a PIN — enter it" => tr!("errors.pin_required"),
        "denied — no touch within the window (press the button when the LED blinks)" => {
            tr!("errors.timeout")
        }
        "device is not locked" => tr!("errors.unlocked"),
        "No PIN-protected management key on this card" => tr!("errors.no_key"),
        "Invalid PIN" | "Incorrect PIN" => tr!("errors.invalid_pin"),
        "PIN must be at least 4 characters" => tr!("pin.minimum"),
        "PIN must be less than 64 characters" => tr!("errors.pin_maximum"),
        "New PIN violates policy (e.g. too short)." => tr!("errors.pin_policy"),
        "Invalid current PIN (0x31). Please check that you entered the correct PIN." => tr!("errors.current_pin"),
        "PIN blocked (0x32). Device reset may be required." => tr!("errors.pin_blocked"),
        "Cannot decrease minimum PIN length. The FIDO2 security policy only allows increasing the minimum PIN length, not decreasing it. A device reset is required to lower the minimum." => tr!("errors.pin_decrease"),
        "PIN blocked" => tr!("errors.blocked"),
        _ if message
            .ends_with(": operation not allowed (already sealed, or no OTP DEVK provisioned)") =>
        {
            tr!("errors.denied")
        }
        _ => message,
    }
    .to_owned()
}

#[cfg(test)]
mod tests {
    use super::{resolve, t};
    #[test]
    fn locale_matching() {
        assert_eq!(resolve("MR_in.UTF-8"), Some("mr"));
        assert_eq!(resolve("hi-IN"), Some("hi"));
        assert_eq!(resolve("en-GB"), Some("en"));
        assert_eq!(resolve("fr"), None);
    }

    #[test]
    fn embedded_translations() {
        assert_eq!(t!("nav.home", locale = "mr"), "मुख्यपृष्ठ");
        assert_eq!(t!("nav.home", locale = "hi"), "होम");
        assert_eq!(t!("nav.home", locale = "fr"), "Home");
        assert_eq!(t!("nav.count", locale = "hi", count = 3), "सुरक्षा कुंजियाँ: 3");
        assert_eq!(
            t!("gpui_component.Input.Select All", locale = "mr"),
            "सर्व निवडा"
        );
    }

    #[test]
    fn catalogs_match_english_keys_and_parameters() {
        fn catalog(source: &str) -> std::collections::BTreeMap<&str, Vec<&str>> {
            let mut entries = std::collections::BTreeMap::new();
            for line in source
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with('#'))
            {
                let (key, value) = line.split_once('=').expect("expected a translation");
                assert!(!value.trim().trim_matches('"').trim().is_empty(), "{key}");
                let mut params: Vec<_> = value
                    .split("%{")
                    .skip(1)
                    .map(|part| part.split_once('}').expect("unclosed placeholder").0)
                    .collect();
                params.sort_unstable();
                assert!(
                    entries.insert(key.trim(), params).is_none(),
                    "duplicate {key}"
                );
            }
            entries
        }
        let reference = catalog(include_str!("../locales/en.toml"));
        for source in [
            include_str!("../locales/mr.toml"),
            include_str!("../locales/hi.toml"),
        ] {
            let translated = catalog(source);
            for (key, args) in &reference {
                assert_eq!(translated.get(key), Some(args), "{key}");
            }
            assert_eq!(translated.len(), reference.len());
        }
    }
}
