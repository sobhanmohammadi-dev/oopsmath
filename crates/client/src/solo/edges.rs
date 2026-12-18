//! The bodies by the edges of the sheets of a round world (`shared::world::globe`).
//!
//! What a body does to others is computed as on flat land: those over an edge are brought beside
//! it for the time of it (`bring`), then put back (`Brought::back`). What moved past an edge is
//! taken over it once a tick (`cross_edges_system`), and is read meanwhile as well from either
//! side. On flat land none of it does anything.

use std::hash::Hash;

use bevy::math::bounding::{Aabb3d, BoundingVolume};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use shared::players::Player;
use shared::world::{Globes, MobId, Seam, ServerMob};

use crate::solo::init::RealtimeTick;
use crate::solo::world::data::ServerWorldMap;

/// How far from a body those over an edge are brought beside it, in blocks: farther than any
/// creature sees or strikes, less than the void between the sheets of the smallest planet holds.
pub const BROUGHT_FROM: f32 = 96.0;

/// Where a body is, how it goes and where it looks.
#[derive(Clone, Copy, PartialEq)]
pub struct Motion {
    position: Vec3,
    velocity: Vec3,
    look: Quat,
}

impl Motion {
    fn through(&self, way: &Seam) -> Self {
        Self {
            position: way.point(self.position),
            velocity: way.way(self.velocity),
            look: way.rotation() * self.look,
        }
    }
}

pub trait Body {
    fn motion(&self) -> Motion;
    fn set_motion(&mut self, motion: Motion);
}

impl Body for Player {
    fn motion(&self) -> Motion {
        Motion {
            position: self.position,
            velocity: self.velocity,
            look: self.camera_transform.rotation,
        }
    }

    fn set_motion(&mut self, motion: Motion) {
        self.position = motion.position;
        self.velocity = motion.velocity;
        self.camera_transform.rotation = motion.look;
    }
}

impl Body for ServerMob {
    fn motion(&self) -> Motion {
        Motion {
            position: self.position,
            velocity: self.velocity,
            look: self.rotation,
        }
    }

    fn set_motion(&mut self, motion: Motion) {
        self.position = motion.position;
        self.velocity = motion.velocity;
        self.rotation = motion.look;
    }
}

/// The bodies brought beside another over an edge (`bring`), to be put back.
#[must_use = "they are to be put back"]
pub struct Brought<K>(Vec<(K, Seam, [Motion; 2])>);

/// Brings beside `at` those of `bodies` that are near it over an edge.
pub fn bring<K: Copy + Eq + Hash, B: Body>(
    globes: &Globes,
    at: Vec3,
    bodies: &mut HashMap<K, B>,
) -> Brought<K> {
    if !globes.by_edge(at, BROUGHT_FROM) {
        return Brought(Vec::new());
    }
    let near = bodies.iter_mut().filter_map(|(&id, body)| {
        let before = body.motion();
        let way = globes.unfolding(at, before.position)?;
        let there = before.through(&way);
        if there.position.distance(at) > BROUGHT_FROM {
            return None;
        }
        body.set_motion(there);
        Some((id, way.inverse(), [before, there]))
    });
    Brought(near.collect())
}

impl<K: Copy + Eq + Hash> Brought<K> {
    /// Puts them back among `bodies`, with what was done to their motion meanwhile. One taken
    /// meanwhile to a place of its own (a pearl, the spawn) stays there.
    pub fn back<B: Body>(self, globes: &Globes, bodies: &mut HashMap<K, B>) {
        for (id, way, [before, there]) in self.0 {
            let Some(body) = bodies.get_mut(&id) else {
                continue;
            };
            let now = body.motion();
            if now.position != there.position && globes.seam_at(now.position).is_none() {
                continue;
            }
            let turned = now.through(&way);
            // what did not change is as it was, to the last bit
            let kept = |same: bool, old, new| if same { old } else { new };
            body.set_motion(Motion {
                position: kept(
                    now.position == there.position,
                    before.position,
                    turned.position,
                ),
                velocity: kept(
                    now.velocity == there.velocity,
                    before.velocity,
                    turned.velocity,
                ),
                look: if now.look == there.look {
                    before.look
                } else {
                    turned.look
                },
            });
        }
    }
}

/// What `act` does in the world around `at`, the players and the mobs over an edge brought beside
/// it meanwhile.
pub fn beside<T>(
    map: &mut ServerWorldMap,
    at: Vec3,
    act: impl FnOnce(&mut ServerWorldMap) -> T,
) -> T {
    if !map.chunks.globes().by_edge(at, BROUGHT_FROM) {
        return act(map);
    }
    let globes = map.chunks.globes().clone();
    let players = bring(&globes, at, &mut map.players);
    let mobs = bring(&globes, at, &mut map.mobs);
    let done = act(map);
    players.back(&globes, &mut map.players);
    mobs.back(&globes, &mut map.mobs);
    done
}

/// Takes over the edges the mobs and the dropped items that moved past one, and keeps them out of
/// the corners.
pub fn cross_edges_system(mut world_map: ResMut<ServerWorldMap>, tick: Option<Res<RealtimeTick>>) {
    if world_map.chunks.globes().is_empty() {
        return;
    }
    let ServerWorldMap {
        chunks,
        mobs,
        changed_mobs,
        moved_projectiles,
        dropped_items,
        ..
    } = world_map.as_mut();
    let globes = chunks.globes();
    // only the projectiles fly between the ticks of the world
    let all = tick.is_none_or(|tick| tick.is_world_tick());
    let ids: Vec<MobId> = if all {
        mobs.keys().copied().collect()
    } else {
        moved_projectiles.iter().copied().collect()
    };
    for id in ids {
        let Some(mob) = mobs.get_mut(&id).filter(|mob| mob.position.is_finite()) else {
            continue;
        };
        // a giant, whose feet stand far apart, stays on its sheet
        if mob.kind.is_giant() {
            mob.position = globes.held_to_sheet(mob.position);
            continue;
        }
        let out = globes.out_of_corners(mob.position);
        let way = globes.seam_at(out);
        if out != mob.position || way.is_some() {
            mob.position = out;
            if let Some(way) = way {
                mob.carry(&way);
            }
            changed_mobs.insert(id);
        }
    }
    if all {
        dropped_items.cross_edges(globes);
    }
}

/// The box `body` beside `at`, seen over an edge if it is there.
pub fn box_near(globes: &Globes, at: Vec3, body: Aabb3d) -> Aabb3d {
    let centre = Vec3::from(body.center());
    Aabb3d::new(globes.nearest(at, centre), body.half_size())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;
    use shared::messages::{NetworkAction, PlayerFrameInput};
    use shared::players::{bow::BowShot, game_mode::MAX_HEALTH, riding::Riding};
    use shared::world::{
        rails, BlockData, BlockDirection, BlockId, DroppedItem, HorseTraits, ItemId, ItemStack,
        MobKind, WorldRules,
    };
    use shared::TICKS_PER_SECOND;

    use super::*;
    use crate::solo::mob::{arrow, behavior, minecart, pearl, riding};
    use crate::solo::world::edge_tests::{edges, foot, round_land, SHEETS};
    use crate::solo::world::explosion::{explode, Blast};

    /// The round land, with the player 1 standing in `cell`.
    fn world(cell: IVec3) -> World {
        let mut map = ServerWorldMap {
            chunks: round_land(),
            ..Default::default()
        };
        map.players.insert(1, player(1, foot(cell)));
        let mut world = World::new();
        world.insert_resource(map);
        let mut time = Time::<Fixed>::default();
        time.advance_by(Duration::from_secs_f64(1.0 / TICKS_PER_SECOND as f64));
        world.insert_resource(time);
        world
    }

    /// A player in survival whose feet are at `foot`.
    fn player(id: u64, foot: Vec3) -> Player {
        let mut player = Player::new(id, format!("p{id}"), foot, Transform::default());
        player.position.y += player.height / 2.0;
        player
    }

    fn mob(kind: MobKind, foot: Vec3) -> ServerMob {
        ServerMob::new(kind, foot + Vec3::Y * kind.size().y / 2.0)
    }

    fn map(world: &mut World) -> Mut<'_, ServerWorldMap> {
        world.resource_mut::<ServerWorldMap>()
    }

    fn cross(world: &mut World) {
        world.run_system_once(cross_edges_system).unwrap();
    }

    fn on_a_sheet(at: Vec3) -> bool {
        SHEETS.holds(at) && SHEETS.seam(at.x, at.z).is_none()
    }

    #[test]
    fn a_hostile_comes_straight_at_a_player_over_an_edge_and_strikes_it() {
        for (cell, out) in edges() {
            let mut w = world(cell);
            let globes = map(&mut w).chunks.globes().clone();
            let start = globes.point(foot(cell + out * 10));
            map(&mut w).mobs.insert(5, mob(MobKind::Gnawer, start));
            let prey = map(&mut w).players[&1].position;
            let gap = globes.distance(prey, start);
            let mut walked = 0.0;
            for _ in 0..TICKS_PER_SECOND * 20 {
                let before = map(&mut w).mobs[&5].position;
                w.run_system_once(behavior::mob_behavior_system).unwrap();
                cross(&mut w);
                let map = map(&mut w);
                let now = map.mobs[&5].position;
                assert!(on_a_sheet(now), "{now}");
                walked += globes.distance(before, now);
                if map.players[&1].health < MAX_HEALTH {
                    break;
                }
            }
            let map = map(&mut w);
            assert!(map.players[&1].health < MAX_HEALTH, "never reached: {out}");
            assert!(walked < gap * 1.5, "walked {walked} for {gap}");
            assert!(on_a_sheet(map.players[&1].position), "put back");
        }
    }

    #[test]
    fn an_item_is_drawn_to_a_player_over_an_edge_and_picked_up() {
        for (cell, out) in edges() {
            let mut w = world(cell);
            let mut map = map(&mut w);
            let ServerWorldMap {
                chunks,
                players,
                dropped_items,
                ..
            } = &mut *map;
            let globes = chunks.globes();
            let at = globes.point(foot(cell + out)) + Vec3::Y * 0.3;
            let stack = ItemStack {
                item_id: ItemId::Arrow,
                item_type: ItemId::Arrow.get_default_type(),
                nb: 1,
            };
            dropped_items.spawn(DroppedItem {
                pickup_delay_ticks: 0,
                ..DroppedItem::new(stack, at, Vec3::ZERO)
            });
            for _ in 0..TICKS_PER_SECOND {
                dropped_items.attract_items(players, chunks);
                dropped_items.step(chunks, 1.0 / TICKS_PER_SECOND as f32);
                dropped_items.cross_edges(globes);
                dropped_items.pick_up(players, globes);
            }
            assert_eq!(players[&1].inventory.inner.len(), 1, "{out}");
        }
    }

    fn shot() -> BowShot {
        BowShot {
            power: 1.0,
            damage: 4,
            recoverable: true,
            ammo: ItemId::Arrow,
            pierce: 0,
            ammo_type: ItemId::Arrow.get_default_type(),
            flame: 0,
        }
    }

    #[test]
    fn an_arrow_shot_over_an_edge_hits_a_player_and_throws_it_the_way_it_flew() {
        for (cell, out) in edges() {
            let mut w = world(cell);
            let globes = map(&mut w).chunks.globes().clone();
            let there = globes.point(foot(cell + out * 12));
            map(&mut w).players.insert(2, player(2, there));
            let eyes = map(&mut w).players[&1].position;
            let arrow = arrow::arrow(1, eyes, out.as_vec3(), shot());
            map(&mut w).mobs.insert(9, arrow);
            for _ in 0..TICKS_PER_SECOND {
                w.run_system_once(arrow::arrow_system).unwrap();
                cross(&mut w);
            }
            let map = map(&mut w);
            let hit = &map.players[&2];
            assert!(hit.health < MAX_HEALTH, "missed: {out}");
            assert!(on_a_sheet(hit.position));
            let way = globes.unfolding(eyes, hit.position).unwrap();
            let pushed = way.way(hit.velocity);
            assert!(pushed.dot(out.as_vec3()) > 1.0, "{pushed} for {out}");
        }
    }

    #[test]
    fn a_blast_hurts_and_throws_those_over_an_edge_and_breaks_their_ground() {
        for (cell, out) in edges() {
            // far enough to live
            let mut w = world(cell - out * 4);
            let mut map = map(&mut w);
            let globes = map.chunks.globes().clone();
            let at = globes.point(foot(cell + out)) + Vec3::Y * 0.5;
            let dirt = BlockData::new(BlockId::Dirt, BlockDirection::Front);
            for under in [cell, cell + out] {
                map.chunks.set_block(under - IVec3::Y, dirt);
            }
            let rng = &mut rand::thread_rng();
            let outcome = explode(&mut map, &WorldRules::default(), &Blast::tnt(at), rng);
            let hit = &map.players[&1];
            assert!(hit.health < MAX_HEALTH);
            assert!(hit.velocity.dot(out.as_vec3()) < 0.0, "thrown back");
            let sheets: std::collections::HashSet<usize> = outcome
                .broken
                .iter()
                .map(|cell| SHEETS.face_of(cell.x as f32 + 0.5, cell.z as f32 + 0.5))
                .collect();
            assert_eq!(sheets.len(), 2, "both sides of {cell}");
            assert!(outcome
                .broken
                .iter()
                .all(|&cell| map.chunks.place_of(cell) == cell));
        }
    }

    #[test]
    fn a_pearl_thrown_over_an_edge_takes_its_thrower_there() {
        for (cell, out) in edges() {
            let mut w = world(cell);
            let globes = map(&mut w).chunks.globes().clone();
            let eyes = map(&mut w).players[&1].position;
            let thrown = shared::world::pearl::PearlThrow {
                direction: out.as_vec3(),
                carried: Vec3::ZERO,
            };
            map(&mut w).mobs.insert(9, pearl::pearl(1, eyes, thrown));
            for _ in 0..TICKS_PER_SECOND * 5 {
                w.run_system_once(pearl::pearl_system).unwrap();
                cross(&mut w);
            }
            let map = map(&mut w);
            assert!(map.mobs.is_empty());
            let went = globes.nearest(eyes, map.players[&1].position) - eyes;
            assert!(went.dot(out.as_vec3()) > 5.0, "{went} for {out}");
        }
    }

    fn forward(player: &Player, seq: u32) -> PlayerFrameInput {
        PlayerFrameInput {
            delta_ms: 50,
            seq,
            inputs: [NetworkAction::MoveForward].into_iter().collect(),
            camera: player.camera_transform,
            ..Default::default()
        }
    }

    #[test]
    fn a_steed_goes_over_an_edge_under_its_rider() {
        for (cell, out) in edges() {
            let mut w = world(cell);
            let globes = map(&mut w).chunks.globes().clone();
            let start = foot(cell - out * 4);
            let horse = mob(MobKind::Horse, start);
            let traits = HorseTraits::of_kind(MobKind::Horse, &mut rand::thread_rng());
            let heading = (out.x as f32).atan2(out.z as f32);
            let riding = Riding::steed(5, MobKind::Horse, &traits, heading);
            let mut rider = player(1, start);
            rider.position = horse.position + riding.seat_offset();
            rider.riding = Some(riding);
            rider.camera_transform.rotation = Quat::from_rotation_arc(Vec3::NEG_Z, out.as_vec3());
            map(&mut w).players.insert(1, rider);
            map(&mut w).mobs.insert(5, horse);
            for seq in 0..TICKS_PER_SECOND as u32 * 3 {
                let map = &mut *map(&mut w);
                let rider = map.players.get_mut(&1).unwrap();
                let input = forward(rider, seq);
                shared::players::movement::simulate_player_movement(rider, &map.chunks, &input);
                w.run_system_once(riding::riding_system).unwrap();
                cross(&mut w);
                let map = self::map(&mut w);
                let (rider, horse) = (&map.players[&1], &map.mobs[&5]);
                assert!(rider.riding.is_some(), "thrown off");
                let under = rider.position - rider.riding.unwrap().seat_offset();
                assert!(globes.distance(under, horse.position) < 0.01);
            }
            let map = map(&mut w);
            let rider = &map.players[&1];
            assert!(on_a_sheet(rider.position));
            let went = globes.nearest(start, rider.position) - start;
            assert!(went.dot(out.as_vec3()) > 10.0, "{went} for {out}");
            // it goes on straight
            let side = went.with_y(0.0).reject_from(out.as_vec3());
            assert!(side.length() < 0.1, "{side}");
        }
    }

    #[test]
    fn a_minecart_rolls_over_an_edge_with_its_rider() {
        for (cell, out) in edges() {
            let mut w = world(cell);
            let globes = map(&mut w).chunks.globes().clone();
            for along in -6..12 {
                let at = cell + out * along;
                rails::place_rail(&mut map(&mut w).chunks, at, BlockId::Rail, out);
            }
            let start = foot(cell - out * 4);
            let mut cart = mob(MobKind::Minecart, start);
            cart.velocity = out.as_vec3() * 6.0;
            let mut rider = player(1, start);
            rider.riding = Some(Riding::vehicle(5, MobKind::Minecart, 0, 0.0));
            map(&mut w).players.insert(1, rider);
            map(&mut w).mobs.insert(5, cart);
            for seq in 0..TICKS_PER_SECOND as u32 * 3 / 2 {
                let map = &mut *map(&mut w);
                let rider = map.players.get_mut(&1).unwrap();
                let input = PlayerFrameInput {
                    inputs: Default::default(),
                    ..forward(rider, seq)
                };
                shared::players::movement::simulate_player_movement(rider, &map.chunks, &input);
                w.run_system_once(minecart::minecart_system).unwrap();
                w.run_system_once(riding::riding_system).unwrap();
                cross(&mut w);
            }
            let map = map(&mut w);
            let cart = &map.mobs[&5];
            assert!(on_a_sheet(cart.position));
            let went = globes.nearest(start, cart.position) - start;
            assert!(went.dot(out.as_vec3()) > 5.0, "{went} for {out}");
            let rider = &map.players[&1];
            assert!(rider.riding.is_some());
            assert!(globes.distance(rider.position, cart.position) < 2.0);
        }
    }

    #[test]
    fn no_mob_comes_into_a_corner_of_the_sheets() {
        let half = SHEETS.half() as f32;
        let mut w = world(edges()[0].0);
        for (id, at) in [(1, half - 0.5), (2, half + 1.0)] {
            let at = Vec3::new(at, 65.0, at);
            map(&mut w).mobs.insert(id, mob(MobKind::Sheep, at));
        }
        cross(&mut w);
        for mob in map(&mut w).mobs.values() {
            let (gap, _) = SHEETS.corner_gap(mob.position.x, mob.position.z);
            assert!(gap >= SHEETS.corner - 0.01, "{}", mob.position);
            assert!(on_a_sheet(mob.position));
        }
    }
}
