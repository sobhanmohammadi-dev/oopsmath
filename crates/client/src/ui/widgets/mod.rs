//! The widgets of the UI. Each widget file has a `pub(super) fn plugin(app: &mut App)`, which
//! `widgets_plugin` adds.

use bevy::prelude::*;

use crate::ui::settings::InterfaceSettings;
use crate::ui::theme;

pub mod button;
pub mod corner_button;
pub mod dev_pill;
pub mod dialog;
pub mod drawer;
pub mod focus;
pub mod hints;
pub mod list;
pub mod progress;
pub mod safe_area;
pub mod scale;
pub mod scroll;
pub mod segmented;
pub mod shortened;
pub mod slider;
pub mod slot;
pub mod soft_keyboard;
pub mod switch;
pub mod tabs;
pub mod text_field;
pub mod toast;
pub mod tooltip;

/// The border of a raised surface, a panel: `theme::panel_border`.
pub(super) fn raised_bevel() -> BorderColor {
    theme::panel_border()
}

/// The border of a recessed surface, a field or a slot: `theme::sunken_border`.
pub(super) fn sunken_bevel() -> BorderColor {
    theme::sunken_border()
}

pub fn widgets_plugin(app: &mut App) {
    // `add_client` inserts the saved settings; this is for apps that do not
    app.init_resource::<InterfaceSettings>();
    button::plugin(app);
    dev_pill::plugin(app);
    crate::ui::fonts::plugin(app);
    dialog::plugin(app);
    drawer::plugin(app);
    focus::plugin(app);
    list::plugin(app);
    progress::plugin(app);
    safe_area::plugin(app);
    scale::plugin(app);
    segmented::plugin(app);
    shortened::plugin(app);
    slider::plugin(app);
    slot::plugin(app);
    soft_keyboard::plugin(app);
    switch::plugin(app);
    tabs::plugin(app);
    text_field::plugin(app);
    toast::plugin(app);
    tooltip::plugin(app);
}
