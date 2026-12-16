//! What the chat shows to the fingers, which have no Enter nor Escape: Send and Close beside the
//! field, and a row of quick replies, each sent by a tap without the soft keyboard.

use bevy::prelude::*;
use bevy::text::EditableText;
use bevy::ui::UiGlobalTransform;
use bevy::ui_widgets::{observe, Activate};
use bevy::window::PrimaryWindow;

use super::chat::{chat_left, ChatRoot};
use super::mount::clear_of_the_bars;
use super::sidebar::SidebarRoot;
use crate::i18n::tr;
use crate::input::touch::{gesture, ActiveInput};
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::text_field::{Cancel, Submit};

/// The quick replies, keys of the language files.
pub const QUICK_REPLIES: [&str; 5] = [
    "chat.quick.hello",
    "chat.quick.ready",
    "chat.quick.follow",
    "chat.quick.thanks",
    "chat.quick.well_played",
];

/// Shown in the open chat while the fingers play.
#[derive(Component)]
struct TouchOnly;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (show_for_the_fingers, lift_over_the_joystick)
            .run_if(in_state(crate::state::GameState::Game)),
    );
}

/// Spawns Send and Close beside the field of the chat, in `row`, and the quick replies at the top
/// of `root`.
pub(super) fn spawn_touch_chat(
    commands: &mut Commands,
    root: Entity,
    row: Entity,
    input: Entity,
    assets: &AssetServer,
) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let send = move |_: On<Activate>, texts: Query<&EditableText>, mut commands: Commands| {
        let value = texts
            .get(input)
            .map(|text| text.value().to_string())
            .unwrap_or_default();
        commands.trigger(Submit {
            entity: input,
            value,
        });
    };
    let close = move |_: On<Activate>, mut commands: Commands| {
        commands.trigger(Cancel { entity: input });
    };
    commands.spawn((
        button(tr("chat.send"), ButtonVariant::Primary, font.clone()),
        TouchOnly,
        observe(send),
        ChildOf(row),
    ));
    commands.spawn((
        button(tr("touch.close"), ButtonVariant::Default, font.clone()),
        TouchOnly,
        observe(close),
        ChildOf(row),
    ));
    let replies = commands
        .spawn((
            TouchOnly,
            Node {
                flex_wrap: FlexWrap::Wrap,
                column_gap: px(theme::space_s()),
                row_gap: px(theme::space_s()),
                ..default()
            },
        ))
        .id();
    commands.entity(root).insert_children(0, &[replies]);
    for key in QUICK_REPLIES {
        let reply = move |_: On<Activate>, mut commands: Commands| {
            commands.trigger(Submit {
                entity: input,
                value: tr(key).to_string(),
            });
        };
        commands.spawn((
            button(tr(key), ButtonVariant::Default, font.clone()),
            observe(reply),
            ChildOf(replies),
        ));
    }
}

fn show_for_the_fingers(active: Res<ActiveInput>, mut parts: Query<&mut Node, With<TouchOnly>>) {
    let display = if active.is_touch() {
        Display::Flex
    } else {
        Display::None
    };
    for mut node in &mut parts {
        if node.display != display {
            node.display = display;
        }
    }
}

/// The lines of the closed chat stand over the joystick while the fingers play, not under the
/// thumb, and beside the panel of the game, which stands at the left then (`touch::overlay`).
#[allow(clippy::type_complexity)]
fn lift_over_the_joystick(
    active: Res<ActiveInput>,
    window: Query<&Window, With<PrimaryWindow>>,
    ui_scale: Res<UiScale>,
    panels: Query<(&ComputedNode, &UiGlobalTransform), With<SidebarRoot>>,
    mut roots: Query<(&mut Node, &Visibility), With<ChatRoot>>,
) {
    let Ok(window) = window.single() else {
        return;
    };
    for (mut node, visibility) in &mut roots {
        let closed = *visibility == Visibility::Hidden;
        let bottom = if active.is_touch() && closed {
            let joystick = 4.0 * gesture::STICK_RADIUS * gesture::unit(window);
            (joystick / ui_scale.0.max(0.01)).max(clear_of_the_bars())
        } else {
            clear_of_the_bars()
        };
        if node.bottom != px(bottom) {
            node.bottom = px(bottom);
        }
        let beside = panels
            .iter()
            .filter(|(panel, _)| active.is_touch() && closed && panel.size().x > 0.0)
            .map(|(panel, at)| {
                (at.translation.x + panel.size().x / 2.0) * panel.inverse_scale_factor()
                    + theme::space_s()
            })
            .fold(chat_left(), f32::max);
        if node.left != px(beside) {
            node.left = px(beside);
        }
    }
}
