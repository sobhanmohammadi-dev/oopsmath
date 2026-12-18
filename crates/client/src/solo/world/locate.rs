//! `/locate biome <biome>`, `/locate village` and `/locate <dungeon>` (`DungeonKind`): the nearest
//! column of a biome, village or dungeon to a player. The search runs on the generation pool, since a biome far away takes
//! longer than a tick to find, and its answer is sent once it is done.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use bevy_renet::renet::ClientId;
use bevy_renet::RenetServer;
use shared::messages::{ChatLink, FullChatMessage, LangText, ServerToClientMessage};
use shared::utils::unix_time_ms;
use shared::world::{BiomeId, Sheets, SkyWell, TerrainNoises};

use super::arrival::Arrivals;
use super::generation::caverns::CaveBiome;
use super::generation::dungeon::{self, DungeonKind};
use super::generation::ocean;
use super::generation::{village, WorldGenerator};
use super::pool::generation_pool;
use crate::solo::agent::AgentBridge;
use crate::solo::init::ServerLobby;
use crate::solo::network::commands::SERVER_AUTHOR;
use crate::solo::network::extensions::SendGameMessageExtension;

/// The farthest a great structure is searched (`DungeonKind::GREAT`): they are rare.
pub const GREAT_RADIUS: i32 = 4096;

/// The farthest a biome is searched, in blocks along each axis.
pub const LOCATE_RADIUS: i32 = 4096;

/// The farthest a dungeon is searched: a region of theirs costs more to read than one of the
/// villages, and dungeons are commoner.
pub const DUNGEON_RADIUS: i32 = 2048;

/// The columns read, one every this many blocks along each axis: narrower than any biome but
/// the thinnest borders, which the search may step over.
const LOCATE_STEP: i32 = 32;

/// The land around a place, the sheets of a round world unfolded over their edges: the searches
/// walk it as flat land and answer with the one place of what they find.
#[derive(Clone, Copy)]
struct Around<'a> {
    land: Option<&'a Sheets>,
    from: IVec2,
}

impl<'a> Around<'a> {
    fn new(terrain: &'a TerrainNoises, from: IVec2) -> Self {
        Self {
            land: terrain.land(),
            from,
        }
    }

    fn middle(column: IVec2) -> Vec3 {
        Vec3::new(column.x as f32 + 0.5, 0.0, column.y as f32 + 0.5)
    }

    /// The one place of the column `at`, which may be past an edge.
    fn place(&self, at: IVec2) -> IVec2 {
        let middle = Self::middle(at);
        self.land
            .and_then(|land| land.seam_seen_from(Self::middle(self.from), middle.x, middle.z))
            .map_or(at, |seam| seam.cell(at.extend(0).xzy()).xz())
    }

    /// The way to the cell `place` from the column searched from.
    fn way(&self, place: IVec3) -> IVec3 {
        let beside = self
            .land
            .and_then(|land| land.unfolding(Self::middle(self.from), Self::middle(place.xz())))
            .map_or(place, |seam| seam.cell(place));
        beside - self.from.extend(0).xzy()
    }

    fn distance_squared(&self, place: IVec3) -> i64 {
        self.way(place).xz().as_i64vec2().length_squared()
    }

    /// How far `place` is, across, in whole blocks.
    fn distance(&self, place: IVec3) -> f32 {
        self.way(place).xz().as_vec2().length().round()
    }

    /// The regions of side `side` that the square `region`, seen from here, lies in: itself but
    /// past an edge, where they may be cut otherwise.
    fn regions(&self, region: IVec2, side: i32) -> Vec<IVec2> {
        if self.land.is_none() {
            return vec![region];
        }
        let low = region * side;
        let mut regions: Vec<IVec2> = [(0, 0), (1, 0), (0, 1), (1, 1)]
            .map(|(x, z)| {
                let corner = low + IVec2::new(x, z) * (side - 1);
                self.place(corner).div_euclid(IVec2::splat(side))
            })
            .into();
        regions.sort_by_key(|region| region.to_array());
        regions.dedup();
        regions
    }
}

/// What a search answers: what the player reads, and where the link of the answer takes them.
#[derive(Debug, Clone, PartialEq)]
struct Answer {
    content: String,
    arrival: Option<IVec3>,
}

impl From<String> for Answer {
    fn from(content: String) -> Self {
        Self {
            content,
            arrival: None,
        }
    }
}

/// The searches under way, whose answers come back with the player who asked.
#[derive(Resource)]
pub struct Locator {
    sender: Sender<(ClientId, Answer)>,
    receiver: Mutex<Receiver<(ClientId, Answer)>>,
}

impl Default for Locator {
    fn default() -> Self {
        let (sender, receiver) = channel();
        Self {
            sender,
            receiver: Mutex::new(receiver),
        }
    }
}

impl Locator {
    /// Runs `search` on the generation pool for the player `client`, in the world of `generator`
    /// seen from `from`. Returns the answer to give at once: nothing while the search runs.
    fn search(
        &self,
        client: ClientId,
        generator: Arc<WorldGenerator>,
        from: Vec3,
        search: impl FnOnce(&WorldGenerator, Around) -> Answer + Send + 'static,
    ) -> String {
        let sender = self.sender.clone();
        let from = from.floor().as_ivec3().xz();
        generation_pool()
            .spawn(async move {
                let answer = search(&generator, Around::new(generator.terrain(), from));
                // the server may have stopped meanwhile
                let _ = sender.send((client, answer));
            })
            .detach();
        String::new()
    }

    /// Searches the nearest column of the biome `key` to `from`, in the world of `generator`,
    /// for the player `client`. Returns the answer to give at once: an error, or nothing while
    /// the search runs.
    pub fn start(
        &self,
        client: ClientId,
        generator: Arc<WorldGenerator>,
        key: &str,
        from: Vec3,
    ) -> String {
        let Some(biome) = generator.terrain().biomes().id(key) else {
            return format!("Unknown biome: {key}");
        };
        self.search(client, generator, from, move |generator, around| {
            let terrain = generator.terrain();
            let name = &terrain.biomes().get(biome).name;
            let Some(at) = nearest_biome(terrain, biome, around.from, LOCATE_RADIUS) else {
                return format!("No {name} within {LOCATE_RADIUS} blocks").into();
            };
            let distance = around.distance(at.extend(0).xzy());
            Answer {
                content: format!(
                    "The nearest {name} is at {} {}, {distance} blocks away",
                    at.x, at.y
                ),
                arrival: Arrivals::new(generator).on_the_surface(at, Some(biome)),
            }
        })
    }

    /// Searches the nearest village to `from`, in the world of `generator`, which has villages
    /// if `villages`, for the player `client`, as [`Locator::start`] does.
    pub fn start_village(
        &self,
        client: ClientId,
        (generator, villages): (Arc<WorldGenerator>, bool),
        from: Vec3,
    ) -> String {
        if !villages {
            return "This world has no villages".to_string();
        }
        self.search(client, generator, from, |generator, around| {
            let (seed, terrain) = (generator.seed(), generator.terrain());
            let Some(at) = nearest_village(seed, terrain, around.from, LOCATE_RADIUS) else {
                return format!("No village within {LOCATE_RADIUS} blocks").into();
            };
            let distance = around.distance(at.extend(0).xzy());
            Answer {
                content: format!(
                    "The nearest village is at {} {}, {distance} blocks away",
                    at.x, at.y
                ),
                arrival: Arrivals::new(generator).on_the_surface(at, None),
            }
        })
    }

    /// Searches the nearest wreck to `from`, as [`Locator::start_village`] does: its chest.
    pub fn start_wreck(
        &self,
        client: ClientId,
        generator: Arc<WorldGenerator>,
        from: Vec3,
    ) -> String {
        self.search(client, generator, from, |generator, around| {
            let chest_of = |region| generator.wreck(region).map(|wreck| wreck.chest);
            match nearest_of(around, ocean::WRECK_REGION, DUNGEON_RADIUS, chest_of) {
                Some(at) => Answer {
                    content: nearest_answer("shipwreck", at, around.distance(at)),
                    arrival: Arrivals::new(generator).beside(at, true),
                },
                None => format!("No shipwreck within {DUNGEON_RADIUS} blocks").into(),
            }
        })
    }

    /// Searches the nearest gallery of the biome of the deep caves `biome` to `from`, in the
    /// world of `generator`, which has them if `deep`, as [`Locator::start_village`] does.
    pub fn start_cave(
        &self,
        client: ClientId,
        (generator, deep): (Arc<WorldGenerator>, bool),
        biome: CaveBiome,
        from: Vec3,
    ) -> String {
        let name = biome.name();
        if !deep {
            return format!("No {name} within {DUNGEON_RADIUS} blocks");
        }
        self.search(client, generator, from, move |generator, around| {
            let caverns = generator.caverns();
            let mut places = caverns
                .nearest(biome, around.from, DUNGEON_RADIUS, |at| around.place(at))
                .peekable();
            // its rock, when no gallery is found in it
            let Some(&rock) = places.peek() else {
                return format!("No {name} within {DUNGEON_RADIUS} blocks").into();
            };
            let arrival = Arrivals::new(generator).in_a_cave(biome, places);
            let at = arrival.unwrap_or(rock);
            Answer {
                content: nearest_answer(name, at, around.distance(at)),
                arrival,
            }
        })
    }

    /// Searches the nearest dungeon of `kind` to `from`, as [`Locator::start_village`] does.
    pub fn start_dungeon(
        &self,
        client: ClientId,
        generator: Arc<WorldGenerator>,
        kind: DungeonKind,
        from: Vec3,
    ) -> String {
        let name = kind.spoken();
        if !generator.has_dungeons() {
            return format!("This world has no {name}");
        }
        let radius = if kind.is_great() {
            GREAT_RADIUS
        } else {
            DUNGEON_RADIUS
        };
        self.search(client, generator, from, move |generator, around| {
            let door_of = |region| generator.dungeon_site(kind, region).map(|site| site.door);
            match nearest_of(around, dungeon::REGION, radius, door_of) {
                Some(at) => Answer {
                    content: nearest_answer(&name, at, around.distance(at)),
                    arrival: Arrivals::new(generator)
                        .beside(at + IVec3::Y, kind == DungeonKind::SunkenCity),
                },
                None => format!("No {name} within {radius} blocks").into(),
            }
        })
    }

    /// Answers the player `client`, at `from`, that the mod of the place `place` found it at
    /// `at`, as [`Locator::start`] does. `wells` are those of the worldgen mods.
    pub fn start_mod_place(
        &self,
        client: ClientId,
        (generator, wells): (Arc<WorldGenerator>, Vec<SkyWell>),
        place: &str,
        at: IVec3,
        from: Vec3,
    ) -> String {
        let distance = (at.xz() - from.floor().as_ivec3().xz()).as_vec2().length();
        let content = nearest_answer(place, at, distance.round());
        self.search(client, generator, from, move |generator, _| Answer {
            content,
            arrival: Some(Arrivals::new(generator).at_a_place_of_a_mod(at, &wells)),
        })
    }

    /// Searches the nearest common dungeon to `from` in the world of `generator`, and tells the
    /// player `client` its direction and its distance, as a cartographer sells them; and the
    /// nearest great structure within `DUNGEON_RADIUS`, which the cartographer has heard of.
    pub fn start_directions(&self, client: ClientId, generator: Arc<WorldGenerator>, from: Vec3) {
        let sender = self.sender.clone();
        let from = from.floor().as_ivec3();
        generation_pool()
            .spawn(async move {
                let around = Around::new(generator.terrain(), from.xz());
                let way = |at: IVec3| around.way(at) - IVec3::Y * from.y;
                let mut nearest: Option<(DungeonKind, IVec3)> = None;
                let mut radius = DUNGEON_RADIUS;
                for kind in DungeonKind::COMMON {
                    let door_of =
                        |region| generator.dungeon_site(kind, region).map(|site| site.door);
                    let found = nearest_of(around, dungeon::REGION, radius, door_of);
                    let Some(at) = found else {
                        continue;
                    };
                    let nearer = |best| around.distance_squared(at) < around.distance_squared(best);
                    if nearest.is_none_or(|(_, best)| nearer(best)) {
                        nearest = Some((kind, at));
                        // The next kinds are not searched farther
                        radius = way(at).xz().as_vec2().length().ceil() as i32;
                    }
                }
                let mut answer = match nearest {
                    Some((kind, at)) => directions(kind, way(at)),
                    None => "The cartographer knows of no dungeon around here".to_string(),
                };
                if let Some((kind, at)) = nearest_great(&generator, around, DUNGEON_RADIUS) {
                    answer.push_str(&rumour(kind, way(at)));
                }
                let _ = sender.send((client, answer.into()));
            })
            .detach();
    }

    /// The answers of the searches done since the last call.
    fn finished(&self) -> Vec<(ClientId, Answer)> {
        let receiver = self.receiver.lock().unwrap_or_else(|err| err.into_inner());
        receiver.try_iter().collect()
    }
}

/// The answer that the nearest `name` is at `at`, `distance` blocks away.
fn nearest_answer(name: &str, at: IVec3, distance: f32) -> String {
    format!(
        "The nearest {name} is at {} {} {}, {distance} blocks away",
        at.x, at.y, at.z
    )
}

/// The column of `biome` nearest to `from`, within about `radius` blocks of it along each axis,
/// among those of a grid of `LOCATE_STEP` blocks: its columns are corners of the cells the
/// climate is computed on, which are the fastest to read. The squares of the grid around
/// `from` are read outward, over the edges of a round world; once a column is found, those of the squares that may still hold a
/// nearer one are read too.
pub fn nearest_biome(
    terrain: &TerrainNoises,
    biome: BiomeId,
    from: IVec2,
    radius: i32,
) -> Option<IVec2> {
    let centre = from.div_euclid(IVec2::splat(LOCATE_STEP)) * LOCATE_STEP;
    let around = Around::new(terrain, from);
    let mut nearest: Option<(i64, IVec2)> = None;
    for ring in 0..=radius / LOCATE_STEP {
        // the nearest a column of this square may be to `from`, which is in the cell of `centre`
        let reach = i64::from((ring - 1).max(0) * LOCATE_STEP);
        if nearest.is_some_and(|(distance, _)| reach * reach > distance) {
            break;
        }
        for (dx, dz) in square(ring) {
            let at = centre + IVec2::new(dx, dz) * LOCATE_STEP;
            let place = around.place(at);
            if terrain.column_shape(place.x, place.y).biome != biome {
                continue;
            }
            let offset = (at - from).as_i64vec2();
            let distance = offset.length_squared();
            if nearest.is_none_or(|(best, _)| distance < best) {
                nearest = Some((distance, place));
            }
        }
    }
    nearest.map(|(_, at)| at)
}

/// The centre of the village nearest to `from`, among those of the regions within about
/// `radius` blocks of it along each axis.
pub fn nearest_village(
    seed: u32,
    terrain: &TerrainNoises,
    from: IVec2,
    radius: i32,
) -> Option<IVec2> {
    let centre_of =
        |region| village::site(seed, terrain, region).map(|site| site.centre.extend(0).xzy());
    let around = Around::new(terrain, from);
    nearest_of(around, village::REGION, radius, centre_of).map(|at| at.xz())
}

/// The place nearest to the middle of `around`, within about `radius` blocks along each axis, of
/// those `place_of` gives for the regions of side `side` around its own.
fn nearest_of(
    around: Around,
    side: i32,
    radius: i32,
    place_of: impl Fn(IVec2) -> Option<IVec3>,
) -> Option<IVec3> {
    let region = around.from.div_euclid(IVec2::splat(side));
    let mut nearest: Option<(i64, IVec3)> = None;
    for ring in 0..=radius / side + 1 {
        // the nearest a place of this square of regions may be to `from`
        let reach = i64::from((ring - 1).max(0) * side);
        if nearest.is_some_and(|(distance, _)| reach * reach > distance) {
            break;
        }
        let regions = square(ring)
            .into_iter()
            .flat_map(|(dx, dz)| around.regions(region + IVec2::new(dx, dz), side));
        for place in regions.filter_map(&place_of) {
            let offset = around.way(place).xz();
            let distance = offset.as_i64vec2().length_squared();
            let within = offset.abs().max_element() <= radius;
            if within && nearest.is_none_or(|(best, _)| distance < best) {
                nearest = Some((distance, place));
            }
        }
    }
    nearest.map(|(_, at)| at)
}

/// The nearest great structure to the middle of `around` within `radius`, of any kind, and its door.
fn nearest_great(
    generator: &WorldGenerator,
    around: Around,
    radius: i32,
) -> Option<(DungeonKind, IVec3)> {
    DungeonKind::GREAT
        .into_iter()
        .filter_map(|kind| {
            let door_of = |region| generator.dungeon_site(kind, region).map(|site| site.door);
            nearest_of(around, dungeon::REGION, radius, door_of).map(|at| (kind, at))
        })
        .min_by_key(|(_, at)| around.distance_squared(*at))
}

/// The point of the compass toward `offset`. North is -Z.
fn point_of(offset: IVec3) -> &'static str {
    const POINTS: [&str; 8] = [
        "north",
        "north-east",
        "east",
        "south-east",
        "south",
        "south-west",
        "west",
        "north-west",
    ];
    let flat = offset.xz().as_vec2();
    let eighths = flat.x.atan2(-flat.y) / std::f32::consts::FRAC_PI_4;
    POINTS[(eighths.round() as i32).rem_euclid(8) as usize]
}

/// What a cartographer adds of the great structure of `kind` at `offset` from the player.
fn rumour(kind: DungeonKind, offset: IVec3) -> String {
    let told = match kind {
        DungeonKind::Temple => "a temple buried in the sands",
        DungeonKind::Fortress => "a fallen fortress on the mountains",
        _ => "a city sunk under the sea",
    };
    format!(
        ". They also speak of {told}, some {} blocks to the {}",
        offset.xz().as_vec2().length().round(),
        point_of(offset)
    )
}

/// What a cartographer says of a dungeon of `kind` at `offset` from the player. North is -Z.
fn directions(kind: DungeonKind, offset: IVec3) -> String {
    let flat = offset.xz().as_vec2();
    let point = point_of(offset);
    let depth = match kind {
        DungeonKind::Ruin | DungeonKind::Temple | DungeonKind::Fortress => String::new(),
        _ if offset.y < 0 => format!(", {} blocks down", -offset.y),
        _ => format!(", {} blocks up", offset.y),
    };
    format!(
        "The nearest dungeon is a {}, {} blocks to the {point}{depth}",
        kind.spoken(),
        flat.length().round()
    )
}

/// The cells of the square `ring` cells away from its centre, each once.
fn square(ring: i32) -> Vec<(i32, i32)> {
    if ring == 0 {
        return vec![(0, 0)];
    }
    let rows = (-ring..=ring).flat_map(|x| [(x, -ring), (x, ring)]);
    let columns = (-ring + 1..ring).flat_map(|z| [(-ring, z), (ring, z)]);
    rows.chain(columns).collect()
}

/// Sends the answers of the searches done to the players who asked, if they are still there, or
/// to the agent that asked as one of them.
pub fn answer_locates_system(
    locator: Res<Locator>,
    lobby: Res<ServerLobby>,
    mut server: ResMut<RenetServer>,
    mut agent: Option<ResMut<AgentBridge>>,
) {
    for (client, Answer { content, arrival }) in locator.finished() {
        let for_agent = agent
            .as_mut()
            .is_some_and(|agent| agent.take_located(client, &content));
        if for_agent {
            continue;
        }
        if !lobby.players.contains_key(&client) {
            continue;
        }
        let answer = FullChatMessage {
            author: SERVER_AUTHOR.to_string(),
            content,
            timestamp: unix_time_ms(),
        };
        let message = match arrival {
            Some(at) => ServerToClientMessage::LinkedChat {
                message: answer,
                links: vec![ChatLink {
                    label: LangText {
                        key: "chat.link.teleport".to_string(),
                        args: Vec::new(),
                    },
                    command: format!("/tp {} {} {}", at.x, at.y, at.z),
                }],
            },
            None => ServerToClientMessage::ChatMessage(answer),
        };
        server.send_game_message(client, message);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::world::vanilla;
    use std::collections::HashSet;

    #[test]
    fn a_cartographer_tells_the_point_of_the_compass() {
        let told = |x, y, z| directions(DungeonKind::Crypt, IVec3::new(x, y, z));
        assert_eq!(
            told(0, -40, -100),
            "The nearest dungeon is a crypt, 100 blocks to the north, 40 blocks down"
        );
        assert!(told(100, 0, -100).contains("141 blocks to the north-east"));
        assert!(told(100, 0, 3).contains(" east"));
        assert!(told(-100, 0, 100).contains("south-west"));
    }

    #[test]
    fn each_square_holds_its_cells_once() {
        assert_eq!(square(0), [(0, 0)]);
        for ring in 1..5 {
            let cells: HashSet<(i32, i32)> = square(ring).into_iter().collect();
            assert_eq!(cells.len(), square(ring).len());
            assert_eq!(cells.len() as i32, 8 * ring);
            assert!(cells.iter().all(|&(x, z)| x.abs().max(z.abs()) == ring));
        }
    }

    #[test]
    fn the_nearest_column_of_a_biome_is_found() {
        let settings = shared::world::WorldGenSettings {
            biomes: shared::world::BiomeSet::Classic,
            round: false,
            ..Default::default()
        };
        let terrain = TerrainNoises::with(42, &settings, shared::world::Biomes::classic());
        // the desert pinned by `terrain_is_pinned_for_a_fixed_seed`
        let from = IVec2::new(0, 0);
        let found = nearest_biome(&terrain, vanilla::DESERT, from, LOCATE_RADIUS).unwrap();
        assert_eq!(
            terrain.column_shape(found.x, found.y).biome,
            vanilla::DESERT
        );
        // as near as that desert, but for the grid
        let pinned = IVec2::new(680, 80).as_vec2().length();
        assert!(
            found.as_vec2().length() <= pinned + 1.5 * LOCATE_STEP as f32,
            "{found}"
        );
        // no column of the grid nearer
        let reach = found.as_vec2().length();
        for x in (-1024..=1024).step_by(LOCATE_STEP as usize) {
            for z in (-1024..=1024).step_by(LOCATE_STEP as usize) {
                let at = IVec2::new(x, z);
                if at.as_vec2().length() < reach {
                    assert_ne!(terrain.column_shape(x, z).biome, vanilla::DESERT, "{at}");
                }
            }
        }
        // where the player stands, at once
        let here = nearest_biome(&terrain, vanilla::DESERT, IVec2::new(680, 80), 64).unwrap();
        assert!(
            (here - IVec2::new(680, 80)).abs().max_element() <= LOCATE_STEP,
            "{here}"
        );
        assert_eq!(here % 4, IVec2::ZERO);
    }

    /// The bugs caught: a place past an edge given where nothing is, and one just over an edge
    /// said to be a whole sheet away, or not found.
    #[test]
    fn what_lies_over_an_edge_is_found_at_its_own_place() {
        let settings = shared::world::WorldGenSettings::default();
        let generator =
            WorldGenerator::with(42, &settings, shared::world::Biomes::of(settings.biomes));
        let terrain = generator.terrain();
        let land = *terrain.land().unwrap();
        let mut over = 0;
        for along in (-3000..3000).step_by(400) {
            let from = IVec2::new(land.half() - 20, along);
            let around = Around::new(terrain, from);
            // the biome of a column a little past the edge, aligned on the searches
            let past = IVec2::new(land.half() + 32, along.div_euclid(32) * 32);
            let biome = terrain.column_shape(past.x, past.y).biome;
            let found = nearest_biome(terrain, biome, from, 256).unwrap();
            assert_eq!(land.column(found), found);
            assert_eq!(terrain.column_shape(found.x, found.y).biome, biome);
            assert!(around.distance(found.extend(0).xzy()) <= 100.0);
            let village = nearest_village(42, terrain, from, 2048);
            let wreck = nearest_of(around, ocean::WRECK_REGION, 1024, |region| {
                generator.wreck(region).map(|wreck| wreck.chest)
            });
            for (place, most) in [(village, 2048), (wreck.map(|at| at.xz()), 1024)] {
                let Some(place) = place else { continue };
                assert_eq!(land.column(place), place);
                let way = around.way(place.extend(0).xzy()).xz();
                assert!(way.abs().max_element() <= most, "{from} {place}");
                assert_eq!(around.place(from + way), place);
                over += usize::from(!land.keeps(from.min(place), from.max(place)));
            }
        }
        assert!(over > 3, "{over} places over the edge");
    }

    #[test]
    fn a_biome_beyond_the_radius_is_not_found() {
        let settings = shared::world::WorldGenSettings {
            preset: shared::world::WorldPreset::SingleBiome("desert".into()),
            ..Default::default()
        };
        let terrain = TerrainNoises::with(42, &settings, shared::world::Biomes::classic());
        assert_eq!(
            nearest_biome(&terrain, vanilla::JUNGLE, IVec2::ZERO, 256),
            None
        );
    }

    #[test]
    fn the_answer_comes_back_for_the_player_who_asked() {
        let locator = Locator::default();
        let generator = Arc::new(WorldGenerator::new(42));
        let unknown = locator.start(7, generator.clone(), "nowhere", Vec3::ZERO);
        assert_eq!(unknown, "Unknown biome: nowhere");
        let started = locator.start(7, generator, "desert", Vec3::new(0.5, 70.0, 0.5));
        assert_eq!(started, "");
        let start = std::time::Instant::now();
        let answers = loop {
            let answers = locator.finished();
            if !answers.is_empty() || start.elapsed().as_secs() > 10 {
                break answers;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let [(client, answer)] = &answers[..] else {
            panic!("{answers:?}");
        };
        assert_eq!(*client, 7);
        let content = &answer.content;
        assert!(
            content.starts_with("The nearest Desert is at "),
            "{content}"
        );
        assert!(answer.arrival.is_some(), "{answer:?}");
    }
}
