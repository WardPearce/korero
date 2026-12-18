//! Korero's own component library, built on raw GPUI.
//!
//! Everything here is presentational and knows nothing about servers, sessions or `KoreroApp`:
//! components take values and callbacks, and read colours, spacing, type and radii from
//! [`crate::theme`]. Feature code in `workspace/`, `settings/` and `modals.rs` composes them.
//!
//! - Simple pieces are [`RenderOnce`](gpui::RenderOnce) structs with builder methods
//!   ([`Button`], [`Avatar`], [`Badge`], [`Card`], [`Dialog`], ...). Most also implement
//!   [`Styled`](gpui::Styled) (and [`ParentElement`](gpui::ParentElement) where they hold
//!   children), so call sites can still adjust layout: `Button::new("x").label("Save").w_full()`.
//!   Caller styles are applied after the component's own, so they win.
//! - Pieces that must remember something between frames keep it in GPUI's keyed element state
//!   ([`Select`] remembers whether it is open, [`ContextMenu`] where it was opened), so screens
//!   don't have to.
//! - [`Tooltip`] is a small view entity, because GPUI shows tooltips as views.

mod avatar;
mod badge;
mod button;
mod card;
mod checkbox;
mod dialog;
mod header;
mod icon;
mod input;
mod layout;
mod menu;
mod popover;
mod select;
mod slider;
mod tooltip;

pub use avatar::Avatar;
pub use badge::{Badge, CountBadge, StatusDot};
pub use button::{Button, IconButton, Size, Variant};
pub use card::{Card, CardTitle, FormError, FormStatus, Heading, Hint, KeyDisplay, Notice, SectionLabel, SettingsRow};
pub use checkbox::Checkbox;
pub use dialog::{Dialog, DialogActions};
pub use header::{HeaderTitle, HeadingIcon, WorkspaceHeader};
pub use icon::{emoji, icon, logo, Icon};
pub use input::{Field, TextArea, TextInput};
pub use layout::{h_stack, pane_divider, v_stack, Page};
pub use menu::{ContextMenu, Menu, MenuItem};
pub use popover::{Popover, Side};
pub use select::{Select, SelectOption};
pub use slider::{live_dot, Meter, Progress, Slider, ThresholdSlider};
pub(crate) use slider::VolumeSlider;
pub use tooltip::Tooltip;

use gpui::{Refineable, Styled};

/// Applies a component's own styles under the ones the caller set through `Styled`, so caller
/// styles win (`Button::new(..).w_full()` keeps its width whatever the variant sets).
pub(crate) fn restyle<E: Styled>(mut element: E, own: impl FnOnce(E) -> E) -> E {
    let caller = std::mem::take(element.style());
    let mut element = own(element);
    element.style().refine(&caller);
    element
}

/// Implements `Styled` and `ParentElement` for a component by forwarding to its `base` element.
macro_rules! forward_base {
    ($component:ty) => {
        impl gpui::Styled for $component {
            fn style(&mut self) -> &mut gpui::StyleRefinement {
                gpui::Styled::style(&mut self.base)
            }
        }
        impl gpui::ParentElement for $component {
            fn extend(&mut self, elements: impl IntoIterator<Item = gpui::AnyElement>) {
                gpui::ParentElement::extend(&mut self.base, elements)
            }
        }
    };
}
pub(crate) use forward_base;

/// Implements only `Styled`, for components without children.
macro_rules! forward_style {
    ($component:ty) => {
        impl gpui::Styled for $component {
            fn style(&mut self) -> &mut gpui::StyleRefinement {
                gpui::Styled::style(&mut self.base)
            }
        }
    };
}
pub(crate) use forward_style;
