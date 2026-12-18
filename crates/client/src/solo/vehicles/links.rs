//! What goes through the connectors locked together (`docs/rfcs/ship-modules.md`, Connectors):
//! the power and the ergol, which flow by themselves the way their players chose, and the items,
//! which they send; the screen that shows it; and the key that locks and lets go. Each side is
//! what is aboard its vehicle and, for a base, what its pipes take to (`links::side_of`).

use std::collections::{BTreeMap, HashMap};

use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::messages::PlayerId;
use shared::players::Player;
use shared::vehicles::aboard::helm_of;
use shared::vehicles::cargo::contents_mut;
use shared::vehicles::ergol::{self, ERGOL_PER_ITEM};
use shared::vehicles::links::{coupling_of, drawn_to, mouth, side_of, Link, Place, Side};
use shared::vehicles::msg::{Carrying, Flow, Flowing, LinkView, ShipMsg, SideView};
use shared::vehicles::parts::PartKind;
use shared::vehicles::VehicleId;
use shared::world::logistics::into_container;
use shared::world::{ChunkMap, ItemId, ItemStack};
use shared::WORLD_TICKS_PER_SECOND;

use super::dock;
use super::ships::send;
use crate::solo::world::data::ServerWorldMap;

/// The power a link carries at most, in mJ a world tick: 400 kW, what an accumulator gives.
const ENERGY_PER_TICK: u64 = 400_000_000 / WORLD_TICKS_PER_SECOND;
/// The ergol it carries at most in a world tick.
const ERGOL_PER_TICK: f32 = 10.0;
/// The items it carries in a world tick: twenty a second.
const ITEMS_PER_TICK: u32 = 1;
/// How often the sides of a link are looked for again, and its screen told, in world ticks.
const LOOK_EVERY: u64 = 10;
const TELL_EVERY: u64 = 4;
/// How far from the connectors a player may use their screen, in blocks.
const SCREEN_REACH: f32 = 8.0;

/// What goes through each link, by the ship that came, and who looks at it.
#[derive(Resource, Default)]
pub struct Links {
    links: HashMap<VehicleId, Exchange>,
    watching: HashMap<PlayerId, Watching>,
}

/// What goes through a link: the near side is the ship that came.
#[derive(Default)]
struct Exchange {
    energy: Flow,
    ergol: Flow,
    carrying: Option<Carrying>,
    sides: [Side; 2],
    looked: Option<u64>,
    /// What went to the near side at the last tick, in mJ.
    moved: i64,
}

/// The screen a player has open.
struct Watching {
    ship: VehicleId,
    /// Whether its near side is that of the vehicle the ship came to: it flies that one.
    across: bool,
    told: Option<LinkView>,
}

/// The vehicle and the link of the connectors `player` may use now: those of the ship it flies, or
/// `vehicle` beside which it stands.
fn within_reach(
    player: &Player,
    chunks: &ChunkMap,
    vehicle: VehicleId,
) -> Option<(VehicleId, Link)> {
    let (ship, link) = coupling_of(chunks, vehicle)?;
    let flown = helm_of(player, chunks);
    let (at, _) = mouth(chunks.vehicles().get(ship)?, link.1)?;
    let at = chunks.vehicles().get(ship)?.pose.to_world(at);
    let near = chunks.globes().distance(player.position, at) <= SCREEN_REACH;
    (!player.is_dead() && (near || flown == Some(ship) || flown == Some(link.0)))
        .then_some((ship, link))
}

/// Does what the player `client` asks of the connectors.
pub fn asked(world: &mut World, client: PlayerId, msg: &ShipMsg) {
    world.resource_scope(|world, mut links: Mut<Links>| {
        if let Some(mut map) = world.get_resource_mut::<ServerWorldMap>() {
            links.asked(&mut map, client, msg);
        }
    });
}

impl Links {
    fn asked(&mut self, map: &mut ServerWorldMap, client: PlayerId, msg: &ShipMsg) {
        let Some(player) = map.players.get(&client) else {
            return;
        };
        let chunks = &mut map.chunks;
        match *msg {
            ShipMsg::Couple => {
                if let Some(flown) = helm_of(player, chunks) {
                    couple(chunks, flown);
                }
            }
            ShipMsg::OpenLink { vehicle } => {
                if let Some((ship, link)) = within_reach(player, chunks, vehicle) {
                    let across = helm_of(player, chunks) == Some(link.0);
                    let told = None;
                    self.watching
                        .insert(client, Watching { ship, across, told });
                }
            }
            ShipMsg::CloseLink => {
                self.watching.remove(&client);
            }
            ShipMsg::Uncouple => {
                let watched = self.watching.get(&client).map(|watching| watching.ship);
                let of = watched.or_else(|| helm_of(player, chunks));
                let link = of.and_then(|of| within_reach(player, chunks, of));
                if let Some((ship, _)) = link {
                    uncouple(chunks, ship);
                }
            }
            _ => {
                let Some((ship, across)) = self
                    .watching
                    .get(&client)
                    .map(|watching| (watching.ship, watching.across))
                    .filter(|(ship, _)| within_reach(player, chunks, *ship).is_some())
                else {
                    return;
                };
                let exchange = self.links.entry(ship).or_default();
                match *msg {
                    ShipMsg::Carry { item, nb, to_near } => {
                        exchange.carrying = (nb > 0).then_some(Carrying {
                            item,
                            left: nb,
                            to_near: to_near != across,
                        });
                    }
                    ShipMsg::StopCarrying => exchange.carrying = None,
                    ShipMsg::SetFlow { of, flow } => {
                        let flow = if across { flow.across() } else { flow };
                        match of {
                            Flowing::Energy => exchange.energy = flow,
                            Flowing::Ergol => exchange.ergol = flow,
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    /// A world tick of every link of `chunks`.
    pub fn step(&mut self, chunks: &mut ChunkMap, tick: u64) {
        let locked: Vec<(VehicleId, Link)> = chunks
            .vehicles()
            .iter()
            .filter(|(_, vehicle)| shared::vehicles::links::is_coupled(vehicle))
            .filter_map(|(id, vehicle)| Some((id, vehicle.docked?)))
            .collect();
        self.links
            .retain(|id, _| locked.iter().any(|(ship, _)| ship == id));
        for (ship, (station, own, to)) in locked {
            let exchange = self.links.entry(ship).or_default();
            if exchange
                .looked
                .is_none_or(|looked| tick >= looked + LOOK_EVERY || tick < looked)
            {
                exchange.looked = Some(tick);
                exchange.sides = [
                    side_of(chunks, ship, own, station),
                    side_of(chunks, station, to, ship),
                ];
            }
            let to_base = !has_helm(chunks, station);
            exchange.step(chunks, to_base);
        }
    }

    /// What the screen of a link tells, its near side the ship that came unless `across`.
    fn view(&self, chunks: &ChunkMap, ship: VehicleId, across: bool) -> Option<LinkView> {
        let exchange = self.links.get(&ship)?;
        let station = chunks.vehicles().get(ship)?.docked?.0;
        let [near, far] = exchange.sides.each_ref().map(|side| show(chunks, side));
        let power = exchange.moved * WORLD_TICKS_PER_SECOND as i64 / 1000;
        let far_vehicle = if across { ship } else { station };
        let turned = |flow: Flow| if across { flow.across() } else { flow };
        Some(LinkView {
            sides: if across { [far, near] } else { [near, far] },
            to_base: !has_helm(chunks, far_vehicle),
            energy: turned(exchange.energy),
            ergol: turned(exchange.ergol),
            power: if across { -power as i32 } else { power as i32 },
            carrying: exchange.carrying.map(|carrying| Carrying {
                to_near: carrying.to_near != across,
                ..carrying
            }),
        })
    }
}

fn has_helm(chunks: &ChunkMap, id: VehicleId) -> bool {
    chunks.vehicles().get(id).is_some_and(|vehicle| {
        vehicle
            .blocks()
            .any(|(_, block)| PartKind::of(block.id) == Some(PartKind::Helm))
    })
}

/// Locks the ship `flown` to the connector in its reach, or the one that came to it.
pub fn couple(chunks: &mut ChunkMap, flown: VehicleId) {
    let came = drawn_to(chunks, flown);
    if let Some(ship) = came.and_then(|id| chunks.vehicles_mut().get_mut(id)) {
        ship.locking = true;
    }
}

/// Lets go of the connector of `ship`: it is free where it is.
pub fn uncouple(chunks: &mut ChunkMap, ship: VehicleId) {
    if let Some(ship) = chunks.vehicles_mut().get_mut(ship) {
        // the docking sees it loose, and draws it no more until it went away
        ship.anchored = false;
        ship.gear_held = false;
    }
}

impl Exchange {
    /// What goes through it in a world tick.
    fn step(&mut self, chunks: &mut ChunkMap, to_base: bool) {
        let [near, far] = &self.sides;
        self.moved = level(
            self.energy,
            to_base,
            energy_of(chunks, near),
            energy_of(chunks, far),
            ENERGY_PER_TICK,
        );
        if self.moved != 0 {
            pour_energy(chunks, near, self.moved);
            pour_energy(chunks, far, -self.moved);
        }
        self.flow_ergol(chunks, to_base);
        for _ in 0..ITEMS_PER_TICK {
            let Some(carrying) = self.carrying else {
                break;
            };
            let (from, to) = if carrying.to_near {
                (&self.sides[1], &self.sides[0])
            } else {
                (&self.sides[0], &self.sides[1])
            };
            let carried = carry_one(chunks, from, to, carrying.item);
            self.carrying = (carried && carrying.left > 1).then_some(Carrying {
                left: carrying.left - 1,
                ..carrying
            });
        }
    }

    fn flow_ergol(&mut self, chunks: &mut ChunkMap, to_base: bool) {
        let [near, far] = &self.sides;
        // what gives, its tanks dry, opens the ergol of its chests
        for (from, to, gives) in [
            (far, near, self.ergol != Flow::Give),
            (near, far, self.ergol == Flow::Give),
        ] {
            let (held, _) = ergol_of(chunks, from);
            let (have, most) = ergol_of(chunks, to);
            if gives && held < 1.0 && most - have >= ERGOL_PER_ITEM {
                if let Some(ItemStack { .. }) =
                    take_one(chunks, from, Some(ItemId::Ergol), |_| true)
                {
                    pour_ergol(chunks, to, ERGOL_PER_ITEM);
                }
            }
        }
        let whole = |(held, most): (f32, f32)| ((held * 10.0) as u64, (most * 10.0) as u64);
        let moved = level(
            self.ergol,
            to_base,
            whole(ergol_of(chunks, near)),
            whole(ergol_of(chunks, far)),
            (ERGOL_PER_TICK * 10.0) as u64,
        ) as f32
            / 10.0;
        if moved != 0.0 {
            pour_ergol(chunks, near, moved);
            pour_ergol(chunks, far, -moved);
        }
    }
}

/// How much goes to the near side, less than nothing when it gives: each side by what it holds and
/// the most it holds, `rate` at most.
fn level(flow: Flow, to_base: bool, near: (u64, u64), far: (u64, u64), rate: u64) -> i64 {
    let room = |(held, most): (u64, u64)| most.saturating_sub(held);
    let taken = room(near).min(far.0).min(rate) as i64;
    let given = room(far).min(near.0).min(rate) as i64;
    match flow {
        Flow::Take => taken,
        Flow::Give => -given,
        Flow::Auto if to_base => taken,
        Flow::Auto => {
            let all = i128::from(near.1) + i128::from(far.1);
            if all == 0 {
                return 0;
            }
            // what would leave both as full as each other
            let even = (i128::from(far.0) * i128::from(near.1)
                - i128::from(near.0) * i128::from(far.1))
                / all;
            even.clamp(i128::from(-given), i128::from(taken)) as i64
        }
    }
}

/// What the batteries of `side` hold, and the most they hold, in mJ.
fn energy_of(chunks: &ChunkMap, side: &Side) -> (u64, u64) {
    let aboard = side
        .vehicles
        .iter()
        .filter_map(|id| chunks.vehicles().get(*id))
        .map(dock::stored);
    let ashore = side.batteries.iter().filter_map(|at| {
        let capacity = chunks.get_block(*at)?.id.power_props().capacity;
        let held = chunks.power_cell(*at).map_or(0, |cell| cell.energy);
        Some((held.min(capacity), capacity))
    });
    aboard
        .chain(ashore)
        .fold((0, 0), |sum, of| (sum.0 + of.0, sum.1 + of.1))
}

/// Gives `energy` to the batteries of `side`, or takes it: no more than they hold or have room for.
fn pour_energy(chunks: &mut ChunkMap, side: &Side, energy: i64) {
    let mut left = energy;
    for id in &side.vehicles {
        let Some(vehicle) = chunks.vehicles_mut().get_mut(*id) else {
            continue;
        };
        let (held, most) = dock::stored(vehicle);
        let part = left.clamp(-(held as i64), (most - held) as i64);
        if part != 0 {
            dock::pour(vehicle, part);
            left -= part;
        }
    }
    for &at in &side.batteries {
        let Some(capacity) = chunks.get_block(at).map(|b| b.id.power_props().capacity) else {
            continue;
        };
        if chunks.power_cell(at).is_none() {
            chunks.insert_power_cell(at, Default::default());
        }
        if let Some(cell) = chunks.power_cell_mut(at).filter(|_| left != 0) {
            let held = cell.energy.min(capacity) as i64;
            let after = (held + left).clamp(0, capacity as i64);
            left -= after - held;
            cell.energy = after as u64;
        }
    }
}

/// What the tanks of `side` hold, and the most they hold.
fn ergol_of(chunks: &ChunkMap, side: &Side) -> (f32, f32) {
    side.vehicles
        .iter()
        .filter_map(|id| chunks.vehicles().get(*id))
        .fold((0.0, 0.0), |(held, most), vehicle| {
            (held + vehicle.ergol(), most + ergol::capacity(vehicle))
        })
}

fn pour_ergol(chunks: &mut ChunkMap, side: &Side, poured: f32) {
    let mut left = poured;
    for id in &side.vehicles {
        let Some(vehicle) = chunks.vehicles_mut().get_mut(*id) else {
            continue;
        };
        let before = vehicle.ergol();
        vehicle.set_ergol(before + left);
        left -= vehicle.ergol() - before;
    }
}

/// Takes one `item`, or one of anything, that `fits`, out of the containers of `side`.
fn take_one(
    chunks: &mut ChunkMap,
    side: &Side,
    item: Option<ItemId>,
    fits: impl Fn(&ItemStack) -> bool,
) -> Option<ItemStack> {
    // the kinds already found not to fit
    let mut refused: Vec<ItemId> = Vec::new();
    for place in &side.stores {
        let Some((map, at)) = place.of(chunks) else {
            continue;
        };
        let Some(contents) = map.container(at) else {
            continue;
        };
        let found = contents.slots.iter().position(|slot| {
            slot.is_some_and(|stack| {
                let wanted = item.is_none_or(|item| stack.item_id == item);
                let one = ItemStack { nb: 1, ..stack };
                let takes = wanted && !refused.contains(&stack.item_id) && fits(&one);
                if wanted && !takes {
                    refused.push(stack.item_id);
                }
                takes
            })
        });
        let Some(slot) = found else {
            continue;
        };
        let (map, at) = place.of_mut(chunks)?;
        let slot = &mut map.container_mut(at)?.slots[slot];
        let stack = (*slot)?;
        *slot = (stack.nb > 1).then_some(ItemStack {
            nb: stack.nb - 1,
            ..stack
        });
        return Some(ItemStack { nb: 1, ..stack });
    }
    None
}

/// Where in `side` the item `one` goes: where some of it is already, else the first place with
/// room.
fn place_for(chunks: &ChunkMap, side: &Side, one: &ItemStack) -> Option<Place> {
    let mut free = None;
    for &place in &side.stores {
        let Some((map, at)) = place.of(chunks) else {
            continue;
        };
        let Some(contents) = map.container(at) else {
            free = free.or(Some(place));
            continue;
        };
        let most = one.item_id.get_max_stack();
        let joins = |held: &ItemStack| {
            held.item_id == one.item_id && held.item_type == one.item_type && held.nb < most
        };
        if contents.slots.iter().flatten().any(joins) {
            return Some(place);
        }
        if contents.slots.iter().any(Option::is_none) {
            free = free.or(Some(place));
        }
    }
    free
}

/// Carries one `item`, or one of anything, from a side to the other: whether it did.
fn carry_one(chunks: &mut ChunkMap, from: &Side, to: &Side, item: Option<ItemId>) -> bool {
    let room = chunks_room(chunks, to);
    let Some(one) = take_one(chunks, from, item, |one| room.takes(one)) else {
        return false;
    };
    let placed = place_for(chunks, to, &one);
    let left = match placed.and_then(|place| place.of_mut(chunks)) {
        Some((map, at)) => {
            contents_mut(map, at);
            into_container(map, at, one)
        }
        None => Some(one),
    };
    if let Some(left) = left {
        // never lost: back where it comes from, which has room for it
        if let Some((map, at)) =
            place_for(chunks, from, &left).and_then(|place| place.of_mut(chunks))
        {
            into_container(map, at, left);
        }
        return false;
    }
    true
}

/// What a side has room for: any item, or only onto the stacks it holds that are not full.
struct Room {
    free: bool,
    open: Vec<ItemStack>,
}

impl Room {
    fn takes(&self, one: &ItemStack) -> bool {
        self.free
            || self
                .open
                .iter()
                .any(|held| held.item_id == one.item_id && held.item_type == one.item_type)
    }
}

fn chunks_room(chunks: &ChunkMap, side: &Side) -> Room {
    let mut room = Room {
        free: false,
        open: Vec::new(),
    };
    for place in &side.stores {
        let Some((map, at)) = place.of(chunks) else {
            continue;
        };
        match map.container(at) {
            None => room.free = true,
            Some(contents) => {
                room.free |= contents.slots.iter().any(Option::is_none);
                let open = contents.stacks();
                room.open
                    .extend(open.filter(|held| held.nb < held.item_id.get_max_stack()));
            }
        }
        if room.free {
            break;
        }
    }
    room
}

/// What a screen shows of `side`.
fn show(chunks: &ChunkMap, side: &Side) -> SideView {
    let mut items: BTreeMap<ItemId, u32> = BTreeMap::new();
    let (mut used, mut slots) = (0, 0);
    for place in &side.stores {
        let Some((map, at)) = place.of(chunks) else {
            continue;
        };
        slots += shared::world::CHEST_SLOTS;
        for stack in map.container(at).into_iter().flat_map(|held| held.stacks()) {
            used += 1;
            *items.entry(stack.item_id).or_default() += stack.nb;
        }
    }
    let mut items: Vec<(ItemId, u32)> = items.into_iter().collect();
    items.sort_by_key(|(_, nb)| std::cmp::Reverse(*nb));
    let kilojoules = |energy: u64| (energy / 1_000_000) as u32;
    let (energy, energy_room) = energy_of(chunks, side);
    let (ergol, ergol_room) = ergol_of(chunks, side);
    SideView {
        items,
        used,
        slots,
        energy: kilojoules(energy),
        energy_room: kilojoules(energy_room),
        ergol: ergol as u32,
        ergol_room: ergol_room as u32,
    }
}

/// A world tick of the links, and their screens told what changed.
pub fn links_system(
    mut links: Option<ResMut<Links>>,
    mut world_map: ResMut<ServerWorldMap>,
    mut server: ResMut<RenetServer>,
    mut tick: Local<u64>,
) {
    let Some(links) = links.as_deref_mut() else {
        return;
    };
    *tick += 1;
    links.step(&mut world_map.chunks, *tick);
    if !tick.is_multiple_of(TELL_EVERY) || links.watching.is_empty() {
        return;
    }
    let mut watching = std::mem::take(&mut links.watching);
    watching.retain(|client, watching| {
        let Some(player) = world_map.players.get(client) else {
            return false;
        };
        let view = within_reach(player, &world_map.chunks, watching.ship)
            .and_then(|_| links.view(&world_map.chunks, watching.ship, watching.across));
        if view.is_none() || view != watching.told {
            let told = view.clone().map(Box::new);
            send(&mut server, *client, &ShipMsg::Link(told));
        }
        watching.told = view;
        watching.told.is_some()
    });
    links.watching = watching;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solo::vehicles::dock::{step as dock_step, Docking};
    use shared::vehicles::parts::{facing_block, parts_of};
    use shared::vehicles::{Controls, Vehicle, VehiclePose};
    use shared::world::{BlockData, BlockDirection, BlockId};

    const SHIP: VehicleId = VehicleId(1);
    const BASE: VehicleId = VehicleId(2);
    const OTHER: VehicleId = VehicleId(3);

    fn plain(id: BlockId) -> BlockData {
        BlockData::new(id, BlockDirection::Front)
    }

    /// A ship with a cockpit, batteries, a tank, a hold, and a connector under it.
    fn freighter(at: Vec3) -> Vehicle {
        let mut ship = Vehicle::from_blocks(
            [
                (IVec3::ZERO, facing_block(BlockId::Connector, IVec3::NEG_Y)),
                (IVec3::Y, facing_block(BlockId::ServiceSection, IVec3::Y)),
                (
                    IVec3::new(0, 5, 0),
                    facing_block(BlockId::TankSection, IVec3::Y),
                ),
                (
                    IVec3::new(0, 9, 0),
                    facing_block(BlockId::CargoHold, IVec3::Y),
                ),
                (
                    IVec3::new(0, 13, 0),
                    facing_block(BlockId::Capsule, IVec3::Y),
                ),
            ],
            VehiclePose::at(at),
        );
        assert!(ship.take_refused().is_empty() && has_both(&ship));
        ship.gear_held = false;
        ship
    }

    fn has_both(ship: &Vehicle) -> bool {
        let has = |id| ship.blocks().any(|(_, block)| block.id == id);
        has(BlockId::CargoHold) && has(BlockId::Capsule)
    }

    /// The chest and the accumulator of the base at `x`.
    fn chest(x: i32) -> IVec3 {
        IVec3::new(x + 6, 1, 0)
    }
    fn accumulator(x: i32) -> IVec3 {
        IVec3::new(x + 4, 1, 1)
    }

    /// A base about the column `x`: a connector that faces up, whose pipes take to a chest, an
    /// accumulator and a tank, the ship `SHIP` over it.
    fn base(chunks: &mut ChunkMap, id: VehicleId, x: i32) {
        chunks.fill_box(
            IVec3::new(x - 8, 0, -8),
            IVec3::new(x + 12, 0, 8),
            BlockId::Stone,
        );
        for pipe in 2..=5 {
            chunks.set_block(IVec3::new(x + pipe, 1, 0), plain(BlockId::Pipe));
        }
        chunks.set_block(chest(x), plain(BlockId::Chest));
        chunks.insert_container(chest(x), Default::default());
        chunks.set_block(accumulator(x), plain(BlockId::Accumulator));
        let connector = facing_block(BlockId::Connector, IVec3::Y);
        let mut base = Vehicle::from_blocks(
            [(IVec3::ZERO, connector)],
            VehiclePose::at(Vec3::new(x as f32, 1.0, 0.0)),
        );
        base.anchored = true;
        base.gear_held = true;
        chunks.vehicles_mut().insert(id, base);
        // laid on its side against the pipes
        let mut tank = Vehicle::from_blocks(
            [(IVec3::ZERO, facing_block(BlockId::SlimTank, IVec3::NEG_Z))],
            VehiclePose::at(Vec3::new(x as f32 + 4.0, 1.0, -1.0)),
        );
        tank.anchored = true;
        chunks.vehicles_mut().insert(VehicleId(id.0 + 10), tank);
    }

    struct Run {
        chunks: ChunkMap,
        docking: Docking,
        links: Links,
        tick: u64,
    }

    impl Run {
        fn new() -> Self {
            let mut chunks =
                ChunkMap::with_loaded_region(IVec3::new(-32, -16, -32), IVec3::new(95, 47, 31));
            base(&mut chunks, BASE, 0);
            base(&mut chunks, OTHER, 60);
            // a little aside and askew over the first
            let mut ship = freighter(Vec3::new(0.8, 4.0, -0.6));
            ship.pose.rotation = Quat::from_rotation_z(0.15);
            chunks.vehicles_mut().insert(SHIP, ship);
            Self {
                chunks,
                docking: Docking::default(),
                links: Links::default(),
                tick: 0,
            }
        }

        fn ship(&self) -> &Vehicle {
            self.chunks.vehicles().get(SHIP).unwrap()
        }

        fn ship_mut(&mut self) -> &mut Vehicle {
            self.chunks.vehicles_mut().get_mut(SHIP).unwrap()
        }

        fn steps(&mut self, steps: usize) {
            for _ in 0..steps {
                let parts: HashMap<VehicleId, _> = self
                    .chunks
                    .vehicles()
                    .iter()
                    .map(|(id, vehicle)| (id, parts_of(vehicle.blocks())))
                    .collect();
                dock_step(&mut self.docking, &mut self.chunks, &|id| {
                    parts[&id].clone()
                });
            }
        }

        fn lock(&mut self) {
            self.steps(60);
            couple(&mut self.chunks, SHIP);
            self.steps(2);
            assert!(coupling_of(&self.chunks, SHIP).is_some(), "locked");
        }

        fn ticks(&mut self, ticks: u64) {
            for _ in 0..ticks {
                self.tick += 1;
                self.links.step(&mut self.chunks, self.tick);
            }
        }

        fn carry(&mut self, item: Option<ItemId>, nb: u32, to_near: bool) {
            let exchange = self.links.links.entry(SHIP).or_default();
            exchange.carrying = Some(Carrying {
                item,
                left: nb,
                to_near,
            });
        }

        fn held(&self, at: IVec3) -> u32 {
            let held = self.chunks.container(at).unwrap();
            held.stacks().map(|stack| stack.nb).sum()
        }

        fn aboard(&self) -> u32 {
            shared::vehicles::cargo::contents(&self.ship().grid)
                .iter()
                .flat_map(|(_, contents)| contents.stacks())
                .map(|stack| stack.nb)
                .sum()
        }

        /// All the energy there is, in mJ.
        fn energy(&self, x: i32) -> u64 {
            let ashore = self.chunks.power_cell(accumulator(x)).unwrap().energy;
            let aboard: u64 = self
                .chunks
                .vehicles()
                .iter()
                .map(|(_, vehicle)| dock::stored(vehicle).0)
                .sum();
            ashore + aboard
        }
    }

    fn iron(nb: u32) -> ItemStack {
        ItemStack {
            item_id: ItemId::IronIngot,
            item_type: ItemId::IronIngot.get_default_type(),
            nb,
        }
    }

    /// The bug caught: a connector that locks by itself, that the throttle undoes once locked, or
    /// that catches a ship again as it leaves.
    #[test]
    fn a_connector_holds_a_ship_in_line_and_locks_and_lets_go_only_when_asked() {
        let mut run = Run::new();
        run.steps(120);
        assert!(run.ship().pulled.is_some() && run.ship().docked.is_none());
        assert!(!run.ship().anchored);
        couple(&mut run.chunks, SHIP);
        run.steps(2);
        let (station, own, to) = run.ship().docked.expect("locked");
        assert_eq!(station, BASE);
        let at = |id, cell| {
            let vehicle = run.chunks.vehicles().get(id).unwrap();
            vehicle.pose.to_world(mouth(vehicle, cell).unwrap().0)
        };
        assert!(at(SHIP, own).distance(at(BASE, to)) < 1e-3, "face to face");
        assert!(super::dock::coupled(&run.chunks).contains(&SHIP));

        uncouple(&mut run.chunks, SHIP);
        run.steps(120);
        assert!(run.ship().docked.is_none() && run.ship().pulled.is_none());
    }

    /// The bug caught: a pilot who cannot leave a connector that draws the ship, not yet locked.
    #[test]
    fn a_ship_not_locked_leaves_by_its_throttle() {
        let mut run = Run::new();
        run.steps(60);
        run.ship_mut().controls = Controls {
            rise: 1.0,
            ..Controls::IDLE
        };
        let held = run.ship().pose;
        run.steps(1);
        assert!(run.ship().pulled.is_none());
        assert_eq!(run.ship().pose, held, "no longer moved");
    }

    /// The whole way: from a chest on the Earth to one on the Moon, nothing made or lost.
    #[test]
    fn iron_goes_from_a_chest_to_another_through_a_hold() {
        let mut run = Run::new();
        run.chunks.container_mut(chest(0)).unwrap().slots[5] = Some(iron(64));
        run.lock();
        run.carry(Some(ItemId::IronIngot), 64, true);
        run.ticks(30);
        assert_eq!(run.held(chest(0)) + run.aboard(), 64, "on its way");
        run.ticks(40);
        assert_eq!((run.held(chest(0)), run.aboard()), (0, 64));

        uncouple(&mut run.chunks, SHIP);
        run.steps(1);
        run.ship_mut().pose = VehiclePose::at(Vec3::new(60.5, 4.0, 0.2));
        run.steps(1);
        run.lock();
        assert_eq!(run.ship().docked.unwrap().0, OTHER);
        run.carry(None, u32::MAX, false);
        run.ticks(70);
        assert_eq!((run.held(chest(60)), run.aboard()), (64, 0));
        run.ticks(1);
        assert!(run.links.links[&SHIP].carrying.is_none(), "over");
    }

    /// The bug caught: what does not fit lost, or thrown away.
    #[test]
    fn a_full_chest_takes_no_more() {
        let mut run = Run::new();
        let full = run.chunks.container_mut(chest(0)).unwrap();
        full.slots = [Some(iron(64)); shared::world::CHEST_SLOTS as usize];
        let held = run.held(chest(0));
        run.lock();
        let cell = shared::vehicles::cargo::stores(run.ship())[0];
        contents_mut(&mut run.ship_mut().grid, cell).unwrap().slots[0] = Some(iron(3));
        run.carry(None, 3, false);
        run.ticks(20);
        assert_eq!((run.held(chest(0)), run.aboard()), (held, 3));
    }

    /// The bug caught: energy made or lost between the two networks, or a slow charge.
    #[test]
    fn an_accumulator_fills_the_batteries_of_a_ship_in_a_minute_and_takes_back() {
        let mut run = Run::new();
        let at = accumulator(0);
        let full = run.chunks.get_block(at).unwrap().id.power_props().capacity;
        run.chunks.insert_power_cell(at, Default::default());
        run.chunks.power_cell_mut(at).unwrap().energy = full;
        run.lock();
        let before = run.energy(0);
        run.ticks(60 * WORLD_TICKS_PER_SECOND + 1);
        let (held, most) = dock::stored(run.ship());
        assert_eq!(held, most.min(full), "full in a minute");
        assert_eq!(run.energy(0), before);

        run.links.links.get_mut(&SHIP).unwrap().energy = Flow::Give;
        run.ticks(60 * WORLD_TICKS_PER_SECOND + 1);
        assert_eq!(run.chunks.power_cell(at).unwrap().energy, full.min(held));
        assert_eq!(run.energy(0), before);
    }

    /// The bug caught: a tank beside the pipes, or the ergol of a chest, that never reaches the
    /// ship.
    #[test]
    fn a_ship_fills_from_the_tank_then_from_the_ergol_of_the_chests() {
        let mut run = Run::new();
        let tank = VehicleId(BASE.0 + 10);
        let base = run.chunks.vehicles_mut().get_mut(tank).unwrap();
        base.set_ergol(300.0);
        run.chunks.container_mut(chest(0)).unwrap().slots[0] = Some(ItemStack {
            item_id: ItemId::Ergol,
            item_type: ItemId::Ergol.get_default_type(),
            nb: 2,
        });
        run.lock();
        run.ticks(200);
        let poured = 300.0 + 2.0 * ERGOL_PER_ITEM;
        assert!((run.ship().ergol() - poured).abs() < 1.0);
        assert_eq!(run.held(chest(0)), 0);
    }

    /// The bug caught: two ships side by side, one of which drains the other.
    #[test]
    fn two_ships_share_evenly() {
        assert_eq!(level(Flow::Auto, false, (0, 100), (50, 100), 1000), 25);
        assert_eq!(level(Flow::Auto, false, (90, 100), (30, 300), 1000), -60);
        assert_eq!(level(Flow::Auto, true, (90, 100), (30, 300), 1000), 10);
        assert_eq!(level(Flow::Auto, false, (0, 0), (0, 0), 1000), 0);
    }
}
