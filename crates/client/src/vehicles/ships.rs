//! What the ships tell their pilots and builders (`shared::vehicles::msg::ShipMsg`): the key of
//! the stages and its answer, the mirror of who builds one, and the plans of the gantry, which
//! its screen shows (`ui::menus::gantry`).

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy_renet::RenetClient;
use shared::features::FeatureCodec;
use shared::messages::ClientToServerMessage;
use shared::players::{blocks::held_item, Player};
use shared::vehicles::aboard::helm_of;
use shared::vehicles::msg::ShipMsg;
use shared::vehicles::stages::{self, Staged, BOOSTER_STEPS};
use shared::vehicles::VehicleId;

use super::overlay::is_part;
use crate::audio::PlayNamedSound;
use crate::i18n::tr;
use crate::input::data::GameAction;
use crate::input::keyboard::is_action_just_pressed;
use crate::network::buffered_client::CurrentFrameInputs;
use crate::network::{IncomingFeatureMessage, SendGameMessageExtension};
use crate::player::CurrentPlayerMarker;
use crate::state::{GameSet, GameState, KeyMap};
use crate::ui::assets::FONT_PATH;
use crate::ui::hud::UIMode;
use crate::ui::widgets::toast::{show_toast, ToastKind};
use crate::world::ClientWorldMap;

/// The sound of a stage cut off.
const DROP_SOUND: &str = "vehicle/crash";

/// Whether each module placed comes with its twin on the other side of the ship.
#[derive(Resource, Default, Debug)]
pub struct Mirror(pub bool);

/// How long the boosters of each vehicle have burnt, in seconds: the server tells only that they
/// burn.
#[derive(Resource, Default, Debug)]
pub struct BoosterClock(HashMap<VehicleId, f32>);

impl BoosterClock {
    /// What is left of the fuel of the boosters of `vehicle` that burn, from 0 to 1.
    pub fn left(&self, vehicle: VehicleId) -> Option<f32> {
        let full = BOOSTER_STEPS as f32 / shared::REALTIME_TICKS_PER_SECOND as f32;
        let burnt = self.0.get(&vehicle)?;
        Some((1.0 - burnt / full).clamp(0.0, 1.0))
    }
}

pub(super) fn ships_plugin(app: &mut App) {
    app.init_resource::<Mirror>()
        .init_resource::<BoosterClock>()
        .add_systems(OnExit(GameState::Game), forget)
        .add_systems(
            Update,
            (press_keys, receive, time_boosters)
                .after(GameSet::UiMode)
                .run_if(in_state(GameState::Game)),
        );
}

fn forget(mut mirror: ResMut<Mirror>, mut boosters: ResMut<BoosterClock>) {
    mirror.0 = false;
    boosters.0.clear();
}

/// Sends `msg` to the server.
pub fn send(client: &mut Option<ResMut<RenetClient>>, msg: &ShipMsg) {
    match (msg.encode(), client) {
        (Ok(msg), Some(client)) => client.send_game_message(ClientToServerMessage::Feature(msg)),
        (Err(err), _) => error!("{err}"),
        (Ok(_), None) => {}
    }
}

/// The keys of the stages and of the connectors at the helm, and that of the mirror with a part of a vehicle in hand.
#[allow(clippy::too_many_arguments)]
fn press_keys(
    mut commands: Commands,
    (keys, key_map, ui_mode): (Res<ButtonInput<KeyCode>>, Res<KeyMap>, Res<UIMode>),
    world: Res<ClientWorldMap>,
    frame_inputs: Res<CurrentFrameInputs>,
    player: Query<&Player, With<CurrentPlayerMarker>>,
    assets: Res<AssetServer>,
    mut mirror: ResMut<Mirror>,
    mut client: Option<ResMut<RenetClient>>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    if *ui_mode != UIMode::Closed || player.is_dead() || player.game_mode.is_spectator() {
        return;
    }
    let pressed = |action| is_action_just_pressed(action, &keys, &key_map);
    if pressed(GameAction::Stage) && helm_of(player, &world.blocks).is_some() {
        send(&mut client, &ShipMsg::Stage);
    }
    if helm_of(player, &world.blocks).is_some() && pressed(GameAction::Couple) {
        send(&mut client, &ShipMsg::Couple);
    }
    let holds_a_part = held_item(player, &frame_inputs.0).is_some_and(is_part);
    if pressed(GameAction::Mirror) && (holds_a_part || mirror.0) {
        mirror.0 = !mirror.0;
        let said = if mirror.0 {
            "hud.mirror.on"
        } else {
            "hud.mirror.off"
        };
        show_toast(
            &mut commands,
            tr(said),
            ToastKind::Info,
            assets.load(FONT_PATH),
        );
    }
}

/// Reads what the server tells of the ships.
fn receive(
    mut commands: Commands,
    mut news: MessageReader<IncomingFeatureMessage>,
    assets: Res<AssetServer>,
    mut sounds: MessageWriter<PlayNamedSound>,
) {
    for IncomingFeatureMessage(msg) in news.read() {
        if msg.feature != ShipMsg::FEATURE {
            continue;
        }
        match ShipMsg::decode(msg) {
            Ok(ShipMsg::Staged(staged)) => {
                let (said, kind) = match staged {
                    Staged::Lit => ("hud.stage.lit", ToastKind::Info),
                    Staged::Dropped => ("hud.stage.dropped", ToastKind::Info),
                    Staged::Nothing => ("hud.stage.nothing", ToastKind::Error),
                };
                show_toast(&mut commands, tr(said), kind, assets.load(FONT_PATH));
                if staged == Staged::Dropped {
                    sounds.write(PlayNamedSound {
                        name: DROP_SOUND.to_string(),
                        at: None,
                        volume: 0.8,
                        pitch: Some(0.8),
                    });
                }
            }
            Ok(ShipMsg::Docked(docked)) => {
                let (said, sound) = if docked {
                    ("hud.docked", "vehicle/anchor_drop")
                } else {
                    ("hud.undocked", "vehicle/anchor_lift")
                };
                show_toast(
                    &mut commands,
                    tr(said),
                    ToastKind::Info,
                    assets.load(FONT_PATH),
                );
                sounds.write(PlayNamedSound {
                    name: sound.to_string(),
                    at: None,
                    volume: 0.8,
                    pitch: None,
                });
            }
            Ok(ShipMsg::NoRoom) => {
                let said = tr("gantry.no_room");
                show_toast(
                    &mut commands,
                    said,
                    ToastKind::Error,
                    assets.load(FONT_PATH),
                );
            }
            Ok(other) => debug!("ship message not handled: {other:?}"),
            Err(err) => debug!("{err}"),
        }
    }
}

/// Counts how long the boosters burn.
fn time_boosters(
    time: Res<Time>,
    world: Res<ClientWorldMap>,
    mut boosters: ResMut<BoosterClock>,
    mut lit: Local<HashMap<VehicleId, (u64, bool)>>,
) {
    let vehicles = world.blocks.vehicles();
    lit.retain(|id, _| vehicles.contains(*id));
    for (id, vehicle) in vehicles.iter() {
        let known = lit.get(&id).filter(|(at, _)| *at == vehicle.revision());
        let burns = known.map_or_else(
            || vehicle.blocks().any(|(_, block)| stages::is_lit(&block)),
            |(_, burns)| *burns,
        );
        lit.insert(id, (vehicle.revision(), burns));
        if burns {
            *boosters.0.entry(id).or_default() += time.delta_secs();
        } else {
            boosters.0.remove(&id);
        }
    }
    boosters.0.retain(|id, _| vehicles.contains(*id));
}
