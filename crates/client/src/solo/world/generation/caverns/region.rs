//! What the caves carve around a chunk, as the dressing of the caves reads it cell after cell:
//! the masks of the chunks around, kept for the chunks generated next, and how high the caves
//! may open in each column near the surface.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use bevy::prelude::*;
use shared::world::depths::Underground;
use shared::CHUNK_SIZE;

use super::super::{ChunkColumns, CAVE_ROOF, LOWEST_SURFACE};
use super::{CaveMask, Caves, UNDER_SURFACE};

/// Gives the columns of a chunk column.
pub(in super::super) type CeilingOf<'a> = dyn Fn(IVec2) -> Arc<ChunkColumns> + 'a;

/// From this height up, the caves may be kept from a column, by the water over it or by what
/// grows on it: under it, every cell the noises carve is carved.
const NEAR_SURFACE: i32 =
    LOWEST_SURFACE - if CAVE_ROOF > 4 { CAVE_ROOF } else { 4 } - UNDER_SURFACE;

/// How many masks are kept before they are all let go: half a kilobyte each.
const MAX_MASKS: usize = 8192;

/// The masks of the chunks asked for lately: each chunk reads those of all its neighbours.
#[derive(Default)]
pub struct Masks(Mutex<HashMap<IVec3, Arc<CaveMask>>>);

impl Masks {
    fn of(&self, caves: &Caves, chunk: IVec3) -> Arc<CaveMask> {
        let kept = |masks: &HashMap<IVec3, Arc<CaveMask>>| masks.get(&chunk).cloned();
        if let Some(mask) = kept(&self.0.lock().unwrap_or_else(PoisonError::into_inner)) {
            return mask;
        }
        // carved without the lock: another thread may do the same meanwhile
        let mask = Arc::new(caves.carve(chunk * CHUNK_SIZE));
        self.keep(chunk, mask.clone());
        mask
    }

    fn keep(&self, chunk: IVec3, mask: Arc<CaveMask>) {
        let mut masks = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if masks.len() >= MAX_MASKS {
            masks.clear();
        }
        masks.insert(chunk, mask);
    }
}

/// How many chunks around its own a region holds the masks of, across and up.
const REACH: IVec3 = IVec3::new(1, 2, 1);
const SPAN: IVec3 = IVec3::new(2 * REACH.x + 1, 2 * REACH.y + 1, 2 * REACH.z + 1);

/// The caves around a chunk.
pub struct Region<'a> {
    caves: &'a Caves,
    underground: Underground,
    kept: &'a Masks,
    ceiling: &'a CeilingOf<'a>,
    /// The lowest chunk of `masks`.
    first: IVec3,
    masks: [Option<Arc<CaveMask>>; (SPAN.x * SPAN.y * SPAN.z) as usize],
    columns: [Option<Arc<ChunkColumns>>; (SPAN.x * SPAN.z) as usize],
}

impl<'a> Region<'a> {
    pub fn new(
        caves: &'a Caves,
        underground: Underground,
        kept: &'a Masks,
        ceiling: &'a CeilingOf<'a>,
        chunk: IVec3,
        mask: CaveMask,
    ) -> Self {
        let mask = Arc::new(mask);
        kept.keep(chunk, mask.clone());
        let mut region = Self {
            caves,
            underground,
            kept,
            ceiling,
            first: chunk - REACH,
            masks: [const { None }; (SPAN.x * SPAN.y * SPAN.z) as usize],
            columns: [const { None }; (SPAN.x * SPAN.z) as usize],
        };
        region.masks[Self::index(REACH)] = Some(mask);
        region
    }

    fn index(chunk: IVec3) -> usize {
        ((chunk.y * SPAN.z + chunk.z) * SPAN.x + chunk.x) as usize
    }

    fn mask(&mut self, chunk: IVec3) -> &CaveMask {
        let (caves, kept) = (self.caves, self.kept);
        let at = chunk - self.first;
        debug_assert!(at.cmpge(IVec3::ZERO).all() && at.cmplt(SPAN).all(), "{at}");
        self.masks[Self::index(at)].get_or_insert_with(|| kept.of(caves, chunk))
    }

    /// Whether nothing is carved in the chunk nor in those around: nothing to dress.
    pub fn is_solid(&mut self) -> bool {
        let middle = self.first + REACH;
        (-1..=1).all(|y| {
            (-1..=1).all(|z| (-1..=1).all(|x| self.mask(middle + IVec3::new(x, y, z)).is_empty()))
        })
    }

    /// The ceiling of the caves in the column of `pos`, and its surface.
    fn column(&mut self, pos: IVec3) -> (i32, i32) {
        let chunk = pos.xz().div_euclid(IVec2::splat(CHUNK_SIZE));
        let at = chunk - self.first.xz();
        let ceiling = self.ceiling;
        let columns =
            self.columns[(at.y * SPAN.x + at.x) as usize].get_or_insert_with(|| ceiling(chunk));
        let local = pos.xz() - chunk * CHUNK_SIZE;
        let column = columns.at(local.x, local.y);
        (column.cave_ceiling, column.height)
    }

    /// Whether the caves carve the cell `pos`, for air or for lava.
    pub fn carved(&mut self, pos: IVec3) -> bool {
        let chunk = pos.div_euclid(IVec3::splat(CHUNK_SIZE));
        self.mask(chunk).contains(pos - chunk * CHUNK_SIZE)
            && (pos.y < NEAR_SURFACE || pos.y <= self.column(pos).0)
    }

    /// Whether the cell `pos` is the air of a cave: carved, and above the lava.
    pub fn air(&mut self, pos: IVec3) -> bool {
        pos.y > self.underground.lava_level() && self.carved(pos)
    }

    /// Whether the cell `pos` lies far enough under the surface to be changed.
    pub fn is_deep_enough(&mut self, pos: IVec3) -> bool {
        pos.y < NEAR_SURFACE || pos.y <= self.column(pos).1.min(self.column(pos).0) - UNDER_SURFACE
    }

    pub fn lava_level(&self) -> i32 {
        self.underground.lava_level()
    }
}
