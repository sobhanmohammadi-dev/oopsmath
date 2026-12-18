//! The gantry (`docs/rfcs/ship-modules.md`, Yard): a block that builds a ship from a plan, in
//! front of it, part by part, from what its builder carries and what the chests beside it hold.
//! The plans are the space ships and stations among the prefabs, and the blueprints the players
//! saved. A ship already there, built by it and not finished, or damaged since, is gone on with.

use std::collections::{HashMap, HashSet, VecDeque};

use bevy::math::{IVec3, Vec3};
use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::vehicles::blueprint::Blueprint;
use shared::vehicles::flight::Axes;
use shared::vehicles::modules::Module;
use shared::vehicles::msg::{GantryWork, Plan, ShipMsg};
use shared::vehicles::parts::{facing_block, parts_of, Part, PartKind};
use shared::vehicles::{Vehicle, VehicleId, VehiclePose, FACES, MAX_VEHICLES};
use shared::world::{BlockData, BlockId, ChunkMap, ItemId};
use shared::GameFolderPaths;

use super::command::{self, BLUEPRINTS_DIR, PREFABS};
use super::forces::GridForces;
use crate::solo::world::data::ServerWorldMap;

/// How far from a player's eyes the gantry it works at may be, and how far it may go while the
/// gantry takes what it carries, in blocks.
const REACH: f32 = 8.0;
const CARRIED_REACH: f32 = 64.0;
/// How many world ticks a gantry takes for a part.
const TICKS_PER_PART: u64 = 5;

/// A plan being built by a gantry.
struct Work {
    builder: u64,
    plan: String,
    vehicle: VehicleId,
    /// The ship before its first part, put in the world with it: an empty vehicle is taken out.
    laid: Option<Vehicle>,
    /// The parts left, the next last.
    left: Vec<(IVec3, BlockData)>,
    of: u32,
    missing: Option<ItemId>,
}

impl Work {
    fn view(&self) -> GantryWork {
        GantryWork {
            plan: self.plan.clone(),
            done: self.of - self.left.len() as u32,
            of: self.of,
            missing: self.missing,
        }
    }
}

/// The gantries at work in the world, by their cells. Not saved: building the same plan again
/// goes on with what stands there.
#[derive(Resource, Default)]
pub struct Gantries(HashMap<IVec3, Work>);

/// The blueprints players saved and the prefabs a gantry builds, by name: those with a module of
/// a ship.
fn plans(world: &World) -> Vec<(String, Vec<(IVec3, BlockData)>)> {
    let mut found: Vec<(String, Vec<(IVec3, BlockData)>)> = Vec::new();
    let mut add = |name: &str, text: &str| {
        let blocks = Blueprint::parse(text).and_then(|plan| plan.blocks());
        let Ok(mut blocks) = blocks else {
            return;
        };
        // a blueprint saved of a ship holds the cells its modules fill, which come with them
        blocks.retain(|(_, block)| !shared::vehicles::modules::is_filling(block.id));
        let of_a_ship = blocks
            .iter()
            .any(|(_, block)| Module::of(block.id).is_some());
        if of_a_ship && !found.iter().any(|(other, _)| other == name) {
            found.push((name.to_string(), blocks));
        }
    };
    if let Some(paths) = world.get_resource::<GameFolderPaths>() {
        let dir = paths.game_folder_path.join(BLUEPRINTS_DIR);
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "ron"))
            .collect();
        files.sort();
        for file in files {
            let name = file.file_stem().and_then(|stem| stem.to_str());
            if let Some((name, text)) = name.zip(std::fs::read_to_string(&file).ok()) {
                add(name, &text);
            }
        }
    }
    for (name, text) in PREFABS {
        add(name, text);
    }
    found
}

/// The item that places `block`.
fn item_of(block: &BlockData) -> Option<ItemId> {
    block.id.picked_item()
}

fn plan_of(name: &str, blocks: &[(IVec3, BlockData)]) -> Plan {
    let mut parts: Vec<(ItemId, u32)> = Vec::new();
    for item in blocks.iter().filter_map(|(_, block)| item_of(block)) {
        match parts.iter_mut().find(|(other, _)| *other == item) {
            Some((_, count)) => *count += 1,
            None => parts.push((item, 1)),
        }
    }
    parts.sort_by_key(|(_, count)| *count);
    let cells = blocks.iter().flat_map(|(at, block)| cells_of(*at, block));
    let (lo, hi) = cells.fold((IVec3::MAX, IVec3::MIN), |(lo, hi), cell| {
        (lo.min(cell), hi.max(cell))
    });
    let ship = full(blocks);
    let mass = ship.mass().mass.max(1e-3);
    Plan {
        name: name.to_string(),
        parts,
        size: hi - lo + IVec3::ONE,
        pushed: GridForces::of(&ship).thrusts().map(|thrust| thrust / mass),
        ring: ring_for(blocks).and_then(|(_, block)| item_of(&block)),
    }
}

/// The ship of `blocks`, its tanks full.
fn full(blocks: &[(IVec3, BlockData)]) -> Vehicle {
    let mut ship = Vehicle::from_blocks(blocks.iter().copied(), VehiclePose::default());
    ship.set_ergol(f32::INFINITY);
    ship
}

/// How fast a maneuvering ring must get a ship going for the slim one to do, in blocks per second
/// squared.
const RING_ENOUGH: f32 = 5.0;
/// How far from the mouth of an engine, or before a helm or a docking port, nothing may be put, in
/// blocks.
const CLEAR_OF_MOUTHS: i32 = 12;

/// The maneuvering ring that pushes the ship of `blocks` the ways it lacks, and where: against a
/// free face of its hull, clear of the mouths of its engines, as near its middle as there is
/// room. None for a ship that lacks no way, or has no such face.
fn ring_for(blocks: &[(IVec3, BlockData)]) -> Option<(IVec3, BlockData)> {
    let ship = full(blocks);
    if ship.abilities().six_ways() {
        return None;
    }
    let mut clear = HashSet::new();
    let axes = Axes::of(&parts_of(ship.blocks()));
    let open = |part: &Part| {
        axes.way_of(part).is_some()
            || matches!(
                part.kind,
                PartKind::Booster | PartKind::Dock | PartKind::Helm | PartKind::Propeller
            )
    };
    for part in parts_of(ship.blocks()).into_iter().filter(open) {
        let long = Module::of(part.id).map_or(1, Module::length);
        let wide = if Module::of(part.id).is_some() { 2 } else { 0 };
        let (a, b) = part.facing.as_vec3().any_orthonormal_pair();
        for far in long..long + CLEAR_OF_MOUTHS {
            for x in -wide..=wide {
                for y in -wide..=wide {
                    let aside = (a * x as f32 + b * y as f32).round().as_ivec3();
                    clear.insert(part.cell + part.facing * far + aside);
                }
            }
        }
    }
    let mut ids = [BlockId::SlimManeuveringRing, BlockId::ManeuveringRing];
    let slim = facing_block(ids[0], IVec3::Y);
    let alone = Vehicle::from_blocks([(IVec3::ZERO, slim)], VehiclePose::default());
    let thrust = GridForces::of(&alone).thrusts()[0];
    if thrust / ship.mass().mass.max(1e-3) < RING_ENOUGH {
        ids.reverse();
    }
    let middle = ship.mass().centre - Vec3::splat(0.5);
    let mut faces: Vec<(IVec3, IVec3)> = ship
        .blocks()
        .flat_map(|(cell, _)| FACES.map(|side| (cell + side, side)))
        .filter(|(cell, _)| ship.block(*cell).is_none())
        .collect();
    faces.sort_by(|(a, _), (b, _)| {
        let far = |cell: &IVec3| cell.as_vec3().distance_squared(middle);
        far(a)
            .total_cmp(&far(b))
            .then(a.to_array().cmp(&b.to_array()))
    });
    ids.into_iter().find_map(|id| {
        let module = Module::of(id)?;
        faces.iter().find_map(|&(at, side)| {
            let block = facing_block(id, side);
            let mut cells = module.cells_at(at, &block).into_iter();
            let free = |cell: IVec3| {
                shared::vehicles::in_grid(cell)
                    && ship.block(cell).is_none()
                    && !clear.contains(&cell)
            };
            cells.all(free).then_some((at, block))
        })
    })
}

fn cells_of(at: IVec3, block: &BlockData) -> Vec<IVec3> {
    Module::of(block.id).map_or_else(|| vec![at], |module| module.cells_at(at, block))
}

/// `blocks` in the order they are built: from the lowest, each against one built before it, so
/// that the ship is in one piece all along. What nothing joins is left out.
fn in_order(blocks: &[(IVec3, BlockData)]) -> Vec<(IVec3, BlockData)> {
    let mut owner: HashMap<IVec3, usize> = HashMap::new();
    for (i, (at, block)) in blocks.iter().enumerate() {
        for cell in cells_of(*at, block) {
            owner.insert(cell, i);
        }
    }
    let lowest = |i: &usize| {
        let (at, block) = &blocks[*i];
        let cells = cells_of(*at, block).into_iter();
        cells.map(|cell| cell.y).min()
    };
    let Some(first) = (0..blocks.len()).min_by_key(lowest) else {
        return Vec::new();
    };
    let mut seen = HashSet::from([first]);
    let mut next = VecDeque::from([first]);
    let mut order = Vec::new();
    while let Some(i) = next.pop_front() {
        let (at, block) = blocks[i];
        order.push((at, block));
        for cell in cells_of(at, &block) {
            for side in FACES {
                if let Some(&other) = owner.get(&(cell + side)) {
                    if seen.insert(other) {
                        next.push_back(other);
                    }
                }
            }
        }
    }
    order
}

/// Whether the player `client_id` is at the gantry at `at`.
fn is_at(map: &ServerWorldMap, client_id: u64, at: IVec3, reach: f32) -> bool {
    let stands = map
        .chunks
        .get_block(at)
        .is_some_and(|block| block.id == BlockId::ShipGantry);
    stands
        && map.players.get(&client_id).is_some_and(|player| {
            let centre = at.as_vec3() + Vec3::splat(0.5);
            !player.is_dead() && player.eye_position().distance(centre) <= reach
        })
}

/// What the gantry at `at` shows the player `client_id` who opened it.
pub fn open(world: &mut World, client_id: u64, at: IVec3) -> Option<ShipMsg> {
    if !is_at(world.get_resource()?, client_id, at, REACH) {
        return None;
    }
    let plans = plans(world);
    let plans = plans
        .iter()
        .map(|(name, blocks)| plan_of(name, blocks))
        .collect();
    let work = world.get_resource::<Gantries>()?.0.get(&at).map(Work::view);
    Some(ShipMsg::Plans { at, plans, work })
}

/// Starts building the plan `name` before the gantry at `at`, for the player `client_id`.
/// With `ring`, the maneuvering ring it lacks goes on it too.
pub fn build(
    world: &mut World,
    client_id: u64,
    at: IVec3,
    name: &str,
    ring: bool,
) -> Option<ShipMsg> {
    if world.get_resource::<Gantries>()?.0.contains_key(&at) {
        return None;
    }
    let (_, mut blocks) = plans(world).into_iter().find(|(plan, _)| plan == name)?;
    if ring {
        blocks.extend(ring_for(&blocks));
    }
    let mut map = world.get_resource_mut::<ServerWorldMap>()?;
    if !is_at(&map, client_id, at, REACH) || !map.players[&client_id].game_mode.may_build() {
        return None;
    }
    let sky_anchor = map.players[&client_id].sky_anchor;
    let Some(work) = start(&mut map.chunks, client_id, at, name, blocks, sky_anchor) else {
        return Some(ShipMsg::NoRoom);
    };
    let view = work.view();
    world.get_resource_mut::<Gantries>()?.0.insert(at, work);
    Some(ShipMsg::Work {
        at,
        work: Some(view),
    })
}

/// The work of the gantry at `at` on the plan `name` of `blocks`: on the ship it left there, or
/// on a new one. None with no room for it.
fn start(
    chunks: &mut ChunkMap,
    builder: u64,
    at: IVec3,
    name: &str,
    blocks: Vec<(IVec3, BlockData)>,
    sky_anchor: IVec2,
) -> Option<Work> {
    let look = chunks.get_block(at)?.direction.offset().as_vec3();
    let order = in_order(&blocks);
    let whole = command::place(
        chunks,
        order.clone(),
        at.as_vec3() + Vec3::new(0.5, 0.0, 0.5),
        look,
    );
    let there = chunks.vehicles().iter().find(|(_, vehicle)| {
        vehicle.anchored
            && vehicle.pose.translation.distance(whole.pose.translation) < 0.1
            && vehicle.pose.rotation.dot(whole.pose.rotation).abs() > 0.999
    });
    let of = order.len() as u32;
    let mut left = order;
    let (id, laid) = if let Some((id, vehicle)) = there {
        left.retain(|(cell, block)| {
            vehicle
                .block(*cell)
                .is_none_or(|there| there.id != block.id)
        });
        (id, None)
    } else {
        if command::overlaps_vehicles(chunks, &whole) || chunks.vehicles().len() >= MAX_VEHICLES {
            return None;
        }
        let mut vehicle = Vehicle::new(whole.pose);
        vehicle.anchored = true;
        vehicle.sky_anchor = sky_anchor;
        (command::new_id(chunks), Some(vehicle))
    };
    left.reverse();
    Some(Work {
        builder,
        plan: name.to_string(),
        vehicle: id,
        laid,
        left,
        of,
        missing: None,
    })
}

/// Stops the gantry at `at`, for the player `client_id`.
pub fn stop(world: &mut World, client_id: u64, at: IVec3) -> Option<ShipMsg> {
    if !is_at(world.get_resource()?, client_id, at, REACH) {
        return None;
    }
    let work = world.get_resource_mut::<Gantries>()?.0.remove(&at)?;
    let mut map = world.get_resource_mut::<ServerWorldMap>()?;
    free(&mut map.chunks, work.vehicle);
    Some(ShipMsg::Work { at, work: None })
}

/// Lets the throttle of the ship `id`, whose gantry is done with it, lift it.
fn free(chunks: &mut ChunkMap, id: VehicleId) {
    if let Some(vehicle) = chunks.vehicles_mut().get_mut(id) {
        vehicle.gear_held = true;
    }
}

/// Takes one `item` from what the builder carries, if it is near, or from the chests beside the
/// gantry at `at`. Whether there was one.
fn take(map: &mut ServerWorldMap, builder: u64, at: IVec3, item: ItemId) -> bool {
    let near = is_at(map, builder, at, CARRIED_REACH);
    if let Some(player) = map.players.get_mut(&builder).filter(|_| near) {
        if player.game_mode.is_creative() {
            return true;
        }
        let slot = (0..shared::MAX_INVENTORY_SLOTS).find(|slot| {
            let held = player.inventory.inner.get(slot);
            held.is_some_and(|stack| stack.item_id == item)
        });
        if let Some(slot) = slot {
            return player.inventory.remove_item_from_stack(slot, 1) == 1;
        }
    }
    for side in FACES {
        let Some(chest) = map.chunks.container(at + side) else {
            continue;
        };
        let found = chest
            .slots
            .iter()
            .position(|stack| stack.is_some_and(|stack| stack.item_id == item));
        let Some(stack) = found.and_then(|slot| {
            let chest = map.chunks.container_mut(at + side)?;
            Some(&mut chest.slots[slot])
        }) else {
            continue;
        };
        *stack = stack
            .filter(|stack| stack.nb > 1)
            .map(|stack| shared::world::ItemStack {
                nb: stack.nb - 1,
                ..stack
            });
        return true;
    }
    false
}

/// A world tick of the gantries: each places a part every `TICKS_PER_PART`, if it finds one.
pub fn gantry_system(
    mut gantries: ResMut<Gantries>,
    mut world_map: ResMut<ServerWorldMap>,
    time: Res<crate::solo::init::ServerTime>,
    mut server: ResMut<RenetServer>,
) {
    if gantries.0.is_empty() || !time.0.is_multiple_of(TICKS_PER_PART) {
        return;
    }
    let map = &mut *world_map;
    gantries.0.retain(|&at, work| {
        let before = work.view();
        let goes_on = step(map, at, work);
        let view = work.view();
        if !goes_on {
            free(&mut map.chunks, work.vehicle);
        }
        if !goes_on || view != before {
            // told to those who may look at it
            let near: Vec<u64> = map
                .players
                .keys()
                .copied()
                .filter(|&client| is_at(map, client, at, REACH))
                .collect();
            let msg = ShipMsg::Work {
                at,
                work: goes_on.then_some(view),
            };
            for client in near {
                super::ships::send(&mut server, client, &msg);
            }
        }
        goes_on
    });
}

/// Places the next part of `work`, of the gantry at `at`. Whether it goes on.
fn step(map: &mut ServerWorldMap, at: IVec3, work: &mut Work) -> bool {
    let stands = map.chunks.get_block(at);
    // its chunk unloaded: it waits
    let Some(stands) = stands else {
        return !map
            .chunks
            .is_chunk_loaded(shared::world::global_block_to_chunk_pos(&at));
    };
    if stands.id != BlockId::ShipGantry {
        return false;
    }
    let Some((cell, block)) = work.left.last().copied() else {
        return false;
    };
    let builder_creative = map
        .players
        .get(&work.builder)
        .is_some_and(|player| player.game_mode.is_creative());
    if work.laid.is_none() && !map.chunks.vehicles().contains(work.vehicle) {
        return false;
    }
    if let Some(item) = item_of(&block) {
        if !take(map, work.builder, at, item) {
            work.missing = Some(item);
            return true;
        }
    }
    work.missing = None;
    work.left.pop();
    if let Some(laid) = work.laid.take() {
        map.chunks.vehicles_mut().insert(work.vehicle, laid);
    }
    let Some(vehicle) = map.chunks.vehicles_mut().get_mut(work.vehicle) else {
        return false;
    };
    let _ = vehicle.set_block(cell, Some(block));
    if block.id.holds_power_cell() && vehicle.block(cell).is_some() {
        vehicle.grid.insert_power_cell(cell, Default::default());
    }
    vehicle.take_refused();
    if work.left.is_empty() {
        if builder_creative {
            vehicle.fuel = shared::vehicles::fuel::MAX_FUEL;
            vehicle.set_ergol(f32::INFINITY);
            command::charge_batteries(vehicle);
        }
        return false;
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::game_mode::GameMode;
    use shared::players::Player;
    use shared::world::{BlockDirection, ItemStack};

    const AT: IVec3 = IVec3::new(0, 0, 0);

    fn yard(mode: GameMode) -> ServerWorldMap {
        let mut map = ServerWorldMap {
            chunks: ChunkMap::with_loaded_region(IVec3::new(-64, -16, -64), IVec3::new(63, 63, 63)),
            ..Default::default()
        };
        map.chunks.fill_box(
            IVec3::new(-64, -4, -64),
            IVec3::new(63, -1, 63),
            BlockId::Stone,
        );
        map.chunks.set_block(
            AT,
            BlockData::new(BlockId::ShipGantry, BlockDirection::Front),
        );
        let mut player = Player::new(
            1,
            "Ann".into(),
            Vec3::new(0.5, 1.0, 2.5),
            Transform::default(),
        );
        player.game_mode = mode;
        map.players.insert(1, player);
        map
    }

    fn prefab(name: &str) -> Vec<(IVec3, BlockData)> {
        let (_, text) = PREFABS.iter().find(|(prefab, _)| *prefab == name).unwrap();
        Blueprint::parse(text).unwrap().blocks().unwrap()
    }

    fn begin(map: &mut ServerWorldMap, name: &str) -> Work {
        start(&mut map.chunks, 1, AT, name, prefab(name), IVec2::ZERO).expect("room")
    }

    /// The bug caught: a ship said to lack a way that a ring cannot give it, a ring put in the way
    /// of its engines, or the builder told of one that is not needed.
    #[test]
    fn a_ring_put_on_a_plan_gives_it_the_ways_it_lacks() {
        for (name, _) in PREFABS {
            let mut blocks = prefab(name);
            let whole = blocks.len();
            blocks.retain(|(_, block)| PartKind::of(block.id) != Some(PartKind::Ring));
            if blocks.len() == whole || full(&blocks).abilities().six_ways() {
                continue;
            }
            // the hull that went over the ring may hang loose without it
            let pieces = full(&blocks).split_off().len();
            let told = plan_of(name, &blocks);
            let ring = ring_for(&blocks).unwrap_or_else(|| panic!("{name}: no room"));
            assert_eq!(told.ring, item_of(&ring.1), "{name}");
            assert!(told.pushed.contains(&0.0), "{name}");
            blocks.push(ring);
            let told = plan_of(name, &blocks);
            assert_eq!(told.ring, None, "{name}");
            assert!(told.pushed.iter().all(|&way| way > 0.0), "{name}");
            let mut ship = full(&blocks);
            assert!(ship.take_refused().is_empty(), "{name}");
            assert!(ship.split_off().len() <= pieces, "{name}: a loose ring");
        }
    }

    /// The bugs caught: a ship left in pieces as it is built, or that is not its plan.
    #[test]
    fn a_gantry_builds_every_ship_whole_and_in_one_piece_all_along() {
        let ships = PREFABS.iter().filter(|(name, _)| {
            let blocks = prefab(name);
            blocks
                .iter()
                .any(|(_, block)| Module::of(block.id).is_some())
        });
        for (name, _) in ships {
            let mut map = yard(GameMode::Creative);
            let mut work = begin(&mut map, name);
            loop {
                let goes_on = step(&mut map, AT, &mut work);
                let vehicle = map.chunks.vehicles().get(work.vehicle).unwrap();
                assert!(vehicle.clone().split_off().is_empty(), "{name}");
                if !goes_on {
                    break;
                }
            }
            let built = map.chunks.vehicles().get(work.vehicle).unwrap();
            for (cell, block) in prefab(name) {
                assert_eq!(built.block(cell).map(|b| b.id), Some(block.id), "{name}");
            }
        }
    }

    /// The bug caught: a ship made of nothing, or a part taken and not placed.
    #[test]
    fn in_survival_a_gantry_takes_each_part_from_the_builder_then_its_chest_and_waits_for_more() {
        let name = "sparrow";
        let mut map = yard(GameMode::Survival);
        let chest = AT + IVec3::X;
        map.chunks
            .set_block(chest, BlockData::new(BlockId::Chest, BlockDirection::Front));
        map.chunks.insert_container(chest, Default::default());
        let mut work = begin(&mut map, name);
        assert!(step(&mut map, AT, &mut work));
        assert!(work.missing.is_some(), "it has nothing");
        // the world takes an empty vehicle out, and the ship with it
        assert_eq!(map.chunks.vehicles().len(), 0);
        // a part in the hand, then one in the chest, each time the one it waits for
        for turn in 0..4 {
            let item = item_of(&work.left.last().unwrap().1).unwrap();
            let stack = ItemStack {
                item_id: item,
                item_type: item.get_default_type(),
                nb: 1,
            };
            if turn % 2 == 0 {
                let player = map.players.get_mut(&1).unwrap();
                player.inventory.inner.insert(3, stack);
            } else {
                map.chunks.container_mut(chest).unwrap().slots[4] = Some(stack);
            }
            let left = work.left.len();
            step(&mut map, AT, &mut work);
            assert_eq!(work.left.len(), left - 1);
            assert!(map.players[&1].inventory.inner.get(&3).is_none());
            assert!(map.chunks.container(chest).unwrap().is_empty());
        }
    }

    /// The bug caught: a gantry that starts another ship beside, or in, the one it left.
    #[test]
    fn a_gantry_goes_on_with_the_ship_it_left() {
        let mut map = yard(GameMode::Creative);
        let mut work = begin(&mut map, "sparrow");
        for _ in 0..3 {
            step(&mut map, AT, &mut work);
        }
        let again = begin(&mut map, "sparrow");
        assert_eq!(again.vehicle, work.vehicle);
        assert_eq!(again.left.len(), work.left.len());
    }
}
