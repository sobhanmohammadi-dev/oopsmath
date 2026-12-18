//! The moon of the worlds saved before format version 10 was a ball; it is six flat sheets
//! (`shared::world::globe`). The first time such a world is opened, `carry` takes what was built
//! on the ball to the sheet of its side: every block that is not of the ball's ground, with the
//! cells around it (a room dug under a base stays dug), what the chests, the furnaces and the
//! devices hold, the signs and the beds, and the mobs, the items and the players that were there.
//!
//! Blocks near each other make a cluster, which moves as one: turned so that the up of its side
//! of the cube is up, and raised by how much the ball had fallen away there. What stood over the
//! slant between two sides may end a little over the ground, or in it, and what was dug in the
//! bare ground is lost. The ball's own files stay in the folder of the world, which nothing reads
//! any more.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use bevy::prelude::*;
use shared::content::HoldingPlaces;
use shared::players::Player;
use shared::world::container::{joined_level, joined_side};
use shared::world::crystals::Crystal;
use shared::world::power::PowerLine;
use shared::world::zipline::Zipline;
use shared::world::{
    global_block_to_chunk_pos, to_global_pos, to_local_pos, BlockData, BlockDirection, BlockId,
    Chunk, Sheets,
};
use shared::CHUNK_SIZE;

use super::chunk_files::{forget_regions, read_chunk, CHUNKS_DIR};
use super::container_files::{insert_with_contents, read_chunk_contents, ChunkContents};
use super::data::ServerWorldMap;
use super::format::write_atomically;
use super::save::player_file;
use crate::solo::WorldGenerator;

/// The first format version whose worlds have the sheets.
pub const SHEETS_VERSION: u32 = 10;
/// How far over the ball what was built is looked for, and how far from its middle whoever is
/// there is carried.
const OVER: f32 = 64.0;
/// The cells within this of a built block are carried with it.
const AROUND: i32 = 3;
/// Two built blocks in boxes of this side that touch are of one cluster.
const BOX: i32 = 8;

/// The ball a planet of sheets was.
#[derive(Debug, Clone)]
pub struct OldBall {
    pub sheets: Sheets,
    pub centre: IVec3,
    pub radius: f32,
    /// The blocks of its ground.
    pub made_of: Vec<BlockId>,
}

/// Where a cluster goes: from its side of the ball to the sheet of that side.
#[derive(Debug, Clone, Copy)]
struct Move {
    centre: IVec3,
    up: IVec3,
    right: IVec3,
    back: IVec3,
    /// Where the cell at the centre of the ball would go.
    to: IVec3,
}

impl Move {
    /// That of what is around `at`, from the centre of the ball.
    fn of(ball: &OldBall, at: Vec3) -> Self {
        let face = (0..6)
            .max_by(|a, b| {
                let along = |face: &usize| Sheets::frame(*face).0.as_vec3().dot(at);
                along(a).total_cmp(&along(b))
            })
            .unwrap_or(0);
        let (up, right, back) = Sheets::frame(face);
        let aside = at.reject_from(up.as_vec3()).length_squared();
        // how high the ball was over that column
        let height = (ball.radius * ball.radius - aside).max(0.0).sqrt();
        let middle = ball.sheets.centre(face);
        Self {
            centre: ball.centre,
            up,
            right,
            back,
            to: IVec3::new(middle.x, ball.sheets.sea - height.round() as i32, middle.y),
        }
    }

    fn step(&self, step: IVec3) -> IVec3 {
        IVec3::new(step.dot(self.right), step.dot(self.up), step.dot(self.back))
    }

    fn cell(&self, cell: IVec3) -> IVec3 {
        self.to + self.step(cell - self.centre)
    }

    fn point(&self, point: Vec3) -> Vec3 {
        let from = point - (self.centre.as_vec3() + 0.5);
        let turned = Vec3::new(
            from.dot(self.right.as_vec3()),
            from.dot(self.up.as_vec3()),
            from.dot(self.back.as_vec3()),
        );
        self.to.as_vec3() + 0.5 + turned
    }

    fn rotation(&self) -> Quat {
        let axes = [self.right, self.up, self.back].map(|axis| axis.as_vec3());
        Quat::from_mat3(&Mat3::from_cols_array_2d(&axes.map(|axis| axis.to_array())).transpose())
    }

    /// `block` as it stands on the sheet. One that faced along the new up keeps its direction.
    fn block(&self, block: BlockData) -> BlockData {
        if let Some(crystal) = Crystal::of_block(IVec3::ZERO, &block) {
            let pull = shared::gravity::Gravity::from_pull(self.step(crystal.pull.pull()));
            return pull.map_or(block, |pull| Crystal::block(pull, crystal.lit));
        }
        let mut moved = block;
        if let Some(direction) = BlockDirection::toward(self.step(block.direction.offset())) {
            moved.direction = direction;
        }
        if let Some(step) = joined_side(&block) {
            // 0, a chest alone, when the other is over or under it now
            moved.level = joined_level(self.step(step));
        }
        // a torch hangs on what held it, whichever side that is now
        if let Some(held) = block.support(IVec3::ZERO).map(|support| self.step(support)) {
            (moved.id, moved.direction) = match BlockDirection::toward(held) {
                Some(direction) => (BlockId::WallTorch, direction),
                None => (BlockId::Torch, moved.direction),
            };
        }
        moved
    }
}

/// What was built on a ball, and where each cluster of it goes.
struct Builds {
    ball: OldBall,
    /// The cells carried, each with the number of its cluster.
    cells: HashMap<IVec3, usize>,
    moves: Vec<Move>,
}

impl Builds {
    /// Those of the chunks `read` gives.
    fn find(ball: &OldBall, read: &dyn Fn(IVec3) -> Option<Chunk>) -> Self {
        let reach = (ball.radius + OVER) as i32;
        let [low, high] =
            [-reach, reach].map(|by| global_block_to_chunk_pos(&(ball.centre + IVec3::splat(by))));
        let natural: HashSet<BlockId> = ball.made_of.iter().copied().collect();
        let mut boxes: HashMap<IVec3, Vec<IVec3>> = HashMap::new();
        for chunk_pos in cells_of(low, high) {
            let Some(chunk) = read(chunk_pos) else {
                continue;
            };
            let built = |block: &BlockData| !natural.contains(&block.id);
            if !chunk.may_hold(|block| block.is_some_and(built)) {
                continue;
            }
            for (local, _) in chunk.iter().filter(|(_, block)| built(block)) {
                let cell = to_global_pos(&chunk_pos, &local);
                let place = cell.div_euclid(IVec3::splat(BOX));
                boxes.entry(place).or_default().push(cell);
            }
        }
        let mut builds = Self {
            ball: ball.clone(),
            cells: HashMap::new(),
            moves: Vec::new(),
        };
        while let Some(&first) = boxes.keys().min_by_key(|place| place.to_array()) {
            let mut cluster = Vec::new();
            let mut next = vec![first];
            while let Some(place) = next.pop() {
                let Some(cells) = boxes.remove(&place) else {
                    continue;
                };
                cluster.extend(cells);
                next.extend(cells_of(place - IVec3::ONE, place + IVec3::ONE));
            }
            builds.add(cluster);
        }
        builds
    }

    fn add(&mut self, cluster: Vec<IVec3>) {
        let sum: Vec3 = cluster
            .iter()
            .map(|cell| (cell - self.ball.centre).as_vec3())
            .sum();
        self.moves
            .push(Move::of(&self.ball, sum / cluster.len() as f32));
        // the cells around, an axis after the other
        let mut around: HashSet<IVec3> = cluster.into_iter().collect();
        for axis in IVec3::AXES {
            around = around
                .iter()
                .flat_map(|cell| (-AROUND..=AROUND).map(move |by| cell + axis * by))
                .collect();
        }
        let number = self.moves.len() - 1;
        for cell in around {
            self.cells.entry(cell).or_insert(number);
        }
    }

    fn cell(&self, cell: IVec3) -> Option<IVec3> {
        Some(self.moves[*self.cells.get(&cell)?].cell(cell))
    }

    /// Where who was at `at` goes, its feet there, if it was on the ball: with the build it was
    /// in, else on the ground, which `ground` tells the height of.
    fn point(&self, at: Vec3, ground: &mut dyn FnMut(i32, i32) -> i32) -> Option<Vec3> {
        let out = at - (self.ball.centre.as_vec3() + 0.5);
        if out.length() > self.ball.radius + OVER {
            return None;
        }
        if let Some(number) = self.cells.get(&at.floor().as_ivec3()) {
            return Some(self.moves[*number].point(at));
        }
        let to = Move::of(&self.ball, out).point(at);
        let top = ground(to.x.floor() as i32, to.z.floor() as i32);
        Some(to.with_y(to.y.max(top as f32 + 2.0)))
    }

    /// Where the ship whose middle was at `at` goes, and how it turns, if it was on the ball.
    fn ship(&self, at: Vec3, ground: &mut dyn FnMut(i32, i32) -> i32) -> Option<(Vec3, Quat)> {
        let to = self.point(at, ground)?;
        let out = at - (self.ball.centre.as_vec3() + 0.5);
        Some((to, Move::of(&self.ball, out).rotation()))
    }

    /// The chunks of the sheets as `generate` makes them, with the builds in them, and what the
    /// blocks carried hold.
    fn lay(
        &self,
        read: &dyn Fn(IVec3) -> Option<Chunk>,
        contents: &dyn Fn(IVec3) -> ChunkContents,
        generate: &dyn Fn(IVec3) -> Chunk,
    ) -> HashMap<IVec3, (Chunk, ChunkContents)> {
        let mut from: HashMap<IVec3, Vec<IVec3>> = HashMap::new();
        for cell in self.cells.keys() {
            let chunk = global_block_to_chunk_pos(cell);
            from.entry(chunk).or_default().push(*cell);
        }
        let mut laid: HashMap<IVec3, (Chunk, ChunkContents)> = HashMap::new();
        for (chunk_pos, cells) in from {
            // a chunk never seen is bare ground
            let Some(chunk) = read(chunk_pos) else {
                continue;
            };
            for cell in cells {
                let number = self.cells[&cell];
                let to = self.moves[number].cell(cell);
                if !self.ball.sheets.holds(to.as_vec3()) {
                    continue;
                }
                let block = chunk.get(to_local_pos(&cell)).copied();
                let (there, _) = laid
                    .entry(global_block_to_chunk_pos(&to))
                    .or_insert_with_key(|pos| (generate(*pos), ChunkContents::default()));
                match block {
                    Some(block) => there.set(to_local_pos(&to), self.moves[number].block(block)),
                    None => {
                        there.remove(to_local_pos(&to));
                    }
                }
            }
            let held = contents(chunk_pos);
            let mut put = |local: IVec3, give: &mut dyn FnMut(&mut ChunkContents, IVec3)| {
                let to = self.cell(to_global_pos(&chunk_pos, &local));
                let there =
                    to.and_then(|to| Some((laid.get_mut(&global_block_to_chunk_pos(&to))?, to)));
                if let Some(((_, contents), to)) = there {
                    give(contents, to_local_pos(&to));
                }
            };
            for (local, chest) in held.chests {
                put(local, &mut |there, at| {
                    there.chests.push((at, chest.clone()))
                });
            }
            for (local, furnace) in held.furnaces {
                put(local, &mut |there, at| {
                    there.furnaces.push((at, furnace.clone()))
                });
            }
            for (local, cell) in held.power {
                put(local, &mut |there, at| there.power.push((at, cell)));
            }
        }
        laid
    }
}

/// The cells of the box `low..=high`.
fn cells_of(low: IVec3, high: IVec3) -> impl Iterator<Item = IVec3> {
    (low.x..=high.x).flat_map(move |x| {
        (low.y..=high.y).flat_map(move |y| (low.z..=high.z).map(move |z| IVec3::new(x, y, z)))
    })
}

/// Carries what was on `ball` in the world of the folder `world_dir`, saved before
/// `SHEETS_VERSION`, to its sheets. The next save writes it. Interrupted before, it is done again
/// when the world is next opened.
pub fn carry(
    world_map: &mut ServerWorldMap,
    ball: &OldBall,
    generator: &WorldGenerator,
    world_dir: &Path,
) {
    let chunks_dir = world_dir.join(CHUNKS_DIR);
    // whoever flew where the sheets are now left the air that was there
    let half = IVec3::new(ball.sheets.pitch * 3 / 2, 0, ball.sheets.pitch * 3 / 2);
    let middle = IVec3::new(ball.sheets.middle.x, 0, ball.sheets.middle.y);
    let low = (middle - half).with_y(ball.sheets.bottom);
    let high = (middle + half).with_y(ball.sheets.top - 1);
    if let Err(err) = forget_regions(
        &chunks_dir,
        global_block_to_chunk_pos(&low),
        global_block_to_chunk_pos(&high),
    ) {
        error!("Could not clear the sky of {}: {err}", chunks_dir.display());
    }

    let numbers = world_map.numbers.clone();
    let read = |pos: IVec3| read_chunk(&chunks_dir, pos).map(|chunk| numbers.blocks.read(chunk));
    let contents = |pos: IVec3| numbers.read_contents(read_chunk_contents(world_dir, pos));
    let builds = Builds::find(ball, &read);
    let laid = builds.lay(&read, &contents, &|pos| generator.generate_chunk(pos));
    info!(
        "The moon has its six sheets: {} builds carried there, in {} chunks",
        builds.moves.len(),
        laid.len()
    );
    for (pos, (chunk, contents)) in laid {
        insert_with_contents(&mut world_map.chunks, pos, chunk, contents);
        world_map.dirty_chunks.insert(pos);
    }

    let there = |cell: IVec3| builds.cell(cell).unwrap_or(cell);
    let cables = world_map.chunks.ziplines().iter();
    let cables = cables.map(|line| Zipline::new(there(line.a), there(line.b)));
    let cables = cables.collect();
    world_map.chunks.ziplines_mut().replace(cables);
    let lines = world_map.chunks.power_lines().iter();
    let lines = lines.map(|line| PowerLine::new(there(line.a), there(line.b)));
    let lines = lines.collect();
    world_map.chunks.power_lines_mut().replace(lines);

    let mut made: HashMap<IVec3, Chunk> = HashMap::new();
    let mut ground = |x: i32, z: i32| {
        let solid = |y: &i32| {
            let cell = IVec3::new(x, *y, z);
            let pos = global_block_to_chunk_pos(&cell);
            if let Some(chunk) = world_map.chunks.chunk(pos) {
                return chunk.get(to_local_pos(&cell)).is_some();
            }
            let chunk = made
                .entry(pos)
                .or_insert_with(|| generator.generate_chunk(pos));
            chunk.get(to_local_pos(&cell)).is_some()
        };
        let sheets = &ball.sheets;
        let mut heights = (sheets.bottom..sheets.sea + 4 * CHUNK_SIZE).rev();
        heights.find(solid).unwrap_or(sheets.sea)
    };
    let mut ships = Vec::new();
    for (id, ship) in world_map.chunks.vehicles().iter() {
        let middle = ship.pose.to_world(ship.centre_of_mass());
        let Some((at, turn)) = builds.ship(middle, &mut ground) else {
            continue;
        };
        let reach = ship.bounds().map_or(0.0, |(low, high)| {
            (high - low + IVec3::ONE).as_vec3().length() / 2.0
        });
        ships.push((id, at + Vec3::Y * reach - middle, middle, turn));
    }
    for mob in world_map.mobs.values_mut() {
        if let Some(at) = builds.point(mob.position, &mut ground) {
            mob.position = at;
            mob.velocity = Vec3::ZERO;
        }
    }
    let mut items = world_map.dropped_items.to_saved();
    for item in &mut items {
        if let Some(at) = builds.point(item.position, &mut ground) {
            item.position = at;
            item.velocity = Vec3::ZERO;
        }
    }
    world_map.dropped_items = super::dropped_items::DroppedItems::from_saved(items);
    carry_players(&world_dir.join("players"), &mut |at| {
        builds.point(at, &mut ground)
    });

    let places = &mut world_map.places;
    for cell in places.bedrolls.values_mut() {
        *cell = there(*cell);
    }
    for point in places.points.values_mut() {
        if let Some(at) = builds.point(Vec3::from_array(*point), &mut ground) {
            *point = at.to_array();
        }
    }
    fn moved<T>(places: &mut HashMap<IVec3, T>, there: impl Fn(IVec3) -> IVec3) {
        *places = places.drain().map(|(cell, v)| (there(cell), v)).collect();
    }
    moved(&mut places.signs, there);
    moved(&mut places.frames, there);
    moved(&mut places.displays, there);
    moved(&mut places.banners, there);
    for (id, by, middle, turn) in ships {
        if let Some(ship) = world_map.chunks.vehicles_mut().get_mut(id) {
            let pose = &mut ship.pose;
            pose.translation = middle + by + turn * (pose.translation - middle);
            pose.rotation = (turn * pose.rotation).normalize();
            (ship.velocity, ship.spin) = (Vec3::ZERO, Vec3::ZERO);
        }
    }
}

/// Puts the players of the files of `players_dir` where `there` says, those it knows.
fn carry_players(players_dir: &Path, there: &mut dyn FnMut(Vec3) -> Option<Vec3>) {
    let Ok(entries) = std::fs::read_dir(players_dir) else {
        return;
    };
    // a block or an item of content that is gone holds its place
    let _holding = HoldingPlaces::begin();
    for path in entries.flatten().map(|entry| entry.path()) {
        if path.extension().is_none_or(|extension| extension != "ron") {
            continue;
        }
        let saved = std::fs::read_to_string(&path).ok();
        let saved = saved.and_then(|text| ron::de::from_str::<Player>(&text).ok());
        // one that cannot be read is told about when its player joins
        let Some(mut player) = saved else {
            continue;
        };
        let Some(at) = there(player.position) else {
            continue;
        };
        player.position = at;
        player.velocity = Vec3::ZERO;
        let written = player_file(&player)
            .map_err(|err| err.to_string())
            .and_then(|text| {
                write_atomically(&path, text.as_bytes()).map_err(|err| err.to_string())
            });
        if let Err(err) = written {
            error!("Could not bring {} to the new moon: {err}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::{Container, ItemId, ItemStack};

    const BUILT: BlockId = BlockId::OakPlanks;

    fn ball() -> OldBall {
        OldBall {
            sheets: Sheets {
                side: 320,
                pitch: 576,
                middle: bevy::math::IVec2::ZERO,
                sea: 2688,
                bottom: 2560,
                top: 2912,
                corner: 5.0,
            },
            centre: IVec3::new(258, 4200, -757),
            radius: 96.0,
            made_of: vec![BlockId::Stone],
        }
    }

    /// The bugs caught: a base of a side of the old moon laid on its side, sunk or split, its
    /// chest empty, its cellar filled, or its sleeper left out of it.
    #[test]
    fn a_base_of_any_side_of_the_ball_stands_on_its_sheet_with_what_it_holds() {
        let ball = ball();
        for face in 0..6 {
            let (up, right, back) = Sheets::frame(face);
            // aside of the middle, where the ball has fallen away a little
            let cell =
                |x: i32, y: i32, z: i32| ball.centre + up * (91 + y) + right * (30 + x) + back * z;
            let mut chunks: HashMap<IVec3, Chunk> = HashMap::new();
            let mut put = |at: IVec3, id: BlockId| {
                let chunk = chunks.entry(global_block_to_chunk_pos(&at)).or_default();
                chunk.set(to_local_pos(&at), BlockData::new(id, BlockDirection::Front));
            };
            // a floor, a post of three and a chest on it, over dug ground
            for x in 0..5 {
                for z in 0..5 {
                    put(cell(x, 0, z), BUILT);
                    put(cell(x, -2, z), BlockId::Stone);
                }
            }
            (1..4).for_each(|y| put(cell(0, y, 0), BUILT));
            let chest = cell(3, 1, 3);
            put(chest, BlockId::Chest);
            let mut held = Container::default();
            held.slots[4] = Some(ItemStack {
                item_id: ItemId::Stone,
                nb: 7,
                ..Default::default()
            });

            let read = |pos: IVec3| chunks.get(&pos).cloned();
            let contents = |pos: IVec3| {
                let mut contents = ChunkContents::default();
                if pos == global_block_to_chunk_pos(&chest) {
                    contents.chests.push((to_local_pos(&chest), held.clone()));
                }
                contents
            };
            let rock = |pos: IVec3| {
                let mut chunk = Chunk::new();
                for local in cells_of(IVec3::ZERO, IVec3::splat(CHUNK_SIZE - 1)) {
                    if to_global_pos(&pos, &local).y < ball.sheets.sea {
                        let stone = BlockData::new(BlockId::Stone, BlockDirection::Front);
                        chunk.set(local, stone);
                    }
                }
                chunk
            };
            let builds = Builds::find(&ball, &read);
            assert_eq!(builds.moves.len(), 1, "face {face}");
            let laid = builds.lay(&read, &contents, &rock);
            let there = |at: IVec3| {
                let (chunk, _) = &laid[&global_block_to_chunk_pos(&at)];
                chunk.get(to_local_pos(&at)).map(|block| block.id)
            };
            let floor = builds.cell(cell(0, 0, 0)).unwrap();
            assert_eq!(ball.sheets.face_of(floor.x as f32, floor.z as f32), face);
            assert!(
                (floor.y - ball.sheets.sea).abs() <= 2,
                "face {face}: {floor}"
            );
            assert_eq!(there(floor + IVec3::new(4, 0, 4)), Some(BUILT));
            assert_eq!(there(floor + IVec3::Y * 3), Some(BUILT));
            // the cellar stays dug
            assert_eq!(there(floor - IVec3::Y), None);
            let moved = floor + IVec3::new(3, 1, 3);
            assert_eq!(there(moved), Some(BlockId::Chest));
            let (_, contents) = &laid[&global_block_to_chunk_pos(&moved)];
            assert_eq!(contents.chests, vec![(to_local_pos(&moved), held.clone())]);

            let sleeper = cell(1, 1, 1).as_vec3() + 0.5;
            let mut ground = |_: i32, _: i32| ball.sheets.sea;
            let to = builds.point(sleeper, &mut ground).unwrap();
            let floor = floor.as_vec3() + 0.5;
            assert!(to.distance(floor + Vec3::ONE) < 1e-2, "face {face}: {to}");
            assert_eq!(builds.point(Vec3::ZERO, &mut ground), None);
            let turn = builds.moves[0].rotation();
            assert!((turn * up.as_vec3()).distance(Vec3::Y) < 1e-5);
            assert!((turn * right.as_vec3()).distance(Vec3::X) < 1e-5);
        }
    }
}
