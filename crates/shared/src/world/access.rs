//! Block access of a practice world: the cells a player may break and the cells it may place a
//! block against. The world builder marks them with the Break Access Tool and the Put Access
//! Tool; the marks are saved with the world and exported in its template, sent to the clients
//! with the decorations, and read by the block interactions in practice mode.

use bevy::math::IVec3;
use serde::{Deserialize, Serialize};

/// The most marked cells of each kind a world keeps.
pub const MAX_ACCESS_CELLS: usize = 4096;

/// The two sets of marks of a world: the blocks that practice mode lets a player break, and
/// the blocks it lets a player put another block on.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct BlockAccess {
    #[serde(default)]
    pub breakable: Vec<IVec3>,
    #[serde(default)]
    pub placeable: Vec<IVec3>,
}

impl BlockAccess {
    /// Whether `at` may be broken in practice mode.
    pub fn allows_break(&self, at: IVec3) -> bool {
        self.breakable.contains(&at)
    }

    /// Whether a block may be put against `at` in practice mode.
    pub fn allows_place(&self, at: IVec3) -> bool {
        self.placeable.contains(&at)
    }

    /// Whether a block at `at` may be broken in practice mode: its cell is marked for breaking,
    /// or it is in a cell next to a block marked for putting, where a player may have put it.
    pub fn allows_break_or_put(&self, at: IVec3) -> bool {
        self.allows_break(at)
            || [
                IVec3::X,
                IVec3::NEG_X,
                IVec3::Y,
                IVec3::NEG_Y,
                IVec3::Z,
                IVec3::NEG_Z,
            ]
            .into_iter()
            .any(|step| self.allows_place(at + step))
    }

    /// Gives or takes the break access of `at`.
    pub fn toggle_break(&mut self, at: IVec3) {
        toggle(&mut self.breakable, at);
    }

    /// Gives or takes the put access of `at`.
    pub fn toggle_place(&mut self, at: IVec3) {
        toggle(&mut self.placeable, at);
    }

    /// Removes every mark of `at`, both break and put. Returns whether any was there.
    pub fn remove(&mut self, at: IVec3) -> bool {
        let before = self.breakable.len() + self.placeable.len();
        self.breakable.retain(|&cell| cell != at);
        self.placeable.retain(|&cell| cell != at);
        before != self.breakable.len() + self.placeable.len()
    }

    /// Whether no cell is marked.
    pub fn is_empty(&self) -> bool {
        self.breakable.is_empty() && self.placeable.is_empty()
    }

    /// Keeps each cell once, in order, and at most [`MAX_ACCESS_CELLS`] of each kind.
    pub fn sanitized(mut self) -> Self {
        self.breakable = clean(self.breakable);
        self.placeable = clean(self.placeable);
        self
    }
}

fn toggle(cells: &mut Vec<IVec3>, at: IVec3) {
    if let Some(index) = cells.iter().position(|&cell| cell == at) {
        cells.remove(index);
        return;
    }
    if cells.len() >= MAX_ACCESS_CELLS {
        cells.remove(0);
    }
    cells.push(at);
}

fn clean(cells: Vec<IVec3>) -> Vec<IVec3> {
    let mut kept: Vec<IVec3> = Vec::new();
    for cell in cells {
        if !kept.contains(&cell) {
            kept.push(cell);
        }
    }
    let skip = kept.len().saturating_sub(MAX_ACCESS_CELLS);
    kept.split_off(skip)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_toggle_each_mark_and_remove_takes_both() {
        let mut access = BlockAccess::default();
        let at = IVec3::new(1, 2, 3);
        access.toggle_break(at);
        access.toggle_place(at);
        assert!(access.allows_break(at));
        assert!(access.allows_place(at));
        // A block put against a marked cell can be broken from any face.
        for step in [IVec3::X, IVec3::NEG_Y, IVec3::Z] {
            assert!(access.allows_break_or_put(at + step));
        }
        assert!(!access.allows_break_or_put(at + IVec3::new(2, 0, 0)));
        access.toggle_break(at);
        assert!(!access.allows_break(at));
        assert!(access.allows_place(at));
        assert!(access.remove(at));
        assert!(access.is_empty());
        assert!(!access.remove(at));
    }

    #[test]
    fn marks_are_kept_once_and_within_the_limit() {
        let at = IVec3::new(4, 5, 6);
        let many: Vec<IVec3> = (0..MAX_ACCESS_CELLS as i32 + 10)
            .map(|x| IVec3::new(x, 0, 0))
            .collect();
        let access = BlockAccess {
            breakable: many.iter().copied().chain([at, at]).collect::<Vec<_>>(),
            placeable: vec![],
        }
        .sanitized();
        assert_eq!(access.breakable.len(), MAX_ACCESS_CELLS);
        assert!(access.allows_break(at));
        assert_eq!(
            access.breakable.iter().filter(|&&cell| cell == at).count(),
            1
        );
    }
}
