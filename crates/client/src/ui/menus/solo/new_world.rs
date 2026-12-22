//! The New World screen (`MenuState::NewWorld`), opened by New world on the Singleplayer screen.
//! It has the world name and an optional world plan file: with no plan it uses the default
//! template and fixed seed, with a plan file it builds the world from that plan or template.
//! Create World writes the world and plays it.

use bevy::{
    input_focus::{
        tab_navigation::{TabGroup, TabIndex},
        AutoFocus,
    },
    prelude::*,
    text::EditableText,
    ui_widgets::{observe, Activate, SelectAllOnFocus},
};
use shared::GameFolderPaths;

use super::super::background::menu_background;
use super::super::solo::dialogs::create_failure;
use super::super::worlds::{
    check_world_name, create_world_with_plan, create_world_with_template, free_world_name,
    list_worlds, MAX_WORLD_NAME_LENGTH,
};
use super::super::{modal_open, text, MenuState};
use super::SelectedWorld;
use crate::constants::SAVE_PATH;
use crate::i18n::tr;
use crate::network::prepare::{play_world, Backstage};
use crate::state::GameState;
use crate::ui::assets::FONT_PATH;
use crate::ui::theme;
use crate::ui::widgets::button::{button, ButtonVariant};
use crate::ui::widgets::hints::HINT_BAR_HEIGHT;
use crate::ui::widgets::text_field::{
    set_text, spawn_text_field, text_field_focused, value_of, FieldError, TextField,
};
use crate::ui::widgets::toast::{show_toast, ToastKind};
use std::path::PathBuf;

/// The world being made, on the root of the screen.
#[derive(Component)]
pub struct NewWorldDraft {
    /// The names of the worlds on disk, which the name may not take.
    others: Vec<String>,
    /// The input of the world name.
    name: Entity,
    /// The input of the optional world plan file.
    plan: Entity,
}

/// A field of the draft that Create World found wrong: from then on its error follows its value.
#[derive(Component)]
struct FollowedError {
    /// The value its error was given for.
    checked: String,
    /// What is wrong with a value, `None` when nothing.
    check: Box<dyn Fn(&str) -> Option<&'static str> + Send + Sync>,
}

impl FollowedError {
    /// For the name field, whose name may be none of `others`.
    fn name(checked: String, others: Vec<String>) -> Self {
        Self {
            checked,
            check: Box::new(move |value| check_world_name(value, &others).err()),
        }
    }
}

/// The input of the name field of a world dialog.
#[derive(Component)]
pub struct WorldNameInput;

/// The input of the optional world plan file of the New World screen.
#[derive(Component)]
pub struct WorldPlanInput;

pub(super) fn plugin(app: &mut App) {
    app.add_systems(OnEnter(MenuState::NewWorld), new_world_setup)
        .add_systems(
            Update,
            follow_field_errors.run_if(in_state(MenuState::NewWorld)),
        )
        .add_systems(
            Update,
            cancel_on_escape
                .run_if(in_state(MenuState::NewWorld))
                .run_if(not(modal_open))
                .run_if(not(text_field_focused)),
        );
}

/// Spawns the screen with a free name in its name field and the two actions, Create World and
/// Back.
fn new_world_setup(paths: Res<GameFolderPaths>, assets: Res<AssetServer>, mut commands: Commands) {
    let font: Handle<Font> = assets.load(FONT_PATH);
    let others: Vec<String> = list_worlds(&paths.game_folder_path.join(SAVE_PATH))
        .into_iter()
        .map(|world| world.name)
        .collect();

    let root = commands
        .spawn((
            menu_background(&assets),
            DespawnOnExit(MenuState::NewWorld),
            TabGroup::new(0),
        ))
        .id();
    let content = commands
        .spawn((
            Node {
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                padding: UiRect {
                    left: px(theme::space_xl()),
                    right: px(theme::space_xl()),
                    top: px(theme::space_xl()),
                    bottom: px(HINT_BAR_HEIGHT + theme::space_xl()),
                },
                row_gap: px(theme::space_l()),
                ..default()
            },
            ChildOf(root),
        ))
        .id();
    commands.spawn((
        text(
            tr("new_world.title"),
            theme::font_xl(),
            theme::text(),
            &font,
        ),
        ChildOf(content),
    ));

    let form = commands
        .spawn((
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: px(theme::space_m()),
                width: percent(100),
                max_width: px(560.0),
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    let name = spawn_text_field(
        &mut commands,
        &TextField {
            label: tr("worlds.field.name"),
            placeholder: "",
            max_characters: Some(MAX_WORLD_NAME_LENGTH),
            font: crate::ui::fonts::TEXT_FONT,
            font_size: theme::font_m(),
            reserve_error: true,
        },
    );
    let free = free_world_name(&others);
    commands
        .entity(name.input)
        .insert((WorldNameInput, SelectAllOnFocus, AutoFocus))
        .entry::<EditableText>()
        .and_modify(move |mut text| set_text(&mut text, &free));
    commands.entity(name.root).insert(ChildOf(form));
    let plan = spawn_text_field(
        &mut commands,
        &TextField {
            label: tr("worlds.field.plan"),
            placeholder: tr("worlds.field.plan_placeholder"),
            max_characters: None,
            font: crate::ui::fonts::TEXT_FONT,
            font_size: theme::font_m(),
            reserve_error: true,
        },
    );
    commands.entity(plan.input).insert(WorldPlanInput);
    commands.entity(plan.root).insert(ChildOf(form));

    let footer = commands
        .spawn((
            Node {
                column_gap: px(theme::space_s()),
                ..default()
            },
            ChildOf(content),
        ))
        .id();
    commands.spawn((
        button(tr("common.back"), ButtonVariant::Default, font.clone()),
        ChildOf(footer),
        TabIndex(0),
        observe(|_: On<Activate>, mut menu: ResMut<NextState<MenuState>>| {
            menu.set(MenuState::Solo);
        }),
    ));
    commands.spawn((
        button(tr("new_world.create"), ButtonVariant::Primary, font),
        ChildOf(footer),
        TabIndex(0),
        observe(create_the_world),
    ));

    commands.entity(root).insert(NewWorldDraft {
        others,
        name: name.input,
        plan: plan.input,
    });
}

/// Makes the world of the draft and plays it. A name that cannot be taken, or a failure to write
/// the world, is told under the field and in a toast, the screen staying open.
#[allow(clippy::too_many_arguments)]
fn create_the_world(
    _: On<Activate>,
    drafts: Query<&NewWorldDraft>,
    texts: Query<&EditableText>,
    paths: Res<GameFolderPaths>,
    assets: Res<AssetServer>,
    (backstage, state): (Option<Res<Backstage>>, Res<State<GameState>>),
    mut selected: ResMut<SelectedWorld>,
    mut game: ResMut<NextState<GameState>>,
    mut menu: ResMut<NextState<MenuState>>,
    mut commands: Commands,
) {
    let Ok(draft) = drafts.single() else {
        return;
    };
    let fail = |commands: &mut Commands, input: Entity, message: &'static str, followed| {
        commands
            .entity(input)
            .insert((FieldError(Some(message.to_string())), followed));
        show_toast(
            commands,
            tr(message),
            ToastKind::Error,
            assets.load(FONT_PATH),
        );
    };
    let typed = value_of(&texts, draft.name);
    let name = match check_world_name(&typed, &draft.others) {
        Ok(name) => name,
        Err(message) => {
            let followed = FollowedError::name(typed, draft.others.clone());
            return fail(&mut commands, draft.name, message, followed);
        }
    };
    let typed_plan = value_of(&texts, draft.plan);
    let plan = typed_plan.trim();
    let saves = paths.game_folder_path.join(SAVE_PATH);
    let result = if plan.is_empty() {
        create_world_with_template(&saves, &name, &paths.assets_folder_path)
    } else {
        let path = plan_path(plan, &paths);
        if !path.is_file() {
            commands
                .entity(draft.plan)
                .insert(FieldError(Some(tr("worlds.plan_missing").to_string())));
            show_toast(
                &mut commands,
                tr("worlds.plan_missing"),
                ToastKind::Error,
                assets.load(FONT_PATH),
            );
            return;
        }
        create_world_with_plan(&saves, &name, &path)
    };
    match result {
        Ok(()) => {
            info!("Created the world {name:?}");
            play_world(
                &name,
                backstage.as_deref(),
                state.get(),
                &mut selected,
                &mut commands,
                &mut game,
                &mut menu,
            );
        }
        Err(err) => {
            error!("Could not create the world {name:?}: {err}");
            // another name may be made (one whose folder is not there)
            let followed = FollowedError::name(value_of(&texts, draft.name), draft.others.clone());
            fail(&mut commands, draft.name, create_failure(&err), followed);
        }
    }
}

/// The file named by `typed` in the plan field: an absolute path, or a file in the current
/// folder, the game folder, its saves or the assets.
fn plan_path(typed: &str, paths: &shared::GameFolderPaths) -> PathBuf {
    let path = PathBuf::from(typed);
    if path.is_absolute() {
        return path;
    }
    let game = &paths.game_folder_path;
    let candidates = [
        std::env::current_dir()
            .map(|folder| folder.join(&path))
            .unwrap_or_default(),
        game.join(&path),
        game.join(SAVE_PATH).join(&path),
        paths.assets_folder_path.join("content").join(&path),
        paths.assets_folder_path.join(&path),
    ];
    candidates
        .into_iter()
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| game.join(&path))
}

/// Gives a field that Create World found wrong the error of its value whenever the value
/// changes: the message goes once the value is mended, rather than staying until the next try.
fn follow_field_errors(mut fields: Query<(&EditableText, &mut FieldError, &mut FollowedError)>) {
    for (text, mut error, mut followed) in &mut fields {
        let value = text.value().to_string();
        if value == followed.checked {
            continue;
        }
        let message = (followed.check)(&value).map(str::to_string);
        if error.0 != message {
            error.0 = message;
        }
        followed.checked = value;
    }
}

/// Escape goes back to the Singleplayer screen, making nothing.
fn cancel_on_escape(keys: Res<ButtonInput<KeyCode>>, mut menu: ResMut<NextState<MenuState>>) {
    if keys.just_pressed(KeyCode::Escape) {
        menu.set(MenuState::Solo);
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::ui::menus::worlds::{EMPTY_WORLD_NAME, INVALID_WORLD_NAME, WORLD_EXISTS};

    fn error_after_typing(world: &mut World, field: Entity, typed: &str) -> Option<String> {
        // the value written whatever way, as the phone's keyboard writes it
        world.entity_mut(field).insert(EditableText::new(typed));
        world.run_system_once(follow_field_errors).unwrap();
        world.get::<FieldError>(field).unwrap().0.clone()
    }

    #[test]
    fn a_name_refused_by_create_world_loses_its_error_once_mended() {
        let mut world = World::new();
        let field = world
            .spawn((
                EditableText::new("a/b"),
                FieldError(Some(INVALID_WORLD_NAME.to_string())),
                FollowedError::name("a/b".to_string(), vec!["Base".to_string()]),
            ))
            .id();
        assert_eq!(error_after_typing(&mut world, field, "Recette"), None);
        assert_eq!(
            error_after_typing(&mut world, field, "").as_deref(),
            Some(EMPTY_WORLD_NAME)
        );
        assert_eq!(
            error_after_typing(&mut world, field, "base").as_deref(),
            Some(WORLD_EXISTS)
        );
    }
}
