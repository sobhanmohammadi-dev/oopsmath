//! The mounts the players ride (`shared::players::riding`): a player gets on with the right
//! button (on a mount of a pack, its mod seats it, `mobs::ride`), and its moves carry the
//! mount, which the server puts where the rider's simulation says; the passenger of a boat or
//! of a flying mount is carried along with it.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use rand::Rng;
use shared::{
    players::riding::{dismount, seats, Riding},
    world::{HorseTraits, MobAction, MobId, MobKind, ServerMob},
};

use crate::solo::world::data::ServerWorldMap;

/// The seat of `mob` a player named `name` may take, if any: a boat's first free one, a
/// minecart's if free; the only one of a steed grown up, saddled and tamed by that player; of a
/// tamed flying mount, the first for its owner, or else the one behind.
pub fn free_seat(mob: &ServerMob, name: &str) -> Option<u8> {
    free_seat_of(mob, name, mob.kind.is_flying_mount())
}

/// `free_seat`, of a mob that is a flying mount if `flier`, whatever its kind: the tests make a
/// mob of an engine kind one, as no pack kind can be installed in their process.
fn free_seat_of(mob: &ServerMob, name: &str, flier: bool) -> Option<u8> {
    if flier {
        let owner = mob.owner.as_deref()?;
        let free = |seat: u8| mob.riders[seat as usize].is_none().then_some(seat);
        return if owner == name {
            free(0).or_else(|| free(1))
        } else {
            free(1)
        };
    }
    match mob.kind {
        kind if kind.is_steed() => (!mob.is_young()
            && mob.saddled
            && mob.owner.as_deref() == Some(name)
            && mob.riders[0].is_none())
        .then_some(0),
        MobKind::Boat | MobKind::Minecart => {
            (0..seats(mob.kind)).find(|&seat| mob.riders[seat as usize].is_none())
        }
        _ => None,
    }
}

/// The heading of `mob`, as `Riding::heading`.
fn heading_of(mob: &ServerMob) -> f32 {
    let ahead = mob.rotation * Vec3::Z;
    ahead.x.atan2(ahead.z)
}

/// Puts `player` on the free seat of `mob`, whose id is `id`, if it has one. A player whose
/// gravity is not the world's does not mount.
pub fn mount(
    player: &mut shared::players::Player,
    id: MobId,
    mob: &mut ServerMob,
    rng: &mut impl Rng,
) {
    if player.gravity != shared::gravity::Gravity::Down {
        return;
    }
    let Some(seat) = free_seat(mob, &player.name) else {
        return;
    };
    let heading = heading_of(mob);
    let riding = match mob.kind {
        kind if kind.is_flying_mount() => Riding::flyer(id, kind, seat, heading),
        kind if kind.is_steed() => {
            let traits = *mob
                .horse
                .get_or_insert_with(|| HorseTraits::of_kind(kind, rng));
            Riding::steed(id, kind, &traits, heading)
        }
        kind => Riding::vehicle(id, kind, seat, heading),
    };
    mob.riders[seat as usize] = Some(player.id);
    player.riding = Some(riding);
    player.position = mob.position + riding.seat_offset();
    player.velocity = Vec3::ZERO;
    player.fall_distance = 0.0;
    player.on_ground = mob.on_ground;
    player.is_sneaking = false;
    player.is_sprinting = false;
    player.is_flying = false;
}

/// Puts `player`, read from its file on its mount, back on it in `mobs`: where the mount is now,
/// facing its way. A player whose mount is gone, or whose seat another took meanwhile, stands
/// where it left.
pub fn come_back_riding(player: &mut shared::players::Player, mobs: &HashMap<MobId, ServerMob>) {
    let Some(riding) = player.riding else {
        return;
    };
    let seat = riding.seat as usize;
    // its seat may still be marked its own, the server not having freed it yet
    let free = |rider: &Option<shared::messages::PlayerId>| rider.is_none_or(|id| id == player.id);
    let mob = mobs
        .get(&riding.mob)
        .filter(|mob| mob.kind == riding.kind && mob.riders.get(seat).is_some_and(free));
    let Some(mob) = mob else {
        player.riding = None;
        return;
    };
    let riding = Riding {
        heading: heading_of(mob),
        ..riding
    };
    player.riding = Some(riding);
    player.position = mob.position + riding.seat_offset();
    player.velocity = Vec3::ZERO;
    player.fall_distance = 0.0;
    player.on_ground = mob.on_ground;
}

/// What a ridden mob looks like it does, going at `speed` blocks/s: a horse walks, or runs when
/// it gallops; a boat stays still; a flying mount flies (its `Walk`) in the air or walking.
fn ridden_action(riding: &Riding, speed: f32, on_ground: bool) -> MobAction {
    if riding.flier {
        return if on_ground && speed < 0.2 {
            MobAction::Idle
        } else {
            MobAction::Walk
        };
    }
    if !riding.kind.is_steed() || speed < 0.2 {
        MobAction::Idle
    } else if speed > riding.speed * 1.2 {
        MobAction::Flee
    } else {
        MobAction::Walk
    }
}

/// Once the inputs of the tick moved the players: the driver of each mount puts it where its
/// simulation says, each passenger is carried by its boat, and a rider whose mount is gone, or
/// taken, or who died, gets off. The seats of the mobs (`ServerMob::riders`) are those of the
/// riders.
///
/// The seats are emptied first, then taken again by the riders: those of the mobs seated on the
/// last tick (`seated`), whose rider may have left them, gone far or died since, of those a
/// rider rides or got on since (`mount` marks them changed), and of those awake
/// (`AwakeMobs::ids_with_changed`); of every mob on the first tick. The others, asleep and far from every player, nobody sat on.
pub fn riding_system(mut world_map: ResMut<ServerWorldMap>, mut seated: Local<Option<Vec<MobId>>>) {
    let ServerWorldMap {
        players,
        mobs,
        awake_mobs,
        changed_mobs,
        chunks,
        ..
    } = world_map.as_mut();
    match seated.take() {
        None => {
            for mob in mobs.values_mut() {
                mob.riders = [None; 2];
            }
        }
        Some(last) => {
            let near = awake_mobs.ids_with_changed(mobs, changed_mobs, |_| true);
            let ridden: Vec<MobId> = players
                .values()
                .filter_map(|player| player.riding.map(|riding| riding.mob))
                .collect();
            for id in last.iter().chain(&near).chain(&ridden) {
                if let Some(mob) = mobs.get_mut(id) {
                    mob.riders = [None; 2];
                }
            }
        }
    }
    let mut now_seated = Vec::new();
    // In the order of the ids, that the same rider keeps a seat two claim
    let mut ids: Vec<_> = players.keys().copied().collect();
    ids.sort_unstable();
    for player_id in ids {
        let player = players.get_mut(&player_id).expect("a player of the map");
        let Some(mut riding) = player.riding else {
            continue;
        };
        let seat = riding.seat as usize;
        let mob = mobs.get_mut(&riding.mob).filter(|mob| {
            mob.kind == riding.kind && seat < mob.riders.len() && mob.riders[seat].is_none()
        });
        let Some(mob) = mob.filter(|_| !player.is_dead()) else {
            dismount(player, chunks);
            continue;
        };
        mob.riders[seat] = Some(player_id);
        now_seated.push(riding.mob);
        if !riding.is_carried() {
            let before = (mob.position, mob.rotation, mob.action);
            mob.position = player.position - riding.seat_offset();
            mob.rotation = Quat::from_rotation_y(riding.heading);
            mob.velocity = player.velocity;
            mob.on_ground = player.on_ground;
            let speed = player.velocity.with_y(0.0).length();
            mob.action = ridden_action(&riding, speed, player.on_ground);
            mob.target = shared::world::MobTarget::None;
            if before != (mob.position, mob.rotation, mob.action) {
                changed_mobs.insert(riding.mob);
            }
        } else {
            // The passenger is carried, facing where the boat or the minecart goes
            riding.heading = heading_of(mob);
            let mut centre = mob.position;
            // its mount gone over an edge of a round world, it is past it, and crosses it at its
            // next input, as its client predicts (`crossing::cross_edges`)
            if let Some(way) = chunks.globes().unfolding(player.position, centre) {
                centre = way.point(centre);
                let ahead = way.rotation() * mob.rotation * Vec3::Z;
                riding.heading = ahead.x.atan2(ahead.z);
            }
            player.riding = Some(riding);
            player.position = centre + riding.seat_offset();
            player.velocity = Vec3::ZERO;
            player.fall_distance = 0.0;
            player.on_ground = mob.on_ground;
        }
    }
    *seated = Some(now_seated);
}

/// Whether a player drives `mob`: the mob's behaviour leaves it to its rider.
pub fn is_driven(mob: &ServerMob) -> bool {
    mob.riders[0].is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::riding::forward;

    #[test]
    fn a_horse_takes_its_owner_once_saddled_and_a_boat_two_riders() {
        let mut horse = ServerMob::new(MobKind::Horse, Vec3::ZERO);
        horse.owner = Some("Ann".into());
        assert_eq!(free_seat(&horse, "Ann"), None);
        horse.saddled = true;
        assert_eq!(free_seat(&horse, "Ann"), Some(0));
        assert_eq!(free_seat(&horse, "Bob"), None);
        horse.riders[0] = Some(1);
        assert_eq!(free_seat(&horse, "Ann"), None);

        let mut boat = ServerMob::new(MobKind::Boat, Vec3::ZERO);
        assert_eq!(free_seat(&boat, "Bob"), Some(0));
        boat.riders[0] = Some(1);
        assert_eq!(free_seat(&boat, "Bob"), Some(1));
        boat.riders[1] = Some(2);
        assert_eq!(free_seat(&boat, "Bob"), None);
    }

    #[test]
    fn a_tamed_flying_mount_takes_its_owner_ahead_and_anyone_behind() {
        let mut wyvern = ServerMob::new(MobKind::Horse, Vec3::ZERO);
        assert_eq!(
            free_seat_of(&wyvern, "Ann", true),
            None,
            "a wild one carries no one"
        );
        wyvern.owner = Some("Ann".into());
        assert_eq!(free_seat_of(&wyvern, "Ann", true), Some(0));
        assert_eq!(free_seat_of(&wyvern, "Bob", true), Some(1));
        wyvern.riders[0] = Some(1);
        assert_eq!(free_seat_of(&wyvern, "Bob", true), Some(1));
        wyvern.riders[1] = Some(2);
        assert_eq!(free_seat_of(&wyvern, "Cid", true), None);
        assert_eq!(free_seat_of(&wyvern, "Ann", true), None);
        // The owner takes the seat behind when another sits ahead (a mod seated it)
        wyvern.riders[1] = None;
        assert_eq!(free_seat_of(&wyvern, "Ann", true), Some(1));
    }

    #[test]
    fn a_flying_mount_looks_as_if_it_flies_but_standing_on_the_ground() {
        let riding = shared::players::riding::Riding::flyer(1, MobKind::Horse, 0, 0.0);
        assert_eq!(ridden_action(&riding, 0.0, true), MobAction::Idle);
        assert_eq!(ridden_action(&riding, 0.0, false), MobAction::Walk);
        assert_eq!(ridden_action(&riding, 3.0, true), MobAction::Walk);
    }

    #[test]
    fn a_mob_turned_to_a_heading_gives_it_back() {
        let mut mob = ServerMob::new(MobKind::Boat, Vec3::ZERO);
        mob.rotation = Quat::from_rotation_y(1.0);
        assert!((heading_of(&mob) - 1.0).abs() < 1e-5);
        assert!((mob.rotation * Vec3::Z - forward(1.0)).length() < 1e-5);
    }

    /// The bug caught: a player who left on its horse came back on foot where it had left, and
    /// one who left in a boat that drifted on came back beside nothing.
    #[test]
    fn a_rider_who_comes_back_is_on_its_mount_where_it_went() {
        let mut map = ServerWorldMap::default();
        let mut boat = ServerMob::new(MobKind::Boat, Vec3::new(0.5, 1.0, 0.5));
        let mut player = shared::players::Player::new(1, "Ann".into(), Vec3::ZERO, default());
        mount(&mut player, 5, &mut boat, &mut rand::thread_rng());
        let riding = player.riding.expect("on its boat");
        // While Ann was away, the boat drifted and turned
        boat.position += Vec3::new(20.0, 0.0, -7.0);
        boat.rotation = Quat::from_rotation_y(2.0);
        map.mobs.insert(5, boat);

        let mut back = shared::players::Player::new(1, "Ann".into(), player.position, default());
        back.riding = Some(riding);
        come_back_riding(&mut back, &map.mobs);
        let boat = &map.mobs[&5];
        let riding = back.riding.expect("back on its boat");
        assert!((riding.heading - heading_of(boat)).abs() < 1e-5);
        assert!(back.position.distance(boat.position + riding.seat_offset()) < 1e-5);

        // and the server keeps it there, its boat where it drifted
        map.players.insert(1, back);
        let mut app = App::new();
        app.insert_resource(map).add_systems(Update, riding_system);
        app.update();
        let map = app.world().resource::<ServerWorldMap>();
        assert!(map.players[&1].riding.is_some());
        assert_eq!(map.mobs[&5].riders, [Some(1), None]);
    }

    /// The bug caught: a player who comes back on a mount that is gone, or whose seat another
    /// took meanwhile, sits on nothing or beside another.
    #[test]
    fn a_rider_whose_mount_is_gone_or_taken_comes_back_on_foot() {
        let mut mobs = HashMap::default();
        let mut boat = ServerMob::new(MobKind::Boat, Vec3::new(0.5, 1.0, 0.5));
        let left = Vec3::new(3.0, 2.0, 3.0);
        let mut player = shared::players::Player::new(1, "Ann".into(), left, default());
        mount(&mut player, 5, &mut boat, &mut rand::thread_rng());
        let riding = player.riding;
        let back = |mobs: &HashMap<MobId, ServerMob>| {
            let mut back = shared::players::Player::new(1, "Ann".into(), left, default());
            back.riding = riding;
            come_back_riding(&mut back, mobs);
            back
        };
        let gone = back(&mobs);
        assert_eq!((gone.riding, gone.position), (None, left));
        // Bob sits where Ann sat
        boat.riders[0] = Some(2);
        mobs.insert(5, boat);
        let taken = back(&mobs);
        assert_eq!((taken.riding, taken.position), (None, left));
    }

    #[test]
    fn a_seat_left_far_from_every_player_is_free_again() {
        let mut map = ServerWorldMap::default();
        let mut boat = ServerMob::new(MobKind::Boat, Vec3::new(0.5, 1.0, 0.5));
        let mut player = shared::players::Player::new(1, "Ann".into(), Vec3::ZERO, default());
        mount(&mut player, 5, &mut boat, &mut rand::thread_rng());
        map.mobs.insert(5, boat);
        map.players.insert(1, player);
        let mut app = App::new();
        app.insert_resource(map).add_systems(Update, riding_system);
        app.update();
        assert_eq!(
            app.world().resource::<ServerWorldMap>().mobs[&5].riders,
            [Some(1), None]
        );

        // Ann goes far away, its boat asleep: the seat is empty all the same
        let mut map = app.world_mut().resource_mut::<ServerWorldMap>();
        map.awake_mobs = crate::solo::mob::sleep::AwakeMobs::only(Vec::new());
        let ann = map.players.get_mut(&1).unwrap();
        ann.riding = None;
        ann.position = Vec3::X * 5000.0;
        app.update();
        let boat = &app.world().resource::<ServerWorldMap>().mobs[&5];
        assert_eq!(boat.riders, [None, None]);
        assert_eq!(free_seat(boat, "Bob"), Some(0));
    }
}
