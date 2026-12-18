//! The way a train goes: the sections under it, from its tail to its head, each run along one way
//! or the other, and what comes after them (`Ahead`).

use std::collections::{hash_map::Entry, HashMap, VecDeque};
use std::sync::Arc;

use bevy::math::Vec3;
use shared::trains::aside;
use shared::world::track::{allowed_speed, Curve, Section, TrackEnd, TrackPoint};
use shared::world::ChunkMap;

/// How far past a switch its ways are told apart, in blocks.
const FORK_SEEN: f32 = 20.0;

/// The curves of the sections trains are on or near, kept until the tracks change, each with the
/// speed it allows.
#[derive(Default, Clone, Debug)]
pub(super) struct Curves {
    version: u64,
    known: HashMap<Section, (Arc<Curve>, f32)>,
}

impl Curves {
    /// Forgets the curves when the tracks changed.
    pub fn follow(&mut self, chunks: &ChunkMap) {
        let version = chunks.tracks().version();
        if self.version != version {
            self.version = version;
            self.known.clear();
        }
    }

    pub fn leg(&mut self, section: Section, forward: bool, chunks: &ChunkMap) -> Option<Leg> {
        let (curve, limit) = match self.known.entry(section) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(unknown) => {
                let tracks = chunks.tracks();
                if !tracks.sections().any(|laid| *laid == section) {
                    return None;
                }
                let curve = tracks.curve(&section, chunks.globes())?;
                let limit = allowed_speed(curve.limits().0);
                unknown.insert((Arc::new(curve), limit))
            }
        };
        Some(Leg {
            section,
            forward,
            curve: curve.clone(),
            limit: *limit,
        })
    }
}

/// A section as a train runs along it: from its first end, or from its second.
#[derive(Clone, Debug)]
pub(super) struct Leg {
    pub section: Section,
    pub forward: bool,
    curve: Arc<Curve>,
    limit: f32,
}

impl Leg {
    pub fn length(&self) -> f32 {
        self.curve.length()
    }

    /// The point `along` blocks from where the train comes in, and the way it goes there.
    pub fn point(&self, along: f32) -> TrackPoint {
        if self.forward {
            self.curve.point(along)
        } else {
            let point = self.curve.point(self.length() - along);
            TrackPoint {
                along: -point.along,
                ..point
            }
        }
    }

    /// The end it goes out by, seen from the next section.
    fn exit(&self) -> TrackEnd {
        let end = if self.forward {
            self.section.b
        } else {
            self.section.a
        };
        end.opposite()
    }
}

#[derive(Clone, Debug, Default)]
pub(super) struct Route {
    pub legs: VecDeque<Leg>,
}

impl Route {
    /// The route of the sections `legs`, if they are all laid.
    pub fn of(legs: &[(Section, bool)], chunks: &ChunkMap, curves: &mut Curves) -> Option<Self> {
        let legs = (legs.iter())
            .map(|(section, forward)| curves.leg(*section, *forward, chunks))
            .collect::<Option<VecDeque<Leg>>>()?;
        (!legs.is_empty()).then_some(Self { legs })
    }

    pub fn length(&self) -> f32 {
        self.legs.iter().map(Leg::length).sum()
    }

    pub fn turn_round(&mut self) {
        self.legs = std::mem::take(&mut self.legs)
            .into_iter()
            .rev()
            .map(|leg| Leg {
                forward: !leg.forward,
                ..leg
            })
            .collect();
    }

    /// The leg at `at` along the route, and how far along it.
    fn leg_at(&self, at: f32) -> Option<(usize, f32)> {
        let mut left = at;
        for (i, leg) in self.legs.iter().enumerate() {
            if left <= leg.length() || i + 1 == self.legs.len() {
                return Some((i, left));
            }
            left -= leg.length();
        }
        None
    }

    /// The point at `at`, straight on past its ends.
    pub fn point(&self, at: f32) -> TrackPoint {
        let Some((i, along)) = self.leg_at(at) else {
            return TrackPoint {
                at: Vec3::ZERO,
                along: Vec3::Z,
            };
        };
        let leg = &self.legs[i];
        let held = along.clamp(0.0, leg.length());
        let point = leg.point(held);
        TrackPoint {
            at: point.at + point.along * (along - held),
            ..point
        }
    }

    /// The speed allowed from `from` to `to`.
    pub fn limit(&self, from: f32, to: f32) -> f32 {
        let mut start = 0.0;
        let mut least = f32::INFINITY;
        for leg in &self.legs {
            let end = start + leg.length();
            if start < to && end > from {
                least = least.min(leg.limit);
            }
            start = end;
        }
        least
    }

    /// The leg after the last, the way `switch` says: -1 the leftmost, 1 the rightmost, 0 the
    /// straightest; and whether there was a choice.
    pub fn next(&self, chunks: &ChunkMap, curves: &mut Curves, switch: i8) -> Option<(Leg, bool)> {
        let exit = self.legs.back()?.exit();
        let sections: Vec<Section> = chunks.tracks().at_end(exit).copied().collect();
        let mut ways: Vec<(f32, Leg)> = sections
            .into_iter()
            .filter_map(|section| {
                let leg = curves.leg(section, section.a == exit, chunks)?;
                let there = leg.point(FORK_SEEN.min(leg.length())).at;
                Some((aside(leg.point(0.0), there), leg))
            })
            .collect();
        ways.sort_by(|a, b| a.0.total_cmp(&b.0));
        let forks = ways.len() > 1;
        let chosen = match switch {
            -1 => 0,
            1 => ways.len().checked_sub(1)?,
            _ => (0..ways.len()).min_by(|&a, &b| ways[a].0.abs().total_cmp(&ways[b].0.abs()))?,
        };
        (chosen < ways.len()).then(|| (ways.swap_remove(chosen).1, forks))
    }

    /// This route alone, with nothing after it.
    pub fn as_ahead(&self) -> Ahead {
        Ahead {
            route: self.clone(),
            ends: false,
        }
    }

    /// The route as far as `to`, as the switches stand.
    pub fn ahead(&self, chunks: &ChunkMap, curves: &mut Curves, mut switch: i8, to: f32) -> Ahead {
        let mut ahead = Ahead {
            route: self.clone(),
            ends: false,
        };
        while ahead.route.length() < to {
            match ahead.route.next(chunks, curves, switch) {
                Some((leg, forks)) => {
                    if forks {
                        switch = 0;
                    }
                    ahead.route.legs.push_back(leg);
                }
                None => {
                    ahead.ends = true;
                    break;
                }
            }
        }
        ahead
    }
}

/// The route of a train and what comes after it, measured as the route is.
pub(super) struct Ahead {
    route: Route,
    /// Whether the track ends at its end.
    pub ends: bool,
}

impl Ahead {
    pub fn length(&self) -> f32 {
        self.route.length()
    }

    pub fn point(&self, at: f32) -> TrackPoint {
        self.route.point(at)
    }

    /// The speed each section past `head` allows, and how far it is.
    pub fn limits(&self, head: f32) -> impl Iterator<Item = (f32, f32)> + '_ {
        let mut start = 0.0;
        self.route.legs.iter().filter_map(move |leg| {
            let from = start;
            start += leg.length();
            (from > head).then_some((from - head, leg.limit))
        })
    }

    /// Where the point `at` of the route `other` is on this one, the first time past `head`, or
    /// beside it: none when it does not go there.
    pub fn find(&self, other: &Route, at: f32, head: f32) -> Option<f32> {
        /// How far a car coupled is past the head of the train.
        const BESIDE: f32 = 2.0;
        let (i, along) = other.leg_at(at)?;
        let there = &other.legs[i];
        let mut start = 0.0;
        for leg in &self.route.legs {
            if leg.section == there.section {
                let along = if leg.forward == there.forward {
                    along
                } else {
                    leg.length() - along
                };
                if start + along >= head - BESIDE {
                    return Some(start + along);
                }
            }
            start += leg.length();
        }
        None
    }

    /// This route up to the section the point `at` of `other` is on, then `other` from there on.
    pub fn joined(mut self, other: &Route, at: f32) -> Option<Route> {
        let (i, _) = other.leg_at(at)?;
        let section = other.legs[i].section;
        let meets = self
            .route
            .legs
            .iter()
            .rposition(|leg| leg.section == section)?;
        self.route.legs.truncate(meets);
        self.route.legs.extend(other.legs.iter().skip(i).cloned());
        Some(self.route)
    }
}
