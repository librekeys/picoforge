// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

use super::ApplicationRoot;
use crate::ui::components::{button::action_button, window_header::windows_header};
use gpui_kit::{
    AppContext, Context, TestAppContext, Window, base::Root, div, point, prelude::*, px, size,
    test::TestWindowExt,
};
use std::{cell::Cell, rc::Rc};

struct CaptionProbe(Rc<Cell<bool>>);

impl Render for CaptionProbe {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let hit = self.0.clone();
        div()
            .size_full()
            .on_mouse_move(move |_, _, _| hit.set(true))
            .child(windows_header(
                action_button("toggle").label("Sidebar"),
                action_button("switch").label("Keys").into_any_element(),
                window,
                cx,
            ))
    }
}

#[gpui_kit::test]
fn windows_header_excludes_actions_from_caption_hit_testing(cx: &mut TestAppContext) {
    cx.update(gpui_kit::init);
    let hit = Rc::new(Cell::new(false));
    let handle = cx.open_window(size(px(900.), px(300.)), |window, cx| {
        let probe = cx.new(|_| CaptionProbe(hit.clone()));
        Root::new(probe, window, cx)
    });
    #[cfg(target_os = "linux")]
    cx.simulate_window_decorations_change(
        handle.into(),
        gpui_kit::Decorations::Client {
            tiling: Default::default(),
        },
    );
    cx.update_window(handle.into(), |_, window, cx| {
        window.refresh();
        window.render_frame(cx);
        #[cfg(any(windows, target_os = "linux"))]
        for id in ["minimize", "maximize", "close"] {
            assert!(window.find(id).path().contains(&"window-controls".into()));
        }
        let toggle = window.find("toggle").bounds();
        let switcher = window.find("switch").bounds();
        let gap = (toggle.right() + switcher.left()) / 2.;
        for id in ["toggle", "switch", "app-language"] {
            hit.set(false);
            window.simulate_mouse_move(point(gap, toggle.center().y), cx);
            assert!(hit.get(), "empty header space must remain draggable");
            hit.set(false);
            window.hover(id, cx);
            assert!(!hit.get(), "{id} leaked into the caption hitbox");
        }
    })
    .expect("render Windows header");
}

#[gpui_kit::test]
fn window_header_layout_and_sidebar_clicks(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::language::apply("en", cx);
        gpui_kit::init(cx);
        crate::ui::theme::init(cx);
    });
    let mut sidebar = None;
    let handle = cx.open_window(size(px(1100.), px(720.)), |window, cx| {
        let view = cx.new(|cx| ApplicationRoot::new(window, cx));
        sidebar = Some(view.read(cx).sidebar.clone());
        window.focus(&view.read(cx).focus_handle(), cx);
        Root::new(view, window, cx)
    });
    let sidebar = sidebar.expect("sidebar created");
    #[cfg(target_os = "linux")]
    cx.simulate_window_decorations_change(
        handle.into(),
        gpui_kit::Decorations::Client {
            tiling: Default::default(),
        },
    );
    for collapsed in [false, true] {
        cx.update_window(handle.into(), |_, window, cx| {
            window.refresh();
            window.render_frame(cx);
            assert_eq!(sidebar.read(cx).collapsed(), collapsed);
            let title = window.find("title-bar").bounds();
            let navigation = window.find("sidebar-section").bounds();
            let toggle = window.find("sidebar-toggle-btn").bounds();
            assert_eq!(title.size.height, px(46.));
            assert!(toggle.right() < window.find("app-language").bounds().left());
            if cfg!(target_os = "macos") {
                assert_eq!(title.left(), navigation.left());
                assert!(navigation.top() >= title.bottom());
                assert!(toggle.left() >= title.left() + px(80.));
            } else {
                assert_eq!(title.left(), navigation.right());
                assert_eq!(title.top(), navigation.top());
            }
            window.click("sidebar-toggle-btn", cx);
        })
        .expect("toggle sidebar");
        cx.run_until_parked();
    }
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(!sidebar.read(cx).collapsed());
        #[cfg(any(windows, target_os = "macos", target_os = "linux"))]
        for id in ["minimize", "maximize", "close"] {
            let control = window.try_find(id);
            if cfg!(target_os = "macos") {
                assert!(control.is_none(), "duplicate window control: {id}");
            } else {
                let control = control.expect("window control");
                assert!(control.visible());
                assert!(control.bounds().left() >= window.find("app-language").bounds().right());
                if cfg!(target_os = "linux") {
                    assert_eq!(control.bounds().size, size(px(34.), px(34.)));
                }
            }
        }
    })
    .expect("render application window");

    cx.simulate_window_resize(handle.into(), size(px(700.), px(600.)));
    cx.update_window(handle.into(), |_, window, cx| {
        window.refresh();
        window.render_frame(cx);
        assert!(window.try_find("sidebar-toggle-btn").is_none());
        assert!(window.find("refresh-btn-collapsed").visible());
        let navigation = window.find("sidebar-section").bounds();
        let title = window.find("title-bar").bounds();
        if cfg!(target_os = "macos") {
            assert!(navigation.top() >= title.bottom());
        } else {
            assert_eq!(navigation.right(), title.left());
        }
        window.click("app-language", cx);
    })
    .expect("render narrow application window");
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let menu = window.find("popup-menu").bounds();
        assert!(menu.top() >= px(0.) && menu.bottom() <= window.bounds().size.height);
        assert!(menu.left() >= px(0.) && menu.right() <= window.bounds().size.width);
    })
    .expect("open language selector in a narrow window");
}
