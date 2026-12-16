//! The error card: why a world session failed and what to do, over the dirt of the menus, with
//! Try again (focused) and the way back to the world list.
//!
//! The session is already torn down when the card shows: it is a screen of the menus,
//! `MenuState::ConnectError`, which `first_menu` opens on a `SessionEnd` with an error. Back
//! keeps that end, so that the list focuses its card.

use crate::i18n::{tr, trf};
use bevy::{
    input_focus::{InputFocus, InputFocusVisible},
    prelude::*,
};

use super::connecting::CARD_WIDTH;
use super::solo::SelectedWorld;
use super::worlds::start_world;
use super::{list_of, MenuState};
use crate::network::session::{ConnectError, SessionEnd, SessionOrigin};
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::menus::background::menu_background;
use crate::ui::widgets::button::ButtonVariant;
use crate::ui::widgets::dialog::{set_dialog_width, spawn_dialog_with_hints, Dialog, DialogClosed};
use crate::ui::widgets::hints::Hint;

/// The primary action of the card, which opens the session again.
pub const TRY_AGAIN: &str = "connect.try_again";

/// The index of Try again among the actions of the card: after Back.
const TRY_AGAIN_ACTION: usize = 1;

/// The key hints of the card; without `Tab Move` when the card has a single action.
pub const ERROR_HINTS: [Hint; 3] = [
    Hint {
        keys: "Tab",
        action: "Move",
    },
    Hint {
        keys: "Enter",
        action: "Select",
    },
    Hint {
        keys: "Esc",
        action: "Back",
    },
];

/// Whether trying again may succeed: not with an invalid name, another version, an unreadable
/// answer or a world its server stopped on. A card that cannot succeed offers only the way back.
pub fn can_try_again(error: &ConnectError) -> bool {
    !matches!(
        error,
        ConnectError::InvalidName { .. }
            | ConnectError::Incompatible
            | ConnectError::Unreadable
            | ConnectError::WorldFailed(_)
    )
}

/// The dirt behind the card of the error screen.
#[derive(Component)]
pub(super) struct ErrorScreen;

/// The card of the error screen.
#[derive(Component)]
pub(super) struct ErrorCard;

/// The key hints of a card with Try again (`retry`), or with the way back only.
pub(super) fn card_hints(retry: bool) -> &'static [Hint] {
    if retry {
        &ERROR_HINTS
    } else {
        &ERROR_HINTS[1..]
    }
}

/// The action back to the world list.
pub fn back_label(_origin: &SessionOrigin) -> &'static str {
    tr("connect.back_worlds")
}

/// The title and the body of the error card.
pub fn error_text(error: &ConnectError, origin: &SessionOrigin) -> (String, String) {
    let name = origin.name();
    let (title, body) = match error {
        ConnectError::NoAnswer => (
            trf("connect.cannot_open", &[("name", &name)]),
            tr("connect.open_timeout").to_string(),
        ),
        ConnectError::Incompatible => (
            trf("connect.incompatible", &[("name", &name)]),
            tr("connect.incompatible.body").to_string(),
        ),
        ConnectError::Unreadable => (
            trf("connect.unreadable", &[("name", &name)]),
            trf(
                "connect.unreadable.body",
                &[("protocol", &shared::PROTOCOL_ID.to_string())],
            ),
        ),
        ConnectError::Full => (
            trf("connect.full", &[("name", &name)]),
            tr("connect.full.body").to_string(),
        ),
        ConnectError::Refused { name: player } => (
            trf("connect.refused", &[("name", &name)]),
            trf("connect.refused.body", &[("player", &player)]),
        ),
        ConnectError::InvalidName { .. } => (
            tr("connect.invalid_name").to_string(),
            tr("connect.invalid_name.body").to_string(),
        ),
        ConnectError::LostWhileLoading => (
            trf("connect.lost", &[("name", &name)]),
            tr("connect.lost_loading.world").to_string(),
        ),
        ConnectError::WorldFailed(reason) => (
            trf("connect.cannot_open", &[("name", &name)]),
            trf("connect.load_failed", &[("reason", &reason)]),
        ),
        ConnectError::WorldBusy => (
            trf("connect.cannot_open", &[("name", &name)]),
            tr("connect.still_closing").to_string(),
        ),
        ConnectError::NoConnection(reason) => (
            tr("connect.cannot_connect").to_string(),
            trf("connect.no_network", &[("reason", &reason)]),
        ),
        ConnectError::ServerStopped => (
            trf("connect.stopped", &[("name", &name)]),
            tr("connect.stopped.world").to_string(),
        ),
        ConnectError::ConnectionLost => (
            trf("connect.lost", &[("name", &name)]),
            tr("connect.lost.world").to_string(),
        ),
        ConnectError::Dismissed(reason) => {
            let reason =
                crate::i18n::translate_server_answer(reason).unwrap_or_else(|| reason.clone());
            (trf("connect.dismissed", &[("name", &name)]), reason)
        }
    };
    (title, body)
}

pub fn connect_error_plugin(app: &mut App) {
    app.add_systems(OnEnter(MenuState::ConnectError), connect_error_setup);
}

/// Spawns the card of the session's error over the dirt.
fn connect_error_setup(
    end: Option<Res<SessionEnd>>,
    assets: Res<AssetServer>,
    focus: Res<InputFocus>,
    mut focus_visible: ResMut<InputFocusVisible>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    let Some(SessionEnd {
        origin,
        error: Some(error),
    }) = end.as_deref()
    else {
        error!("No error to show, back to the main menu");
        menu.set(MenuState::Main);
        return;
    };
    let root = commands
        .spawn((
            menu_background(&assets),
            ErrorScreen,
            DespawnOnExit(MenuState::ConnectError),
        ))
        .id();
    let card = spawn_error_card(&mut commands, origin, error, &assets, &focus);
    commands.entity(card).insert(ChildOf(root));
    focus_visible.0 = true;
}

/// The card of `error`, its last action focused with its ring (Try again, else the way back).
fn spawn_error_card(
    commands: &mut Commands,
    origin: &SessionOrigin,
    error: &ConnectError,
    assets: &AssetServer,
    focus: &InputFocus,
) -> Entity {
    let (title, body) = error_text(error, origin);
    let retry = can_try_again(error);
    let back = (back_label(origin), ButtonVariant::Default);
    let last = (crate::i18n::tr(TRY_AGAIN), ButtonVariant::Primary);
    let actions = if retry {
        &[back, last][..]
    } else {
        &[back][..]
    };
    let dialog = Dialog {
        title: &title,
        body: &body,
        actions,
        focused: actions.len() - 1,
    };
    let card = spawn_dialog_with_hints(
        commands,
        &dialog,
        card_hints(retry),
        assets.load(FONT_PATH),
        focus,
    );
    set_dialog_width(commands, card, CARD_WIDTH);
    commands
        .entity(card)
        .insert(ErrorCard)
        .observe(act_on_error_card);
    card
}

/// Try again opens the world again; Back and Escape go to the Singleplayer list, which focuses
/// its card.
fn act_on_error_card(
    closed: On<DialogClosed>,
    end: Option<Res<SessionEnd>>,
    mut selected: ResMut<SelectedWorld>,
    mut game: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    let Some(end) = end else {
        return;
    };
    if closed.action != Some(TRY_AGAIN_ACTION) {
        menu.set(list_of(&end.origin));
        return;
    }
    if !matches!(*game, NextState::Unchanged) {
        return;
    }
    commands.remove_resource::<SessionEnd>();
    let SessionOrigin::World { name } = &end.origin;
    start_world(name, &mut selected, &mut commands, &mut game, &mut menu);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn world() -> SessionOrigin {
        SessionOrigin::World {
            name: "Survie".into(),
        }
    }

    #[test]
    fn only_a_failure_that_may_pass_offers_try_again() {
        for error in [
            ConnectError::InvalidName { name: "".into() },
            ConnectError::Incompatible,
            ConnectError::Unreadable,
            ConnectError::WorldFailed("bad ron".into()),
        ] {
            assert!(!can_try_again(&error), "{error:?}");
        }
        for error in [
            ConnectError::NoAnswer,
            ConnectError::Full,
            ConnectError::Refused {
                name: "Tester".into(),
            },
            ConnectError::LostWhileLoading,
            ConnectError::WorldBusy,
            ConnectError::NoConnection("no socket".into()),
            ConnectError::ServerStopped,
            ConnectError::ConnectionLost,
            ConnectError::Dismissed("You are banned from this server.".into()),
        ] {
            assert!(can_try_again(&error), "{error:?}");
        }
    }

    #[test]
    fn a_world_error_names_the_world() {
        let (title, body) = error_text(&ConnectError::NoAnswer, &world());
        assert!(title.contains("Survie"));
        assert_eq!(body, tr("connect.open_timeout"));
    }
}
