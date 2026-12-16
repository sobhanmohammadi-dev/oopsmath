//! What the music knows of the world around the local player (`Senses`), gathered twice a
//! second, and the moments it marks with a short piece (`MusicCue`): a round won or lost, a
//! boss down, a place found.

use std::collections::HashSet;

use bevy::prelude::*;
use shared::players::progress::Achievement;
use shared::players::Player;
use shared::world::cartography::PlaceKind;
use shared::world::depths::DepthTier;
use shared::world::hostiles::is_night;
use shared::world::solar::Frame;
use shared::ActiveFeatures;

use super::mood::{place_mood, AbyssLayer, GameMusic, Jingle, MusicMood, Planet, Senses};
use crate::audio::ambience::under_a_roof;
use crate::camera::eye_under_water;
use crate::mob::Mob;
use crate::player::CurrentPlayerMarker;
use crate::portal::PortalCamera;
use crate::ui::hud::boss::{ModBossBar, NearBoss};
use crate::ui::hud::minimap::cartography::Cartography;
use crate::ui::hud::progress::PlayerProgress;
use crate::ui::hud::sidebar::ModSidebar;
use crate::world::rendering::climate::{WorldBiomes, WorldSkyWells};
use crate::world::solar::SolarSight;
use crate::world::time::ClientTime;
use crate::world::weather::ClientWeather;
use crate::world::ClientWorldMap;

/// What the music knows of the place, as last gathered; none before the first gathering of a
/// stay in a world.
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct MusicSenses(pub Option<Senses>);

impl MusicSenses {
    /// The mood of the place (`place_mood`), that of the plains by day before the first
    /// gathering.
    pub fn mood(&self) -> MusicMood {
        place_mood(self.0.as_ref().unwrap_or(&Senses::default()))
    }
}

/// A short piece to play over the rest, once (`MusicScheduler::update`).
#[derive(Resource, Default, Debug)]
pub struct MusicCue(pub Option<MusicMood>);

/// Seconds between two gatherings of the senses.
const SENSE_EVERY: f32 = 0.5;
/// The side panel of the Brasier's archipelago (`games/lobby`).
const HALL_PANEL: &str = "home.official";
/// Villagers nearer than this, in blocks, make a village.
const VILLAGE_REACH: f32 = 32.0;
/// A dungeon nearer than this across, in blocks, and this up or down, plays its music out of
/// the open sky.
const DUNGEON_REACH: f32 = 48.0;
const DUNGEON_HEIGHT: f32 = 40.0;
/// A ship faster than this, in blocks per second, still climbs after its boosters went out.
const CLIMBING: f32 = 8.0;
/// Rain heavier than this where the player stands plays its music.
const RAIN: f32 = 0.35;
/// How high a roof keeps a place out of the open sky, in blocks.
const ROOF_REACH: f32 = 32.0;
/// The heights of the Abyss's layers (`assets/content/abyss/mod/common`): the top of the Veil,
/// the bottom of the Lagoon, the Slab over the cavern.
const VEIL_TOP: f32 = -30.0;
const LAGOON_FLOOR: f32 = -257.0;
const SLAB_TOP: f32 = -392.0;

/// The game of a title of the minigame kit (`<game>.name`, `pass.name.breach`).
fn game_of_title(title: &str) -> Option<&str> {
    title
        .strip_suffix(".name")
        .or_else(|| title.split_once(".name.").map(|(game, _)| game))
}

/// The seconds a round's clock shows (`m:ss`, `h:mm:ss`).
fn clock_seconds(clock: &str) -> Option<u32> {
    clock.trim().split(':').try_fold(0u32, |total, part| {
        Some(total * 60 + part.parse::<u32>().ok()?)
    })
}

/// The layer of the Abyss at height `y`, inside its shaft or under its rim.
fn abyss_layer(y: f32) -> AbyssLayer {
    if y >= VEIL_TOP {
        AbyssLayer::Rim
    } else if y >= LAGOON_FLOOR {
        AbyssLayer::GreenDeep
    } else if y >= SLAB_TOP {
        AbyssLayer::Drowned
    } else {
        AbyssLayer::InvertedForest
    }
}

/// What the round's clock last showed, and whether it counts down.
#[derive(Default)]
pub struct Clock {
    seconds: Option<u32>,
    down: bool,
}

/// Whether the clock `shown` counts its last minute down, from what it showed before.
fn last_minute(clock: &mut Clock, shown: Option<&str>) -> bool {
    let seconds = shown.and_then(clock_seconds);
    match (clock.seconds, seconds) {
        (Some(before), Some(now)) if now != before => clock.down = now < before,
        (_, None) => clock.down = false,
        _ => {}
    }
    clock.seconds = seconds;
    clock.down && seconds.is_some_and(|s| s > 0 && s <= 60)
}

/// Gathers the senses twice a second.
#[allow(clippy::too_many_arguments)]
pub fn sense_place(
    time: Res<Time>,
    mut since: Local<f32>,
    mut clock: Local<Clock>,
    mut was_in_space: Local<bool>,
    mut lit: Local<bool>,
    sidebar: Res<ModSidebar>,
    world: (
        Res<ClientWorldMap>,
        Option<Res<ActiveFeatures>>,
        Option<Res<WorldSkyWells>>,
        Option<Res<WorldBiomes>>,
        Option<Res<SolarSight>>,
    ),
    (weather, tick, cartography): (
        Res<ClientWeather>,
        Option<Res<ClientTime>>,
        Res<Cartography>,
    ),
    cameras: Query<&GlobalTransform, (With<Camera3d>, Without<PortalCamera>)>,
    players: Query<&Player, With<CurrentPlayerMarker>>,
    mobs: Query<(&Mob, &GlobalTransform)>,
    mut senses: ResMut<MusicSenses>,
) {
    *since += time.delta_secs();
    if *since < SENSE_EVERY {
        return;
    }
    *since = 0.0;
    let (world_map, features, wells, biomes, sight) = world;
    let blocks = &world_map.blocks;
    let Some(eye) = cameras.iter().next().map(GlobalTransform::translation) else {
        return;
    };
    let mut new = Senses::default();

    // The Brasier
    let panel = sidebar.0.as_ref().map(|(title, _)| title.as_str());
    new.hall = panel == Some(HALL_PANEL);

    // Space
    let sight = sight.as_ref().and_then(|sight| sight.0.as_ref());
    if let Some(sight) = sight {
        match sight.frame {
            Frame::Space | Frame::Sun => new.in_space = true,
            Frame::Planet(rank) => {
                new.planet = sight
                    .solar
                    .planets
                    .get(rank)
                    .and_then(|p| Planet::of_id(&p.id));
            }
            Frame::Earth => {
                new.in_space = shared::vehicles::flight::in_space(blocks, eye.y, *was_in_space)
            }
        }
    }
    *was_in_space = new.in_space;
    let player = players.single().ok();
    let deck = player.and_then(|player| player.deck.as_ref());
    let vehicle = deck.and_then(|deck| blocks.vehicles().get(deck.vehicle));
    let boosters = vehicle.is_some_and(|vehicle| {
        vehicle
            .blocks()
            .any(|(_, block)| shared::vehicles::stages::is_lit(&block))
    });
    let climbing = vehicle.is_some_and(|vehicle| vehicle.velocity.length() > CLIMBING);
    // From the lighting of the boosters until the air is left behind, or the ship, or it slows
    // down without them
    *lit = !new.in_space && new.planet.is_none() && (boosters || (*lit && climbing));
    new.liftoff = *lit;

    // The Abyss
    let abyss_on = features.as_ref().is_some_and(|f| f.is_enabled("abyss"));
    if abyss_on && sight.is_none_or(|sight| sight.frame == Frame::Earth) {
        let (x, z) = (eye.x.floor() as i32, eye.z.floor() as i32);
        let in_shaft = wells
            .as_ref()
            .is_some_and(|wells| wells.0.iter().any(|well| well.surface(x, z).is_some()));
        if in_shaft || eye.y < VEIL_TOP {
            new.abyss = Some(abyss_layer(eye.y));
        }
    }

    // The ground, the water, the weather
    let cell = eye.floor().as_ivec3();
    new.under_water = eye_under_water(blocks, eye);
    new.depth = DepthTier::of(blocks, cell);
    let sheltered = || new.depth.is_some() || under_a_roof(blocks, eye, eye.y + ROOF_REACH);
    let near_dungeon = cartography.waypoints.as_ref().is_some_and(|view| {
        view.waypoints.found.iter().any(|place| {
            !matches!(place.kind, PlaceKind::Village | PlaceKind::Lair) && {
                let at = place.at.as_vec3();
                at.xz().distance(eye.xz()) < DUNGEON_REACH && (at.y - eye.y).abs() < DUNGEON_HEIGHT
            }
        })
    });
    new.dungeon = near_dungeon && sheltered();
    new.raining = weather.precipitation() > RAIN;
    // at the hour of where the camera is
    new.night = tick.is_some_and(|tick| is_night(blocks.globes().local_tick(tick.0, eye)));
    new.villagers = mobs
        .iter()
        .any(|(mob, at)| mob.kind.is_villager() && at.translation().distance(eye) < VILLAGE_REACH);
    new.region = biomes.map(|biomes| {
        let biome = biomes.0.column_shape(cell.x, cell.z).biome;
        let def = biomes.0.biomes().get(biome);
        super::mood::region_of(&def.key, &def.tags)
    });
    if senses.0.as_ref() != Some(&new) {
        senses.0 = Some(new);
    }
}

/// How low a boss's gauge was when its bar went away for its fall to be told.
const FALLEN: f32 = 0.1;

/// A boss falls: its bar goes away nearly empty.
pub fn boss_down_cue(
    near: Res<NearBoss>,
    modded: Res<ModBossBar>,
    mut last: Local<Option<f32>>,
    mut cue: ResMut<MusicCue>,
) {
    if !near.is_changed() && !modded.is_changed() {
        return;
    }
    let fight_bar = modded
        .0
        .as_ref()
        .filter(|bar| bar.music)
        .map(|bar| bar.fraction)
        .or_else(|| {
            near.0
                .map(|bar| bar.health as f32 / bar.max_health.max(1) as f32)
        });
    if fight_bar.is_none() && last.is_some_and(|fraction| fraction <= FALLEN) {
        cue.0 = Some(MusicMood::Jingle(Jingle::BossDown));
    }
    *last = fight_bar;
}

/// The places found in this stay in a world, and the achievements known.
#[derive(Resource, Default)]
pub struct Discovered {
    /// Whether the first senses of the stay were taken: where it starts is no discovery.
    started: bool,
    places: HashSet<MusicMood>,
    achievements: Option<usize>,
}

/// The achievements that mark a place found.
const PLACES_FOUND: [Achievement; 4] = [
    Achievement::Dungeon,
    Achievement::Caves,
    Achievement::Depths,
    Achievement::Lair,
];

/// A discovery: the first time in a stay the player reaches the Abyss or a planet, or an
/// achievement of a place found.
pub fn discovery_cue(
    senses: Res<MusicSenses>,
    progress: Res<PlayerProgress>,
    mut discovered: ResMut<Discovered>,
    mut cue: ResMut<MusicCue>,
) {
    if let Some(now) = senses.0.as_ref().filter(|_| senses.is_changed()) {
        let place = match place_mood(now) {
            MusicMood::Abyss(_) => Some(MusicMood::Abyss(AbyssLayer::Rim)),
            planet @ MusicMood::Planet(_) => Some(planet),
            _ => None,
        };
        if let Some(place) = place {
            if discovered.places.insert(place) && discovered.started {
                cue.0 = Some(MusicMood::Jingle(Jingle::Discovery));
            }
        }
        discovered.started = true;
    }
    if progress.is_changed() {
        let earned = progress.0.as_ref().map(|p| p.achievements.as_slice());
        let count = earned.map_or(0, <[Achievement]>::len);
        if let (Some(known), Some(earned)) = (discovered.achievements, earned) {
            if earned
                .iter()
                .skip(known)
                .any(|achievement| PLACES_FOUND.contains(achievement))
            {
                cue.0 = Some(MusicMood::Jingle(Jingle::Discovery));
            }
        }
        if earned.is_some() {
            discovered.achievements = Some(count);
        }
    }
}

/// Forgets the place and its discoveries as a stay in a world ends.
pub fn forget_senses(
    mut senses: ResMut<MusicSenses>,
    mut discovered: ResMut<Discovered>,
    mut cue: ResMut<MusicCue>,
) {
    senses.0 = None;
    *discovered = Discovered::default();
    cue.0 = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_is_read_from_the_title_of_its_kit() {
        assert_eq!(game_of_title("bedwars.name"), Some("bedwars"));
        assert_eq!(game_of_title("pass.name.breach"), Some("pass"));
        assert_eq!(game_of_title(HALL_PANEL), None);
    }

    #[test]
    fn only_a_clock_counting_down_has_a_last_minute() {
        let mut clock = Clock::default();
        // Counting up past a minute and under: no last minute
        assert!(!last_minute(&mut clock, Some("0:30")));
        assert!(!last_minute(&mut clock, Some("0:31")));
        // Counting down: once it moves down, under a minute
        let mut clock = Clock::default();
        assert!(!last_minute(&mut clock, Some("1:02")));
        assert!(!last_minute(&mut clock, Some("1:01")));
        assert!(last_minute(&mut clock, Some("1:00")));
        assert!(last_minute(&mut clock, Some("0:59")));
        // The same second shown again keeps it
        assert!(last_minute(&mut clock, Some("0:59")));
        // Over at zero, and with no clock
        assert!(!last_minute(&mut clock, Some("0:00")));
        assert!(!last_minute(&mut clock, None));
        assert_eq!(clock_seconds("1:02:03"), Some(3723));
    }

    #[test]
    fn the_abyss_goes_down_through_its_layers() {
        let layers: Vec<AbyssLayer> = [100.0, VEIL_TOP - 1.0, LAGOON_FLOOR - 1.0, SLAB_TOP - 1.0]
            .map(abyss_layer)
            .into();
        assert_eq!(
            layers,
            [
                AbyssLayer::Rim,
                AbyssLayer::GreenDeep,
                AbyssLayer::Drowned,
                AbyssLayer::InvertedForest
            ]
        );
    }
}
