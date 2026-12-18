//! The track layer (`docs/rfcs/trains.md`, lot 3): what a player asks of the tracks with it in
//! hand (`TrackMsg`). The server makes the plan the client drew again, checks that the player may
//! build there and has the rails, and lays it; the earthworks make its bed (`earthworks`).

use bevy::math::Vec3;
use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::features::{ids, FeatureCodec};
use shared::messages::{FeatureMessage, ServerToClientMessage};
use shared::players::Player;
use shared::vehicles::VehicleId;
use shared::world::track::{Section, TrackMsg, TrackNews, TrackPoint};
use shared::world::track_plan::{lay, nearest, plan, BLOCKS_PER_RAIL, LAY_REACH};
use shared::world::{ItemId, ItemStack};
use shared::MAX_INVENTORY_SLOTS;

use crate::solo::modules::{gate_sets, ServerModule};
use crate::solo::network::dispatcher::FeatureSet;
use crate::solo::network::extensions::SendGameMessageExtension;
use crate::solo::world::data::ServerWorldMap;

/// How far from its aim the section a player takes up is, and how far from it the car it puts
/// back on its rails, and the track under that car.
const LIFT_REACH: f32 = 3.0;
const CAR_REACH: f32 = 16.0;
const RERAIL_REACH: f32 = 12.0;

/// The railways: the messages of the track layer. The tracks and the trains themselves need no
/// module.
pub struct RailwaysModule;

impl ServerModule for RailwaysModule {
    fn id(&self) -> &'static str {
        "railways"
    }

    fn feature(&self) -> Option<&'static str> {
        Some(ids::ENGINEERING)
    }

    fn build(&self, app: &mut App) {
        gate_sets(app, self.sets(), self.feature());
    }

    fn handle_feature_message(
        &self,
        client_id: u64,
        msg: &FeatureMessage,
        world: &mut World,
    ) -> bool {
        if msg.feature != TrackMsg::FEATURE {
            return false;
        }
        let asked = match TrackMsg::decode(msg) {
            Ok(asked) => asked,
            Err(err) => {
                debug!("Client {client_id}: {err}");
                return true;
            }
        };
        let Some(news) = world
            .get_resource_mut::<ServerWorldMap>()
            .and_then(|mut map| answer(&mut map, client_id, asked))
        else {
            return true;
        };
        if let Some(mut server) = world.get_resource_mut::<RenetServer>() {
            match TrackMsg::Told(news).encode() {
                Ok(msg) => server.send_game_message(client_id, ServerToClientMessage::Feature(msg)),
                Err(err) => error!("{err}"),
            }
        }
        true
    }

    fn sets(&self) -> &'static [FeatureSet] {
        &[]
    }
}

/// Does what the player `client` asks: what it is told of it.
fn answer(map: &mut ServerWorldMap, client: u64, asked: TrackMsg) -> Option<TrackNews> {
    let player = map
        .players
        .get(&client)
        .filter(|player| !player.is_dead())?;
    let holds = [
        player.inventory.in_hand(player.hotbar_slot),
        player.inventory.off_hand(),
    ];
    let holds = holds
        .iter()
        .flatten()
        .any(|held| held.item == ItemId::TrackLayer);
    if !holds || !player.game_mode.may_build() {
        return Some(TrackNews::Forbidden);
    }
    match asked {
        TrackMsg::Lay { from, to } => Some(lay_from(map, client, from, to)),
        TrackMsg::Lift { at } => Some(lift(map, client, at)),
        TrackMsg::Rerail(id) => rerail(map, client, id),
        TrackMsg::All(_) | TrackMsg::Told(_) => {
            debug!("Client {client} sent a track message only the server sends");
            None
        }
    }
}

fn stack(item_id: ItemId, nb: u32) -> ItemStack {
    ItemStack {
        item_id,
        item_type: item_id.get_default_type(),
        nb,
    }
}

/// How many `item` the player carries.
fn count(player: &Player, item: ItemId) -> u32 {
    let stacks = (0..MAX_INVENTORY_SLOTS).filter_map(|slot| player.inventory.inner.get(&slot));
    stacks
        .filter(|stack| stack.item_id == item)
        .map(|stack| stack.nb)
        .sum()
}

fn take(player: &mut Player, item: ItemId, mut count: u32) {
    for slot in 0..MAX_INVENTORY_SLOTS {
        let stack = player.inventory.inner.get(&slot);
        if count > 0 && stack.is_some_and(|stack| stack.item_id == item) {
            count -= player
                .inventory
                .remove_item_from_stack(slot, count)
                .min(count);
        }
    }
}

fn lay_from(map: &mut ServerWorldMap, client: u64, from: TrackPoint, to: Vec3) -> TrackNews {
    let Some(player) = map.players.get_mut(&client) else {
        return TrackNews::Forbidden;
    };
    let globes = map.chunks.globes().clone();
    let Some(along) = from
        .along
        .try_normalize()
        .filter(|_| from.at.is_finite() && to.is_finite())
    else {
        return TrackNews::Forbidden;
    };
    let from = TrackPoint { along, ..from }.on_sheet(&globes);
    // the aim may be as far from the eyes as the feet are from the ground
    if globes.distance(player.position, globes.point(to)) > LAY_REACH + 8.0 {
        return TrackNews::Forbidden;
    }
    let planned = match plan(map.chunks.tracks(), &globes, from, to) {
        Ok(planned) => planned,
        Err(refusal) => return TrackNews::Refused(refusal),
    };
    let built_at = |at: Vec3| {
        let at = globes.point(at);
        let cell = at.floor().as_ivec3();
        player.may_build_at(cell) && cell.y > map.chunks.floor()
    };
    let allowed = planned.curves().all(|curve| {
        (0..=curve.length() as u32).all(|along| built_at(curve.point(along as f32).at))
    });
    if !allowed {
        return TrackNews::Forbidden;
    }
    let free = player.game_mode.is_creative();
    if !free && count(player, ItemId::Rail) < planned.rails() {
        return TrackNews::Rails(planned.rails());
    }
    let tracks = map.chunks.tracks_mut();
    match lay(tracks, &globes, &planned) {
        Ok(sections) => {
            for section in sections {
                tracks.set_built(section, false);
            }
            if !free {
                take(player, ItemId::Rail, planned.rails());
            }
            TrackNews::Laid(planned.length)
        }
        Err(refusal) => TrackNews::Refused(refusal),
    }
}

/// Takes up the section nearest to `at`, and gives its rails back.
fn lift(map: &mut ServerWorldMap, client: u64, at: Vec3) -> TrackNews {
    let Some(player) = map.players.get_mut(&client) else {
        return TrackNews::Forbidden;
    };
    let globes = map.chunks.globes().clone();
    let at = globes.point(at);
    if !at.is_finite() || globes.distance(player.position, at) > LAY_REACH + 8.0 {
        return TrackNews::Forbidden;
    }
    let Some((section, _, point)) = nearest(map.chunks.tracks(), &globes, at, LIFT_REACH) else {
        return TrackNews::NoTrack;
    };
    if !player.may_build_at(globes.point(point.at).floor().as_ivec3()) {
        return TrackNews::Forbidden;
    }
    if map.trains.is_on(&section) {
        return TrackNews::Occupied;
    }
    let rails = rails_of(map, &section);
    map.chunks.tracks_mut().lift(&section);
    let Some(player) = map.players.get_mut(&client) else {
        return TrackNews::Lifted;
    };
    if rails > 0 && !player.game_mode.is_creative() {
        let left = player
            .inventory
            .add_item_to_inventory(stack(ItemId::Rail, rails));
        if left > 0 {
            map.dropped_items
                .drop_from_player(stack(ItemId::Rail, left), player);
        }
    }
    TrackNews::Lifted
}

/// The rails a section gives back: never more than it took.
fn rails_of(map: &ServerWorldMap, section: &Section) -> u32 {
    let curve = map.chunks.tracks().curve(section, map.chunks.globes());
    curve.map_or(0, |curve| (curve.length() / BLOCKS_PER_RAIL) as u32)
}

/// Puts the car `id`, off its rails, back on the track beside it: nothing is told of a vehicle
/// that is no car, or that stands on its rails.
fn rerail(map: &mut ServerWorldMap, client: u64, id: VehicleId) -> Option<TrackNews> {
    let player = map.players.get(&client)?;
    let vehicle = map.chunks.vehicles().get(id).filter(|v| !v.on_rails)?;
    shared::trains::CarShape::of(vehicle)?;
    let at = vehicle.centre_of_mass();
    if map.chunks.globes().distance(player.position, at) > CAR_REACH {
        return Some(TrackNews::Forbidden);
    }
    let look = vehicle.pose.dir_to_world(Vec3::NEG_Z);
    let put = map
        .trains
        .put(&mut map.chunks, id, (at, RERAIL_REACH), look);
    Some(if put {
        TrackNews::Rerailed
    } else {
        TrackNews::NoRoom
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::prelude::Transform;
    use shared::players::game_mode::GameMode;

    const ANN: u64 = 1;
    const START: TrackPoint = TrackPoint {
        at: Vec3::new(0.5, 64.0, 0.5),
        along: Vec3::NEG_Z,
    };

    /// A world with Ann, in Survival, a track layer in hand and `rails` beside it.
    fn world(rails: u32) -> ServerWorldMap {
        let mut map = ServerWorldMap::default();
        let mut ann = Player::new(ANN, "Ann".into(), START.at, Transform::default());
        ann.game_mode = GameMode::Survival;
        ann.inventory.inner.clear();
        let held = stack(ItemId::TrackLayer, 1);
        ann.inventory.inner.insert(ann.hotbar_slot, held);
        if rails > 0 {
            ann.inventory
                .add_item_to_inventory(stack(ItemId::Rail, rails));
        }
        map.players.insert(ANN, ann);
        map
    }

    fn ask(map: &mut ServerWorldMap, asked: TrackMsg) -> Option<TrackNews> {
        answer(map, ANN, asked)
    }

    fn rails(map: &ServerWorldMap) -> u32 {
        count(&map.players[&ANN], ItemId::Rail)
    }

    const LAY: TrackMsg = TrackMsg::Lay {
        from: START,
        to: Vec3::new(0.5, 64.0, -59.5),
    };

    /// The bug caught: rails out of nothing, by laying a track and taking it up.
    #[test]
    fn laying_takes_rails_and_lifting_gives_no_more_back() {
        let mut map = world(0);
        assert!(matches!(ask(&mut map, LAY), Some(TrackNews::Rails(_))));
        assert!(map.chunks.tracks().is_empty());

        let mut map = world(60);
        assert!(matches!(ask(&mut map, LAY), Some(TrackNews::Laid(_))));
        let left = rails(&map);
        assert!(left < 60);
        // its bed is still to be made
        assert!(map.chunks.tracks().unbuilt().next().is_some());
        while !map.chunks.tracks().is_empty() {
            let at = Vec3::new(0.5, 64.0, -30.0);
            let (_, _, near) = nearest(map.chunks.tracks(), map.chunks.globes(), at, 60.0).unwrap();
            let lifted = ask(&mut map, TrackMsg::Lift { at: near.at });
            assert_eq!(lifted, Some(TrackNews::Lifted));
        }
        assert!((left..=60).contains(&rails(&map)));
    }

    /// The bug caught: a client that lays track without the tool, where it may not build, or
    /// from the other end of the world.
    #[test]
    fn a_player_lays_track_only_with_the_layer_where_it_may_build() {
        let mut empty = world(60);
        let ann = empty.players.get_mut(&ANN).unwrap();
        ann.inventory.inner.remove(&ann.hotbar_slot);
        let mut adventurer = world(60);
        adventurer.players.get_mut(&ANN).unwrap().game_mode = GameMode::Adventure;
        let mut fenced = world(60);
        fenced.players.get_mut(&ANN).unwrap().build_zones = Some(vec![(
            bevy::math::IVec3::new(-8, 0, -20),
            bevy::math::IVec3::splat(99),
        )]);
        let mut far = world(60);
        far.players.get_mut(&ANN).unwrap().position.x += 2.0 * LAY_REACH;
        for mut map in [empty, adventurer, fenced, far] {
            assert_eq!(ask(&mut map, LAY), Some(TrackNews::Forbidden));
            assert!(map.chunks.tracks().is_empty());
        }
        let nowhere = TrackMsg::Lay {
            from: TrackPoint {
                at: Vec3::NAN,
                ..START
            },
            to: Vec3::ZERO,
        };
        assert_eq!(ask(&mut world(60), nowhere), Some(TrackNews::Forbidden));
    }
}
