//! The railway tracks on the server (`shared::world::track`): the clients are told of every
//! change, and of all of them as they join; and `/track`, an operator's command that lays track
//! from a list of stretches, takes it up, or counts it (`docs/rfcs/trains.md`).

use std::collections::HashSet;
use std::f32::consts::FRAC_PI_4;

use bevy::math::{Quat, Vec3};
use bevy::prelude::*;
use bevy_renet::RenetServer;
use shared::features::FeatureCodec;
use shared::messages::ServerToClientMessage;
use shared::players::PLAYER_HEIGHT;
use shared::world::track::{
    allowed_speed, Section, TrackEnd, TrackMsg, TrackPoint, TrackRefusal, Tracks, MAX_SECTION,
};
use shared::world::{ChunkMap, Globes};

use crate::solo::network::extensions::SendGameMessageExtension;
use crate::solo::world::data::ServerWorldMap;

/// How far from its author `/track` finds the node it goes on from, or the section it takes up.
const REACH: f32 = 4.0;
/// The longest a straight stretch of `/track lay` may be, in blocks.
const MAX_STRAIGHT: f32 = 4096.0;
/// What the way of the first stretch is rounded to, in radians: an eighth of a right angle.
const WAY_STEP: f32 = FRAC_PI_4 / 4.0;

/// A stretch of `/track lay`, after the one before.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stretch {
    /// `<blocks>`
    Straight(f32),
    /// `left <radius> <degrees>`, `right <radius> <degrees>`: the angle above 0 to the right, in
    /// radians.
    Bend { radius: f32, angle: f32 },
    /// `climb <percent>`: the grade the stretches after it reach and keep.
    Climb(f32),
}

/// What `/track` does.
#[derive(Debug, Clone, PartialEq)]
pub enum TrackCommand {
    /// `/track lay [bare] <stretches>`: with its bed, unless it is bare.
    Lay { bare: bool, stretches: Vec<Stretch> },
    /// `/track lift`: the nearest section.
    Lift,
    /// `/track lift all`
    LiftAll,
    /// `/track list`
    List,
}

/// Reads the words after `/track`.
pub fn parse(words: &[&str]) -> Option<Result<TrackCommand, String>> {
    match words {
        ["lay", "bare", stretches @ ..] if !stretches.is_empty() => {
            let lay = |stretches| TrackCommand::Lay {
                bare: true,
                stretches,
            };
            Some(parse_stretches(stretches).map(lay))
        }
        ["lay", stretches @ ..] if !stretches.is_empty() && stretches != ["bare"] => {
            let lay = |stretches| TrackCommand::Lay {
                bare: false,
                stretches,
            };
            Some(parse_stretches(stretches).map(lay))
        }
        ["lift"] => Some(Ok(TrackCommand::Lift)),
        ["lift", "all"] => Some(Ok(TrackCommand::LiftAll)),
        ["list"] => Some(Ok(TrackCommand::List)),
        _ => None,
    }
}

fn parse_stretches(mut words: &[&str]) -> Result<Vec<Stretch>, String> {
    let number = |word: &str, low: f32, high: f32| {
        word.parse::<f32>()
            .ok()
            .filter(|number| (low..=high).contains(number))
            .ok_or_else(|| format!("Invalid number: {word} ({low} to {high})"))
    };
    let mut stretches = Vec::new();
    while !words.is_empty() {
        let (stretch, rest) = match words {
            [side @ ("left" | "right"), radius, degrees, rest @ ..] => {
                let angle = number(degrees, 1.0, 360.0)?.to_radians();
                let bend = Stretch::Bend {
                    radius: number(radius, 1.0, MAX_STRAIGHT)?,
                    angle: if *side == "right" { angle } else { -angle },
                };
                (bend, rest)
            }
            [side @ ("left" | "right"), ..] => {
                return Err(format!("{side} takes a radius and an angle: {side} 48 90"));
            }
            ["climb", percent, rest @ ..] => (
                Stretch::Climb(number(percent, -100.0, 100.0)? / 100.0),
                rest,
            ),
            [length, rest @ ..] => (Stretch::Straight(number(length, 1.0, MAX_STRAIGHT)?), rest),
            [] => break,
        };
        stretches.push(stretch);
        words = rest;
    }
    Ok(stretches)
}

/// Runs `/track` for the player `author`: its answer.
pub fn run(world_map: &mut ServerWorldMap, author: u64, command: TrackCommand) -> String {
    let Some(player) = world_map.players.get(&author) else {
        return String::new();
    };
    let feet = player.position - Vec3::Y * PLAYER_HEIGHT / 2.0;
    let look = player.camera_transform.forward().as_vec3();
    let globes = world_map.chunks.globes().clone();
    let tracks = world_map.chunks.tracks_mut();
    match command {
        TrackCommand::Lay { bare, stretches } => lay_from(world_map, feet, look, bare, &stretches),
        TrackCommand::Lift => {
            let nearest = tracks
                .sections()
                .filter_map(|section| {
                    let curve = tracks.curve(section, &globes)?;
                    let apart = (0..=curve.length() as u32)
                        .map(|along| curve.point(along as f32).on_sheet(&globes))
                        .map(|point| globes.distance(feet, point.at))
                        .min_by(f32::total_cmp)?;
                    (apart <= REACH).then_some((apart, *section))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let Some((_, section)) = nearest else {
                return "No track near you".to_string();
            };
            if world_map.trains.is_on(&section) {
                return "A train stands on this track".to_string();
            }
            tracks.lift(&section);
            "Lifted a section of track".to_string()
        }
        TrackCommand::LiftAll => {
            let (kept, lifted): (Vec<Section>, Vec<Section>) = tracks
                .sections()
                .copied()
                .partition(|section| world_map.trains.is_on(section));
            for section in &lifted {
                tracks.lift(section);
            }
            let mut answer = format!("Lifted {}", sections(lifted.len()));
            if !kept.is_empty() {
                answer += &format!(", {} under the trains left", kept.len());
            }
            answer
        }
        TrackCommand::List => {
            if tracks.is_empty() {
                return "No track in this world".to_string();
            }
            let length: f32 = tracks
                .sections()
                .filter_map(|section| tracks.curve(section, &globes))
                .map(|curve| curve.length())
                .sum();
            format!(
                "{}, {length:.0} blocks in all",
                sections(tracks.sections().len())
            )
        }
    }
}

/// `count` sections, as they are read.
fn sections(count: usize) -> String {
    match count {
        1 => "1 section of track".to_string(),
        _ => format!("{count} sections of track"),
    }
}

/// The end a player at `feet`, looking along `look`, lays track from: that of the nearest node
/// within `REACH`, or that of a new one under its feet.
fn start(tracks: &mut Tracks, globes: &Globes, feet: Vec3, look: Vec3) -> TrackEnd {
    let nearest = tracks
        .nodes()
        .map(|(node, at)| (globes.distance(feet, at.at), node))
        .filter(|(apart, _)| *apart <= REACH)
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, node)) = nearest {
        let end = TrackEnd { node, ahead: true };
        let ahead = tracks.leaving(end).is_some_and(|point| {
            // on this sheet, though its node may be on the next
            let seam = globes.unfolding(feet, point.at).unwrap_or_default();
            seam.way(point.along).dot(look) >= 0.0
        });
        return TrackEnd { node, ahead };
    }
    let turn = (f32::atan2(-look.x, -look.z) / WAY_STEP).round() * WAY_STEP;
    let cell = feet.floor();
    let point = TrackPoint {
        at: Vec3::new(cell.x + 0.5, feet.y, cell.z + 0.5),
        along: Quat::from_rotation_y(turn) * Vec3::NEG_Z,
    };
    tracks.end_at(point, globes)
}

/// Lays `stretches` from `feet`, the way of `look`, with their bed unless `bare`, as `/track lay`
/// does for a player standing there: what was laid, or why nothing was.
pub fn lay_from(
    world_map: &mut ServerWorldMap,
    feet: Vec3,
    look: Vec3,
    bare: bool,
    stretches: &[Stretch],
) -> String {
    let globes = world_map.chunks.globes().clone();
    let tracks = world_map.chunks.tracks_mut();
    // all of them, or none
    let mut laid = tracks.clone();
    let start = start(&mut laid, &globes, feet, look);
    match lay(&mut laid, &globes, start, stretches) {
        Ok(answer) => {
            if !bare {
                let before: HashSet<Section> = tracks.sections().copied().collect();
                let new: Vec<Section> = laid
                    .sections()
                    .filter(|s| !before.contains(s))
                    .copied()
                    .collect();
                for section in new {
                    laid.set_built(section, false);
                }
            }
            *tracks = laid;
            answer
        }
        Err(err) => err,
    }
}

/// Lays `stretches` from `end` on: what was laid, or why it cannot be.
fn lay(
    tracks: &mut Tracks,
    globes: &Globes,
    mut end: TrackEnd,
    stretches: &[Stretch],
) -> Result<String, String> {
    let mut climb = None;
    let (mut length, mut count, mut tightest) = (0.0, 0, f32::INFINITY);
    for stretch in stretches {
        let (pieces, radius, angle, blocks) = match *stretch {
            Stretch::Climb(grade) => {
                climb = Some(grade);
                continue;
            }
            Stretch::Straight(blocks) => (blocks / MAX_SECTION, 0.0, 0.0, blocks),
            Stretch::Bend { radius, angle } => {
                let blocks = radius * angle.abs();
                let pieces = f32::max(blocks / MAX_SECTION, angle.abs() / FRAC_PI_4);
                (pieces, radius, angle, blocks)
            }
        };
        // a whole number of eighths of a turn, whatever the rounding of the angle
        let pieces = (pieces - 1e-3).ceil().max(1.0);
        let (angle, blocks) = (angle / pieces, blocks / pieces);
        for _ in 0..pieces as u32 {
            let here = tracks.leaving(end).ok_or("The track is lost")?;
            let ahead = Vec3::new(here.along.x, 0.0, here.along.z).normalize();
            let before = here.along.y / here.along.x.hypot(here.along.z);
            let grade = climb.unwrap_or(before);
            let (gone, way) = if radius > 0.0 {
                let side = ahead.cross(Vec3::Y) * angle.signum();
                let (sin, cos) = angle.abs().sin_cos();
                (
                    (ahead * sin + side * (1.0 - cos)) * radius,
                    ahead * cos + side * sin,
                )
            } else {
                (ahead * blocks, ahead)
            };
            let next = TrackPoint {
                at: here.at + gone + Vec3::Y * blocks * (before + grade) / 2.0,
                along: (way + Vec3::Y * grade).normalize(),
            };
            let next = tracks.end_at(next, globes);
            match tracks.lay(end, next.opposite(), globes) {
                Ok(curve) => {
                    length += curve.length();
                    tightest = tightest.min(curve.limits().0);
                    count += 1;
                }
                // gone over, to what is missing further on
                Err(TrackRefusal::AlreadyLaid) => {}
                Err(refusal) => return Err(format!("After {length:.0} blocks, {refusal}")),
            }
            end = next;
        }
    }
    if count == 0 {
        return Err(
            "Nothing to lay: give a length or a curve, where there is no track yet".to_string(),
        );
    }
    let mut answer = format!("Laid {length:.0} blocks: {}", sections(count));
    // the rounding bends a straight track a little
    if tightest < MAX_STRAIGHT {
        answer += &format!(
            ", good for {:.0} blocks/s in its tightest curve",
            allowed_speed(tightest)
        );
    }
    Ok(answer)
}

/// The message that tells a client every track of the world.
pub fn all_tracks(chunks: &ChunkMap) -> Option<ServerToClientMessage> {
    match TrackMsg::All(chunks.tracks().to_map()).encode() {
        Ok(msg) => Some(ServerToClientMessage::Feature(msg)),
        Err(err) => {
            error!("{err}");
            None
        }
    }
}

/// Sends every track to every player in the world when they changed in this tick.
pub fn broadcast_tracks_system(
    mut server: ResMut<RenetServer>,
    mut world_map: ResMut<ServerWorldMap>,
) {
    if !world_map.chunks.tracks_mut().take_changed() {
        return;
    }
    let Some(message) = all_tracks(&world_map.chunks) else {
        return;
    };
    for client in server.clients_id() {
        if world_map.players.contains_key(&client) {
            server.send_game_message(client, message.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shared::players::Player;
    use shared::world::Sheets;

    const ANN: u64 = 1;

    /// A world with a player standing at `feet`, looking to -z.
    fn world(feet: Vec3) -> ServerWorldMap {
        let mut world_map = ServerWorldMap::default();
        let at = feet + Vec3::Y * PLAYER_HEIGHT / 2.0;
        let player = Player::new(ANN, "Ann".into(), at, Transform::default());
        world_map.players.insert(ANN, player);
        world_map
    }

    fn command(world_map: &mut ServerWorldMap, line: &str) -> String {
        let words: Vec<&str> = line.split_whitespace().collect();
        match parse(&words).expect("a command") {
            Ok(command) => run(world_map, ANN, command),
            Err(err) => err,
        }
    }

    /// How many sections are at each end of a node: one at each on a line that is whole.
    fn loose_ends(world_map: &ServerWorldMap) -> usize {
        let tracks = world_map.chunks.tracks();
        tracks
            .nodes()
            .flat_map(|(node, _)| [true, false].map(|ahead| TrackEnd { node, ahead }))
            .filter(|end| !tracks.sections().any(|s| s.a == *end || s.b == *end))
            .count()
    }

    /// The bug caught: a loop whose last section ends beside its first, where a train would fall.
    #[test]
    fn a_loop_closes_on_its_own_start() {
        let mut world_map = world(Vec3::new(0.5, 64.0, 0.5));
        let answer = command(&mut world_map, "lay 200 left 60 180 200 left 60 180");
        assert!(!world_map.chunks.tracks().is_empty(), "{answer}");
        assert_eq!(loose_ends(&world_map), 0);
        command(&mut world_map, "lift all");
        assert!(world_map.chunks.tracks().is_empty());
    }

    #[test]
    fn a_track_goes_on_from_the_node_near_its_author_and_a_refusal_lays_nothing() {
        let mut world_map = world(Vec3::new(0.5, 64.0, 0.5));
        command(&mut world_map, "lay 40");
        assert_eq!(loose_ends(&world_map), 2);
        // from the same node, the other way
        let player = world_map.players.get_mut(&ANN).unwrap();
        player.camera_transform = Transform::default().looking_to(Vec3::Z, Vec3::Y);
        command(&mut world_map, "lay 40");
        let tracks = world_map.chunks.tracks();
        assert_eq!((tracks.sections().len(), tracks.nodes().count()), (2, 3));
        // a switch: a second section leaves by the same end
        command(&mut world_map, "lay right 60 40");
        assert_eq!(world_map.chunks.tracks().sections().len(), 3);

        let before = world_map.chunks.tracks().to_map();
        command(&mut world_map, "lay left 60 45 left 2 90");
        assert_eq!(world_map.chunks.tracks().to_map(), before);
        command(&mut world_map, "lift");
        assert_eq!(world_map.chunks.tracks().sections().len(), 2);
    }

    /// The bug caught: a line with a hole in it that cannot be mended.
    #[test]
    fn a_line_laid_again_fills_what_was_lifted_of_it() {
        let mut world_map = world(Vec3::new(0.5, 64.0, 0.5));
        let line = "lay 100 left 60 90 100";
        command(&mut world_map, line);
        let whole = world_map.chunks.tracks().sections().len();
        command(&mut world_map, "lift");
        assert_eq!(world_map.chunks.tracks().sections().len(), whole - 1);
        command(&mut world_map, line);
        assert_eq!(world_map.chunks.tracks().sections().len(), whole);
        assert_eq!(loose_ends(&world_map), 2);
    }

    /// The bug caught: a little lost at each section or at each edge, and a line round the world
    /// that misses its own start.
    #[test]
    fn a_line_straight_on_round_the_world_closes() {
        let sheets = Sheets::earth();
        let mut world_map = world(Vec3::new(400.5, 70.0, 100.5));
        world_map.chunks.set_earth(Some(sheets));
        let side = sheets.side;
        command(
            &mut world_map,
            &format!("lay{}", format!(" {}", side / 2).repeat(8)),
        );
        assert!(!world_map.chunks.tracks().is_empty());
        assert_eq!(loose_ends(&world_map), 0);
    }

    /// The bug caught: a line laid across the edge of a round world cut there.
    #[test]
    fn a_track_laid_over_the_edge_of_a_round_world_is_whole() {
        let sheets = Sheets::earth();
        let edge = sheets.half() as f32;
        let mut world_map = world(Vec3::new(400.5, 70.0, 100.5 - edge));
        world_map.chunks.set_earth(Some(sheets));
        let answer = command(&mut world_map, "lay 300 right 100 90 300");
        assert_eq!(loose_ends(&world_map), 2, "{answer}");
        let chunks = &world_map.chunks;
        for (_, node) in chunks.tracks().nodes() {
            assert_eq!(chunks.globes().seam_at(node.at), None);
        }
        let length: f32 = chunks
            .tracks()
            .sections()
            .map(|s| chunks.tracks().curve(s, chunks.globes()).unwrap().length())
            .sum();
        assert!((length - 600.0 - 50.0 * std::f32::consts::PI).abs() < 1.0);
    }

    #[test]
    fn stretches_that_mean_nothing_are_refused() {
        for line in ["lay left", "lay left 48", "lay nan", "lay -4", "lay up 3"] {
            let words: Vec<&str> = line.split_whitespace().collect();
            assert!(matches!(parse(&words), Some(Err(_))), "{line}");
        }
        assert!(parse(&["lay"]).is_none());
    }
}
