//! Reusable styled button and icon-button components.

#![allow(unused)]

use gpui_kit::component::{
    Disableable, Icon, IconName, Sizable, Size,
    button::{Button, ButtonVariant, ButtonVariants},
    h_flex,
};
use gpui_kit::prelude::FluentBuilder;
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
    label: &'static str,
) -> Button {
    square_button(id)
        .icon(Icon::default().path(path))
        .tooltip(label)
}

pub(crate) fn refresh_button(id: impl Into<ElementId>) -> Button {
    icon_button(id, "icons/refresh-cw.svg", "Refresh")
}

pub(crate) fn labeled_button(
    id: impl Into<ElementId>,
    _path: &'static str,
    label: &'static str,
) -> Button {
    action_button(id).label(label)
}

type ClickHandler = Option<Box<dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static>>;

/// A stateless text button wrapper
#[derive(IntoElement)]
pub struct PFButton {
    id: SharedString,
    text: SharedString,
    on_click: ClickHandler,
    width_full: bool,
    centered: bool,
    disabled: bool,
    small: bool,
    loading: bool,
}

impl PFButton {
    pub fn new(text: impl Into<SharedString>) -> Self {
        let text = text.into();
        Self {
            id: text.clone(),
            text,
            on_click: None,
            width_full: false,
            centered: false,
            disabled: false,
            small: false,
            loading: false,
        }
    }

    pub fn id(mut self, id: impl Into<SharedString>) -> Self {
        self.id = id.into();
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    pub fn section_header(mut self) -> Self {
        self.width_full = true;
        self.centered = false;
        self
    }

    pub fn w_full(mut self) -> Self {
        self.width_full = true;
        self
    }

    pub fn centered(mut self) -> Self {
        self.centered = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }
}

impl RenderOnce for PFButton {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let text = self.text;

        let mut btn = action_button(self.id).disabled(self.disabled);

        if self.width_full {
            btn = btn.w_full();
        }

        if self.loading {
            btn = btn.loading(true);
        }

        if self.small {
            btn = btn.with_size(Size::Small);
        }

        if let Some(handler) = self.on_click {
            btn = btn.on_click(handler);
        }
        btn.label(text)
    }
}

/// A stateless Icon + Text button wrapper
#[derive(IntoElement)]
pub struct PFIconButton {
    variant: ButtonVariant,
    icon: Icon,
    text: SharedString,
    on_click: ClickHandler,
    disabled: bool,
    small: bool,
    width_full: bool,
    loading: bool,
}

impl PFIconButton {
    pub fn new(icon: impl Into<Icon>, text: impl Into<SharedString>) -> Self {
        Self {
            variant: ButtonVariant::Default,
            icon: icon.into(),
            text: text.into(),
            on_click: None,
            disabled: false,
            small: false,
            width_full: false,
            loading: false,
        }
    }

    pub fn primary(mut self) -> Self {
        self.variant = ButtonVariant::Primary;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn w_full(mut self) -> Self {
        self.width_full = true;
        self
    }

    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }
}

impl RenderOnce for PFIconButton {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let text = self.text;

        let mut btn = action_button(text.clone())
            .with_variant(self.variant)
            .disabled(self.disabled);

        if self.width_full {
            btn = btn.w_full();
        }

        if self.loading {
            btn = btn.loading(true);
        }

        if self.small {
            btn = btn.with_size(Size::Small);
        }

        if let Some(handler) = self.on_click {
            btn = btn.on_click(handler);
        }

        btn.label(text)
    }
}
