// SPDX-FileCopyrightText: 2026 Suyog Tandel <contact@suyogtandel.in>
//
// SPDX-License-Identifier: AGPL-3.0-only

//! Reusable styled button and icon-button components.

use super::spinner::Spinner;
use gpui_kit::component::{Disableable, Icon, button::Button};
use gpui_kit::*;

// Adwaita's standard button has a 24px content area, 5px vertical padding
// and 17px horizontal padding for text. Keep text metrics zoomable.
pub(crate) fn action_button(id: impl Into<ElementId>) -> Button {
    Button::new(id)
        .border_0()
        .min_h(rems(34. / 16.))
        .px(rems(17. / 16.))
        .font_weight(FontWeight::BOLD)
}

pub(crate) fn outlined_button(id: impl Into<ElementId>) -> Button {
    action_button(id)
}

pub(crate) fn square_button(id: impl Into<ElementId>) -> Button {
    Button::new(id).size(rems(34. / 16.)).p_0().border_0()
}

pub(crate) fn icon_button(
    id: impl Into<ElementId>,
    path: &'static str,
    label: impl Into<SharedString>,
) -> Button {
    let label = label.into();
    square_button(id)
        .icon(Icon::default().path(path))
        .accessibility_label(label.clone())
        .tooltip(label)
}

pub(crate) fn refresh_button(id: impl Into<ElementId>) -> Button {
    icon_button(
        id,
        "icons/refresh-cw.svg",
        rust_i18n::t!("common.refresh").into_owned(),
    )
}

pub(crate) fn labeled_button(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Button {
    action_button(id).label(label)
}

/// Keep the label and button semantics while the operation is in progress.
pub(crate) fn busy_button(button: Button) -> Button {
    button.disabled(true).child(Spinner)
}
