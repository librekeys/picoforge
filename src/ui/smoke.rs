//! Real GPUI layout and focus checks, without a display server or security key.

use super::app::{ApplicationRoot, Destination};
use super::components::dialog;
use crate::hal::types::{
    DeviceInfo, DeviceMethod, FirmwareType, FullDeviceStatus, StoredCredential,
};
use gpui_kit::base;
use gpui_kit::component::{ActiveTheme, Theme, ThemeMode, ThemeSet, WindowExt};
use gpui_kit::{App, AppContext, Entity, Keystroke, Window, WindowOptions, font, px, size};
use std::{rc::Rc, time::Duration};

fn connected_device() -> FullDeviceStatus {
    FullDeviceStatus {
        info: DeviceInfo {
            serial: "EXAMPLE".into(),
            firmware_version: "1.0".into(),
            flash_used: Some(100),
            flash_total: Some(1000),
            manufacturer: None,
            flash_files: None,
            flash_chip_size: None,
            bcd_device: None,
        },
        config: Default::default(),
        secure_boot: true,
        secure_lock: false,
        method: DeviceMethod::Fido,
        firmware_type: FirmwareType::RSKey,
    }
}

fn check_details_and_progress(window: &mut Window, cx: &mut App) {
    let credential = StoredCredential {
        rp_id: "example.org".into(),
        rp_name: "Example".into(),
        user_name: "Sample".into(),
        user_display_name: String::new(),
        user_id: "ab".repeat(64),
        credential_id: "01".repeat(128),
    };
    super::screens::passkeys::view::open_credential_details(&credential, window, cx);
    window.draw(cx).clear(cx);
    assert!(window.has_active_dialog(cx));
    window.close_dialog(cx);
    window.draw(cx).clear(cx);
    let status = dialog::open_status_dialog("Progress", window, cx);
    window.draw(cx).clear(cx);
    status
        .update(cx, |status, cx| status.set_success("Done".into(), cx))
        .unwrap();
    window.draw(cx).clear(cx);
    window.close_dialog(cx);
    window.draw(cx).clear(cx);
}

fn measure_warning(
    width: f32,
    message: &'static str,
    window: &mut Window,
    cx: &mut App,
) -> gpui_kit::Size<gpui_kit::Pixels> {
    use gpui_kit::{AvailableSpace, IntoElement};
    dialog::warning_banner(message.into(), cx)
        .into_any_element()
        .layout_as_root(
            size(
                AvailableSpace::Definite(px(width)),
                AvailableSpace::MinContent,
            ),
            window,
            cx,
        )
}

fn check_warning_wrap(window: &mut Window, cx: &mut App) {
    use gpui_kit::{ParentElement, canvas};
    // Measurement needs an active layout pass. Verify the real modal rem
    // scope too, so resizing only the frame can't silently regress.
    let measured = Rc::new(std::cell::Cell::new(None));
    let flag = measured.clone();
    dialog::open_modal(window, cx, move |sheet, _, _| {
        let flag = flag.clone();
        sheet.child(canvas(
            move |_, window, cx| {
                let warning = super::screens::accounts::view_model::PASSWORD_WARNING;
                let short = measure_warning(400., "Warning", window, cx);
                let full = measure_warning(400., warning, window, cx);
                let narrow = measure_warning(220., warning, window, cx);
                assert_eq!(full.width, px(400.));
                assert!(full.height > short.height, "{full:?} vs {short:?}");
                assert!(narrow.height > full.height, "{narrow:?} vs {full:?}");
                flag.set(Some(window.rem_size()));
            },
            |_, _, _, _| {},
        ))
    });
    window.draw(cx).clear(cx);
    let expected = if cx.reduce_motion() { 1. } else { 0.8 };
    assert_eq!(measured.get(), Some(window.rem_size() * expected));
    window.close_dialog(cx);
    window.draw(cx).clear(cx);
}

// Exercise GPUI's event dispatch outside paint, including release off the thumb.
fn drag_scrollbar(window: &mut Window, cx: &mut App) {
    use gpui_kit::{
        MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PlatformInput, point,
    };
    let viewport = window.viewport_size();
    let start = point(viewport.width - px(12.), px(88.));
    let end = start + point(px(-60.), px(95.));
    let move_to = |position, pressed_button| {
        PlatformInput::MouseMove(MouseMoveEvent {
            position,
            pressed_button,
            ..Default::default()
        })
    };
    window.dispatch_event(move_to(start, None), cx);
    window.draw(cx).clear(cx);
    let down = window.dispatch_event(
        PlatformInput::MouseDown(MouseDownEvent {
            position: start,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    assert!(!down.propagate, "scrollbar did not handle the press");
    window.draw(cx).clear(cx);
    window.dispatch_event(move_to(end, Some(MouseButton::Left)), cx);
    window.draw(cx).clear(cx);
    window.dispatch_event(
        PlatformInput::MouseUp(MouseUpEvent {
            position: end,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        }),
        cx,
    );
    window.draw(cx).clear(cx);
}

fn render_screens(view: &Entity<ApplicationRoot>, window: &mut Window, cx: &mut App) {
    let mode = cx.theme().mode;
    let scrollbar = base::Theme::global(cx).scrollbar;
    assert_eq!(scrollbar.motion().expand(), Duration::from_millis(200));
    assert_eq!(scrollbar.mode(), base::ScrollbarMode::Hover);
    let family = font(cx.theme().font_family.clone());
    let ts = cx.text_system();
    assert_ne!(
        ts.resolve_font(&family),
        ts.resolve_font(&family.clone().bold())
    );

    let (w, h) = if mode.is_dark() {
        (1600., 900.)
    } else {
        (500., 400.)
    };
    window.resize(size(px(w), px(h)));
    window.bounds_changed(cx);
    for destination in [
        Destination::Home,
        Destination::Passkeys,
        Destination::Accounts,
        Destination::Slots,
        Destination::Piv,
        Destination::OpenPgp,
        Destination::Audit,
        Destination::Backup,
        Destination::Lock,
        Destination::Attestation,
        Destination::Offboard,
        Destination::Configuration,
        Destination::Security,
        Destination::About,
    ] {
        view.update(cx, |root, cx| {
            root.active_destination = destination;
            root.sidebar.update(cx, |sidebar, cx| {
                sidebar.set_active_destination(destination);
                cx.notify();
            });
            cx.notify();
        });
        window.draw(cx).clear(cx);
    }
    // About overflows the compact viewport in every light palette.
    if !mode.is_dark() {
        drag_scrollbar(window, cx);
    }
    let device = view.read(cx).models.device.clone();
    device.update(cx, |repo, cx| {
        repo.status = Some(connected_device());
        repo.loading = true;
        cx.notify();
    });
    view.update(cx, |root, cx| {
        root.active_destination = Destination::Configuration;
        cx.notify();
    });
    window.draw(cx).clear(cx);
    device.update(cx, |repo, cx| {
        repo.status = None;
        repo.loading = false;
        cx.notify();
    });
}

fn check_pin_fields(change_pin: bool, window: &mut Window, cx: &mut App) {
    window.draw(cx).clear(cx);
    let input = window.focused_input(cx).expect("initial PIN focus");
    assert!(
        input
            .as_input()
            .unwrap()
            .read(cx)
            .presentation()
            .is_masked()
    );
    if change_pin {
        window.focus_next(cx);
        window.draw(cx).clear(cx);
        assert!(!input.focus_handle(cx).is_focused(window));
        let second = window.focused_input(cx).expect("new PIN focus");
        assert!(
            second
                .as_input()
                .unwrap()
                .read(cx)
                .presentation()
                .is_masked()
        );
    }
    window.dispatch_keystroke(Keystroke::parse("escape").unwrap(), cx);
    window.draw(cx).clear(cx);
    assert!(!window.has_active_dialog(cx));
}

#[test]
fn desktop_palettes_and_pin_dialogs() {
    gpui_kit::platform::headless()
        .with_assets(super::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);
            super::theme::init(cx);
            let opening = gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let view = cx.new(|cx| ApplicationRoot::new(window, cx));
                window.focus(&view.read(cx).focus_handle(), cx);
                view
            });
            cx.spawn(async move |cx| {
                let (handle, view) = opening.await.unwrap();
                let device = cx.update(|cx| view.read(cx).models.device.clone());
                super::models::device::check_slow_refresh(device, cx, |cx| {
                    handle
                        .update(cx, |_, window, cx| {
                            view.update(cx, |root, cx| {
                                root.active_destination = Destination::Passkeys;
                                cx.notify();
                            });
                            window.draw(cx).clear(cx);
                            assert!(view.read(cx).views_store.passkeys.is_some());
                            super::components::toast::check_toasts(window, cx);
                        })
                        .unwrap();
                })
                .await;
                for palette in [
                    include_str!("../../themes/linux.json"),
                    include_str!("../../themes/windows.json"),
                    include_str!("../../themes/macos.json"),
                ] {
                    let set: ThemeSet = serde_json::from_str(palette).unwrap();
                    for config in set.themes {
                        let mode = config.mode;
                        let name = config.name.clone();
                        cx.update(|cx| {
                            Theme::update(cx, |theme| theme.apply_config(&Rc::new(config)));
                            cx.set_reduce_motion(mode == ThemeMode::Light);
                        });
                        handle
                            .update(cx, |_, window, cx| {
                                assert_eq!(cx.theme().theme_name(), &name);
                                check_warning_wrap(window, cx);
                                render_screens(&view, window, cx);
                                check_details_and_progress(window, cx);
                            })
                            .unwrap();
                        cx.update(|cx| cx.set_reduce_motion(true));
                        super::screens::accounts::view_model::check_password_dialogs(handle, cx)
                            .await;
                        cx.update(|cx| cx.set_reduce_motion(mode == ThemeMode::Light));
                        for change_pin in [true, false] {
                            handle
                                .update(cx, |_, window, cx| {
                                    if change_pin {
                                        dialog::open_change_pin(window, cx, |_, _, _, _| {
                                            panic!("unexpected PIN change")
                                        });
                                    } else {
                                        dialog::open_pin_prompt(
                                            "Unlock",
                                            "Enter PIN",
                                            "PIN",
                                            None,
                                            "Unlock",
                                            window,
                                            cx,
                                            |_, _, _| panic!("unexpected unlock"),
                                        );
                                    }
                                    window.draw(cx).clear(cx);
                                    assert!(window.has_active_dialog(cx));
                                })
                                .unwrap();
                            // Check the first animated frame as well as immediate, reduced-motion presentation.
                            cx.background_executor()
                                .timer(Duration::from_millis(20))
                                .await;
                            handle
                                .update(cx, |_, window, cx| {
                                    check_pin_fields(change_pin, window, cx)
                                })
                                .unwrap();
                        }
                    }
                }
                cx.update(|cx| cx.quit());
            })
            .detach();
        });
}
