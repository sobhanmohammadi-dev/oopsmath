//! Crashes (`docs/rfcs/vehicles.md`, Damage): a vehicle that hits something hard comes apart.
//!
//! The physics stops a rigid hull within a step or a few. A blow starts when the velocity of a
//! body jumps at once (`Crashes::watch`), and ends `WINDOW` steps later: the energy of motion the
//! vehicle lost meanwhile, as a speed, is its shock (`shared::vehicles::crash`). Two vehicles
//! that hit each other share what they lost together.
//!
//! The shock is whole where the vehicle was touched and fades through its hull. Each part of it,
//! a module or a block, stands a shock by its hardness (`crash::stands`): short of it a module
//! breaks down, past it the part comes off whole, a vehicle of its own, and well past it a module
//! bursts into plates (`break_up`). The part of the pilot stays the vehicle, whatever is left
//! around it, and never bursts.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use bevy::math::{IVec3, Vec3};
use rand::Rng;
use rapier3d::prelude as r;
use shared::players::{game_mode::DamageSource, Player};
use shared::vehicles::crash::{
    crew_damage, is_wreck, stands, BLOWS_FROM, BURSTS_FROM, FAULTS_FROM, LEGS_TAKE, SAFE,
};
use shared::vehicles::parts::{worth, PartKind};
use shared::vehicles::{aboard, ergol, modules, Vehicle, VehicleId, FACES, MAX_VEHICLES};
use shared::world::{BlockData, BlockDirection, BlockId, ChunkMap};

use super::physics::from_r;

/// How many steps after a body was stopped its blow is told over: a big hull that comes down on an
/// edge takes a few to stop.
const WINDOW: u64 = 4;
/// The change of a velocity in a step, in blocks per second, and of a spin, in radians per
/// second, that starts a blow: no engine and no wind gives as much.
const JOLT: f32 = 4.0;
const SPIN_JOLT: f32 = 0.5;
/// How fast, in blocks per second, a point goes into what it hits, not merely lies on it.
const CLOSING: f32 = 1.0;
/// How deep in another, in blocks, a point ran into it whatever way they face: a block driven into
/// another is pushed out by its nearest side.
const DEEP: f32 = 0.1;
/// What a shock loses per block of hull it goes through.
const FADES: f32 = 1.2;
/// The least shock that tears the part of the pilot off its ship, which is lost then: a nose
/// knocked in costs modules, not the ship.
const PILOT_HELD: f32 = 34.0;
/// The softest shock told to the clients, which hear it.
const HEARD_FROM: f32 = 6.0;
/// The most parts that come off in a crash: the smallest beyond are broken.
const MOST_PIECES: usize = 24;
/// The most wrecks of a world: the smallest beyond go as others come.
const MOST_WRECKS: usize = 96;
/// The most blocks broken told to the clients.
const MOST_TOLD: usize = 24;
/// How many steps a part that came off, and what is left of the vehicle, crash no more: they knock
/// about as they fly apart.
const PIECE_SPARED: u64 = 120;
const HULL_SPARED: u64 = 30;
/// The share of the blocks of the skin of a module that burst which fly as plates.
const PLATES: f64 = 0.65;
/// The side of the lumps in which loose blocks and plates come off, in blocks.
const LUMP: i32 = 3;
/// The power of the blast of a tank nearly dry, and what ergol adds to it, up to a section's.
const LEAST_BLAST: f32 = 3.0;
const BLAST_OF_ERGOL: f32 = 3.0;
const FULL_BLAST_ERGOL: f32 = 8.0 * ergol::TANK_ERGOL;

/// A crash, over: what the world does of it (`physics::vehicle_physics_system`), and the clients.
#[derive(Clone, Debug)]
pub struct Crash {
    pub vehicle: VehicleId,
    /// Where it was touched, in the world.
    pub at: Vec3,
    pub shock: f32,
    /// The power of the blast of its tanks, if one was broken.
    pub blast: Option<f32>,
    /// The parts that came off.
    pub pieces: Vec<VehicleId>,
    /// The blocks lost, where they were in the world: a module is its core.
    pub lost: Vec<(Vec3, BlockId)>,
}

impl Crash {
    /// The power of the blow to the ground, none for a shock that does not dig it.
    pub fn digs(&self) -> Option<f32> {
        (self.shock > BLOWS_FROM).then_some(1.5 + (self.shock - BLOWS_FROM) * 0.08)
    }

    /// The blocks told to the clients.
    pub fn told(&self) -> Vec<(Vec3, BlockId)> {
        let step = self.lost.len().div_ceil(MOST_TOLD).max(1);
        self.lost.iter().step_by(step).copied().collect()
    }
}

/// A body free to move, as it was before a step.
pub struct Moving {
    pub id: VehicleId,
    pub body: r::RigidBodyHandle,
    pub collider: r::ColliderHandle,
    velocity: Vec3,
    spin: Vec3,
    /// Its centre of mass, in the world.
    middle: Vec3,
}

impl Moving {
    /// How its point that is `at` in the world went.
    fn going(&self, at: Vec3) -> Vec3 {
        self.velocity + self.spin.cross(at - self.middle)
    }

    pub fn of(
        world: &r::PhysicsWorld,
        id: VehicleId,
        body: r::RigidBodyHandle,
        collider: r::ColliderHandle,
    ) -> Option<Self> {
        let rb = world.bodies.get(body).filter(|rb| !rb.is_sleeping())?;
        Some(Self {
            id,
            body,
            collider,
            velocity: from_r(rb.linvel()),
            spin: from_r(rb.angvel()),
            middle: from_r(rb.center_of_mass()),
        })
    }
}

/// A blow not over, which is one only if something was touched meanwhile (water stops a vehicle and
/// touches nothing): how the vehicle went before it, and what it hit if that moves too.
struct Blow {
    since: u64,
    velocity: Vec3,
    spin: Vec3,
    other: Option<(VehicleId, Vec3, Vec3)>,
    /// Where it was touched, in its grid: a point in each cell.
    touched: BTreeMap<[i32; 3], Vec3>,
}

/// The blows under way, and the vehicles that crash no more until a step.
#[derive(Default)]
pub struct Crashes {
    blows: BTreeMap<VehicleId, Blow>,
    spared: HashMap<VehicleId, u64>,
}

/// The points where the collider of `moving` ran into another, in its frame, and the other. By the
/// way they went, `before` the step: the solver clears the impulses of a body it stopped dead, and
/// what a vehicle stands or slides on did not stop it.
fn contacts(
    world: &r::PhysicsWorld,
    moving: &Moving,
    before: &[Moving],
) -> Vec<(Vec3, r::ColliderHandle)> {
    let mut found = Vec::new();
    let Some(collider) = world.colliders.get(moving.collider) else {
        return found;
    };
    let pose = collider.position();
    for pair in world.narrow_phase.contact_pairs_with(moving.collider) {
        let r::PairContacts::Rigid(contacts) = &pair.contacts else {
            continue;
        };
        let first = pair.collider1 == moving.collider;
        let other = if first {
            pair.collider2
        } else {
            pair.collider1
        };
        let met = before.iter().find(|met| met.collider == other);
        for manifold in &contacts.manifolds {
            // a point of a composite shape (the voxels of a grid) is in the frame of the subshape
            let (subshape, normal) = if first {
                (manifold.subshape_pos1(), manifold.local_n1)
            } else {
                (manifold.subshape_pos2(), manifold.local_n2)
            };
            let out = from_r(pose.transform_vector(normal));
            for point in &manifold.points {
                let local = if first {
                    point.local_p1
                } else {
                    point.local_p2
                };
                let at = subshape.map_or(local, |subshape| subshape.transform_point(local));
                let there = from_r(pose.transform_point(at));
                let towards = moving.going(there) - met.map_or(Vec3::ZERO, |met| met.going(there));
                if towards.dot(out) > CLOSING || point.dist < -DEEP {
                    // a little into the block touched
                    found.push((from_r(at) - from_r(normal) * 0.25, other));
                }
            }
        }
    }
    found
}

/// The vehicle a collider belongs to, by the user data of its body.
pub fn vehicle_of(world: &r::PhysicsWorld, collider: r::ColliderHandle) -> Option<VehicleId> {
    let body = world.colliders.get(collider)?.parent()?;
    // `physics::make_body` gives a vehicle's body its number plus one: the terrain's has none
    let data = world.bodies.get(body)?.user_data;
    (data != 0).then(|| VehicleId((data - 1) as u64))
}

/// Twice the energy of motion of `vehicle` going at `velocity` and `spin`.
fn energy(vehicle: &Vehicle, velocity: Vec3, spin: Vec3) -> f32 {
    let (mass, turn) = (vehicle.mass(), vehicle.pose.dir_to_local(spin));
    mass.mass * velocity.length_squared() + turn.dot(mass.inertia * turn)
}

impl Crashes {
    /// Takes in what the last step, `tick`, did to the bodies `before` it.
    pub fn watch(&mut self, world: &r::PhysicsWorld, before: &[Moving], tick: u64) {
        self.spared.retain(|_, until| tick < *until);
        for moving in before {
            let Some(rb) = world.bodies.get(moving.body) else {
                continue;
            };
            if self.spared.contains_key(&moving.id) {
                continue;
            }
            let jolt = (from_r(rb.linvel()) - moving.velocity).length();
            let turn = (from_r(rb.angvel()) - moving.spin).length();
            let open = self.blows.contains_key(&moving.id);
            if !open && jolt < JOLT && turn < SPIN_JOLT {
                continue;
            }
            let touched = contacts(world, moving, before);
            // the other is as it was before this blow, which may have begun a step ago
            let met = touched.iter().find_map(|(_, collider)| {
                let id = vehicle_of(world, *collider)?;
                let begun = self.blows.get(&id).map(|blow| (blow.velocity, blow.spin));
                let before = || {
                    before
                        .iter()
                        .find(|met| met.id == id)
                        .map(|met| (met.velocity, met.spin))
                };
                begun
                    .or_else(before)
                    .map(|(velocity, spin)| (id, velocity, spin))
            });
            let blow = self.blows.entry(moving.id).or_insert_with(|| Blow {
                since: tick,
                velocity: moving.velocity,
                spin: moving.spin,
                other: None,
                touched: BTreeMap::new(),
            });
            blow.other = blow.other.or(met);
            for (point, _) in touched {
                blow.touched
                    .entry(point.floor().as_ivec3().to_array())
                    .or_insert(point);
            }
        }
    }

    /// Forgets the blow to `id`, which goes on in another frame.
    pub fn forget(&mut self, id: VehicleId) {
        self.blows.remove(&id);
    }

    /// Breaks up the vehicles of `chunks` whose blow is over at `tick`.
    pub fn resolve(&mut self, chunks: &mut ChunkMap, tick: u64) -> Vec<Crash> {
        if self.blows.is_empty() {
            return Vec::new();
        }
        let mut over = Vec::new();
        self.blows.retain(|id, blow| {
            let going = tick < blow.since + WINDOW;
            if !going {
                let touched: Vec<Vec3> = blow.touched.values().copied().collect();
                over.push((*id, blow.velocity, blow.spin, blow.other, touched));
            }
            going
        });
        // all measured before any is broken: two that hit each other are told of both
        let shocks: Vec<f32> = over
            .iter()
            .map(|(id, velocity, spin, other, touched)| {
                let (id, velocity, spin, other) = (*id, *velocity, *spin, *other);
                let lost = |id: VehicleId, velocity: Vec3, spin: Vec3| {
                    let vehicle = chunks.vehicles().get(id)?;
                    let left = energy(vehicle, vehicle.velocity, vehicle.spin);
                    Some((
                        energy(vehicle, velocity, spin) - left,
                        vehicle.mass().mass.max(0.01),
                    ))
                };
                let Some((own, mass)) = lost(id, velocity, spin) else {
                    return 0.0;
                };
                let both = other.and_then(|(id, velocity, spin)| lost(id, velocity, spin));
                let spent = both.map_or(own, |(other, _)| (own + other) / 2.0);
                // no harder than they met: a plate hit by a hull takes little of what the hull lost
                let vehicle = chunks.vehicles().get(id).expect("measured above");
                let middle = vehicle.pose.to_local(vehicle.centre_of_mass());
                let reach = touched.iter().map(|at| at.distance(middle));
                let met = (velocity - other.map_or(Vec3::ZERO, |(_, velocity, _)| velocity))
                    .length()
                    + spin.length() * reach.fold(0.0, f32::max);
                (spent.max(0.0) / mass).sqrt().min(met)
            })
            .collect();
        let mut crashes = Vec::new();
        for ((id, velocity, _, _, touched), shock) in over.into_iter().zip(shocks) {
            if shock < HEARD_FROM || touched.is_empty() {
                continue;
            }
            let crash = break_up(
                chunks,
                id,
                shock,
                velocity,
                &touched,
                &mut rand::thread_rng(),
            );
            let Some(crash) = crash else { continue };
            if !crash.pieces.is_empty() || !crash.lost.is_empty() {
                self.spared.insert(id, tick + HULL_SPARED);
            }
            for piece in &crash.pieces {
                self.spared.insert(*piece, tick + PIECE_SPARED);
            }
            crashes.push(crash);
        }
        crashes
    }
}

/// A module whole, or a block alone.
struct Part {
    core: IVec3,
    of: BlockData,
    module: bool,
    cells: Vec<IVec3>,
    /// The shock that reached it, and what it stands.
    felt: f32,
    stands: f32,
}

/// The parts of `ship`, none of which felt anything yet.
fn parts(ship: &Vehicle) -> Vec<Part> {
    let mut parts = Vec::new();
    let mut taken: HashSet<IVec3> = HashSet::new();
    for (core, of) in modules::cores(ship.blocks()) {
        let cells = modules::Module::of(of.id)
            .expect("a core")
            .cells_at(core, &of);
        taken.extend(&cells);
        parts.push((core, of, true, cells));
    }
    parts.extend(
        ship.blocks()
            .filter(|(cell, _)| !taken.contains(cell))
            .map(|(cell, block)| (cell, block, false, vec![cell])),
    );
    parts
        .into_iter()
        .map(|(core, of, module, cells)| Part {
            core,
            of,
            module,
            cells,
            felt: 0.0,
            // none is unbreakable
            stands: of.id.get_hardness().map_or(f32::INFINITY, stands),
        })
        .collect()
}

/// Whether `ship` came down, going `way` in its grid, on landing legs or gear, let down and
/// touched first: the cells `touched` are theirs.
fn on_its_legs(ship: &Vehicle, parts: &[Part], way: Vec3, touched: &HashSet<IVec3>) -> bool {
    let of_legs = |part: &&Part| {
        let down = match PartKind::of(part.of.id) {
            Some(PartKind::Leg) if !ship.is_folded(part.of.id) => -modules::axes(&part.of).z_axis,
            Some(PartKind::Gear) => shared::vehicles::parts::facing(&part.of).as_vec3(),
            _ => return false,
        };
        down.dot(way) > 0.7
    };
    let legs: HashSet<IVec3> = parts
        .iter()
        .filter(of_legs)
        .flat_map(|part| part.cells.iter().copied())
        .collect();
    // what is behind them touches too once they are driven in
    let along = |cell: &IVec3| cell.as_vec3().dot(way);
    let hit = || touched.iter().filter(|cell| ship.block(**cell).is_some());
    let first = hit().map(along).fold(f32::NEG_INFINITY, f32::max);
    !legs.is_empty()
        && first.is_finite()
        && hit().all(|cell| legs.contains(cell) || along(cell) < first - 0.5)
}

/// The cells of `cells` by lumps of those joined by their faces.
fn joined(cells: impl IntoIterator<Item = IVec3>) -> Vec<Vec<IVec3>> {
    let mut left: BTreeSet<[i32; 3]> = cells.into_iter().map(|cell| cell.to_array()).collect();
    let mut lumps = Vec::new();
    while let Some(first) = left.pop_first() {
        let mut lump = vec![IVec3::from_array(first)];
        let mut next = 0;
        while next < lump.len() {
            for side in FACES {
                let beside = lump[next] + side;
                if left.remove(&beside.to_array()) {
                    lump.push(beside);
                }
            }
            next += 1;
        }
        lumps.push(lump);
    }
    lumps
}

/// The lump a loose cell comes off in.
fn lump_of(cell: IVec3) -> [i32; 3] {
    cell.div_euclid(IVec3::splat(LUMP)).to_array()
}

/// Breaks up the vehicle `id` of `chunks`, stopped from `velocity` by a shock of `shock` where it
/// was `touched` (in its grid). None when it is gone.
pub fn break_up(
    chunks: &mut ChunkMap,
    id: VehicleId,
    shock: f32,
    velocity: Vec3,
    touched: &[Vec3],
    rng: &mut impl Rng,
) -> Option<Crash> {
    let ship = chunks.vehicles().get(id)?;
    let middle = touched.iter().sum::<Vec3>() / touched.len() as f32;
    let at = ship.pose.to_world(middle);
    let mut crash = Crash {
        vehicle: id,
        at,
        shock,
        blast: None,
        pieces: Vec::new(),
        lost: Vec::new(),
    };
    if shock <= SAFE {
        return Some(crash);
    }
    let mut parts = parts(ship);
    let way = ship
        .pose
        .dir_to_local(velocity - ship.velocity)
        .normalize_or_zero();
    let cells: HashSet<IVec3> = touched.iter().map(|at| at.floor().as_ivec3()).collect();
    let cushion = if on_its_legs(ship, &parts, way, &cells) {
        LEGS_TAKE
    } else {
        0.0
    };
    crash.shock = shock - cushion;
    for part in &mut parts {
        let near = part
            .cells
            .iter()
            .flat_map(|cell| touched.iter().map(|at| at.distance(cell.as_vec3() + 0.5)))
            .fold(f32::INFINITY, f32::min);
        // the legs take the whole of it
        let whole = if near < 1.0 { shock } else { crash.shock };
        part.felt = whole - FADES * (near - 1.0).max(0.0);
    }
    if !parts
        .iter()
        .any(|part| part.felt > part.stands * FAULTS_FROM)
    {
        return Some(crash);
    }

    // The part of the pilot stays the vehicle, else that of its Core
    let of_kind = |kind| {
        parts
            .iter()
            .position(|part| PartKind::of(part.of.id) == Some(kind))
    };
    let kept = of_kind(PartKind::Helm).or_else(|| of_kind(PartKind::Core));

    let pose = ship.pose;
    let centre = |cell: IVec3| pose.to_world(cell.as_vec3() + 0.5);
    let (mut faults, mut broken) = (Vec::new(), Vec::new());
    let mut off: Vec<(f32, Vec<IVec3>)> = Vec::new();
    let mut lumps: BTreeMap<[i32; 3], (f32, Vec<IVec3>)> = BTreeMap::new();
    let mut plates: BTreeMap<[i32; 3], Vec<IVec3>> = BTreeMap::new();
    let mut spilt = 0.0;
    let mut freed = false;
    for (rank, part) in parts.iter().enumerate() {
        if part.module && part.felt > part.stands * FAULTS_FROM {
            faults.push(part.core);
        }
        if kept == Some(rank) {
            freed = part.felt > part.stands.max(PILOT_HELD);
            continue;
        }
        if part.felt <= part.stands {
            continue;
        }
        if ergol::is_tank(part.of.id) {
            spilt += worth(part.of.id);
        }
        if part.felt <= part.stands * BURSTS_FROM {
            if part.module {
                off.push((part.felt, part.cells.clone()));
            } else {
                let lump = lumps
                    .entry(lump_of(part.core))
                    .or_insert((part.felt, Vec::new()));
                lump.1.push(part.core);
            }
            continue;
        }
        broken.extend(&part.cells);
        crash.lost.push((centre(part.core), part.of.id));
        if part.module {
            let own: HashSet<IVec3> = part.cells.iter().copied().collect();
            for cell in &part.cells {
                let buried = FACES.iter().all(|side| own.contains(&(*cell + *side)));
                if !buried && rng.gen_bool(PLATES) {
                    plates.entry(lump_of(*cell)).or_default().push(*cell);
                }
            }
        }
    }
    off.extend(lumps.into_values());
    // The tanks broken open blow up with their share of the ergol
    let tanks = ergol::tanks(ship) as f32;
    let burnt = if spilt > 0.0 && shock > BLOWS_FROM {
        ship.ergol() * (spilt / tanks.max(1.0)).min(1.0)
    } else {
        0.0
    };
    if burnt > 0.0 {
        let full = (burnt / FULL_BLAST_ERGOL).min(1.0);
        crash.blast = Some(LEAST_BLAST + BLAST_OF_ERGOL * full);
    }
    // What held the part of the pilot comes off it, going on as it went
    let mut rest = Vec::new();
    if let Some(kept) = kept.filter(|_| freed) {
        let mut gone: HashSet<IVec3> = broken.iter().copied().collect();
        gone.extend(off.iter().flat_map(|(_, cells)| cells));
        gone.extend(&parts[kept].cells);
        let left = ship.blocks().map(|(cell, _)| cell);
        rest = joined(left.filter(|cell| !gone.contains(cell)));
    }

    // The biggest come off, as many as the world has room for
    off.extend(rest.iter().map(|cells| (0.0, cells.clone())));
    off.sort_by_key(|(_, cells)| std::cmp::Reverse(cells.len()));
    let room = make_room(chunks, off.len().min(MOST_PIECES), id);
    let cores: HashMap<IVec3, BlockId> = parts.iter().map(|p| (p.core, p.of.id)).collect();
    for (_, cells) in off.drain(off.len().min(room)..) {
        let named = cells
            .iter()
            .filter_map(|cell| Some((centre(*cell), *cores.get(cell)?)));
        crash.lost.extend(named);
        broken.extend(cells);
    }
    let ship = chunks.vehicles_mut().get_mut(id)?;
    modules::set_faults(ship, &faults, true);
    ship.set_ergol(ship.ergol() - burnt);
    if !broken.is_empty() {
        ship.take_out(&broken);
    }
    let (felt, cells): (Vec<f32>, Vec<Vec<IVec3>>) = off.into_iter().unzip();
    let mut pieces: Vec<(f32, Vehicle)> = if cells.is_empty() {
        Vec::new()
    } else {
        felt.into_iter().zip(ship.cut_out(cells)).collect()
    };
    ship.take_refused();
    let (anchor, crossed) = (ship.sky_anchor, ship.crossed);
    if let Some(plate) = BlockId::from_name("hull_plate") {
        let plate = BlockData::new(plate, BlockDirection::Front);
        for cells in plates.into_values().take(room - pieces.len()) {
            let cells = cells.into_iter().map(|cell| (cell, plate));
            let mut piece = Vehicle::from_blocks(cells, pose);
            (piece.sky_anchor, piece.crossed) = (anchor, crossed);
            pieces.push((shock, piece));
        }
    }
    for (felt, mut piece) in pieces {
        if piece.is_empty() {
            continue;
        }
        // what felt nothing goes on as it went, the rest is thrown away from where it hit
        if felt > 0.0 {
            let spread = Vec3::new(
                rng.gen_range(-1.0..1.0),
                rng.gen_range(-1.0..1.0),
                rng.gen_range(-1.0..1.0),
            );
            let away = (piece.centre_of_mass() - at).normalize_or(-velocity.normalize_or_zero());
            let thrown = if crash.blast.is_some() {
                16.0
            } else {
                0.12 * shock
            };
            let light = (6.0 / (piece.mass().mass + 6.0)).powf(0.35);
            let goes_on = 0.12 + 0.6 * (1.0 - (felt / shock).clamp(0.0, 1.0));
            piece.velocity = velocity * goes_on + (away + spread * 0.5) * thrown * light;
            piece.spin = spread * 0.06 * shock;
        }
        let new = super::command::new_id(chunks);
        chunks.vehicles_mut().insert(new, piece);
        crash.pieces.push(new);
    }
    Some(crash)
}

/// Takes out the smallest wrecks of `chunks` so that `wanted` more fit under `MOST_WRECKS`, never
/// `spared` nor one at anchor, and returns how many vehicles may be added.
fn make_room(chunks: &mut ChunkMap, wanted: usize, spared: VehicleId) -> usize {
    let mut wrecks: Vec<(usize, VehicleId)> = chunks
        .vehicles()
        .iter()
        .filter(|(id, vehicle)| *id != spared && !vehicle.anchored && is_wreck(vehicle))
        .map(|(id, vehicle)| (vehicle.len(), id))
        .collect();
    wrecks.sort_unstable();
    let over = (wrecks.len() + wanted).saturating_sub(MOST_WRECKS);
    for (_, id) in wrecks.into_iter().take(over) {
        if let Some(wreck) = chunks.vehicles_mut().get_mut(id) {
            // what it carried is dropped before it goes (`cargo`, `physics::split_vehicles`)
            let cells: Vec<IVec3> = wreck.blocks().map(|(cell, _)| cell).collect();
            wreck.take_out(&cells);
        }
    }
    MAX_VEHICLES
        .saturating_sub(chunks.vehicles().len())
        .min(MOST_PIECES)
}

/// Hurts the players aboard the vehicle that crashed, and puts each on the part that holds it up:
/// the grids of the parts that came off are that of the vehicle. One left with nothing under it
/// goes ashore. Returns those who were aboard.
pub fn shake_crew<'a>(
    chunks: &ChunkMap,
    crash: &Crash,
    players: impl Iterator<Item = &'a mut Player>,
) -> Vec<shared::messages::PlayerId> {
    let mut crew = Vec::new();
    for player in players {
        let Some(deck) = player.deck.filter(|deck| deck.vehicle == crash.vehicle) else {
            continue;
        };
        crew.push(player.id);
        player.hurt(crew_damage(crash.shock), DamageSource::VehicleCrash);
        let under = player.sitting.map_or_else(
            || (deck.position - Vec3::Y * (player.height / 2.0 + 0.3)).floor(),
            |seat| seat.at.as_vec3(),
        );
        let under = under.as_ivec3();
        let holds = |id: &VehicleId| {
            let vehicle = chunks.vehicles().get(*id);
            vehicle.is_some_and(|vehicle| vehicle.block(under).is_some())
        };
        let on = std::iter::once(&crash.vehicle)
            .chain(&crash.pieces)
            .find(|id| holds(id));
        match on {
            Some(&vehicle) => player.deck = Some(aboard::Deck { vehicle, ..deck }),
            None if crash.pieces.is_empty() && crash.lost.is_empty() => {}
            None => aboard::go_ashore(player),
        }
    }
    crew
}
