// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Scope the spring zoom to the dialog content. GPUI resolves rem lengths
//! during layout, and resolves them again when positioning and painting text.
use gpui_kit::component::dialog::Dialog;
use gpui_kit::*;

struct Zoom {
    rem: Pixels,
    child: AnyElement,
}

impl Element for Zoom {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        window.with_rem_size(Some(self.rem), |window| {
            (self.child.request_layout(window, cx), ())
        })
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_rem_size(Some(self.rem), |window| {
            self.child.prepaint(window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_rem_size(Some(self.rem), |window| self.child.paint(window, cx));
    }
}

/// Keep the kit's accessible plain-text title and native scroll/focus layers.
/// Scale the body and footer without changing the underlying window or backdrop.
pub(crate) struct Sheet {
    pub(super) dialog: Dialog,
    pub(super) rem: Pixels,
}

impl ParentElement for Sheet {
    fn extend(&mut self, children: impl IntoIterator<Item = AnyElement>) {
        let rem = self.rem;
        self.dialog.extend(
            children
                .into_iter()
                .map(|child| Zoom { rem, child }.into_any_element()),
        );
    }
}

impl Sheet {
    pub(crate) fn title(mut self, title: impl IntoElement + 'static) -> Self {
        self.dialog = self.dialog.title(title);
        self
    }

    pub(crate) fn footer(mut self, footer: impl IntoElement) -> Self {
        self.dialog = self.dialog.footer(Zoom {
            rem: self.rem,
            child: footer.into_any_element(),
        });
        self
    }

    pub(crate) fn on_ok(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) -> bool + 'static,
    ) -> Self {
        self.dialog = self.dialog.on_ok(handler);
        self
    }

    pub(crate) fn keyboard(mut self, enabled: bool) -> Self {
        self.dialog = self.dialog.keyboard(enabled);
        self
    }

    pub(crate) fn overlay_closable(mut self, enabled: bool) -> Self {
        self.dialog = self.dialog.overlay_closable(enabled);
        self
    }

    pub(crate) fn text_center(mut self) -> Self {
        self.dialog = self.dialog.text_center();
        self
    }
}
