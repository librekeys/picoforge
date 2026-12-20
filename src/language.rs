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

struct Preference(&'static str);
impl Global for Preference {}

const LANGUAGES: [(&str, &str); 3] = [("en", "English"), ("mr", "मराठी"), ("hi", "हिन्दी")];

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

fn apply(choice: &'static str, cx: &mut App) {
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
}
