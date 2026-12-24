//! Block names inside the texts of dummies and rule panels, shown as the icon of the block.
//!
//! A word that is the name of a block of the content (`oak_planks`, `sand`, `hewn_stone`) is a
//! block token: a dummy's board draws the texture of the block, and a panel puts its image in
//! the place of the word. Any other word stays text.

use bevy::prelude::*;
use shared::world::{BlockId, ItemId};

use crate::world::rendering::materials::AtlasWrapper;

/// A part of a text: plain text, or a block shown by the icon of the block.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    Text(String),
    Block { block: BlockId, name: String },
}

/// Splits `text` into plain parts and the names of blocks of the content.
///
/// A name is a whole word of ASCII letters, digits and underscores, such as `oak_planks`; the
/// names stay in the text of every language, so the same split serves them all.
pub fn pieces(text: &str) -> Vec<Piece> {
    let mut parts = Vec::new();
    let mut rest = String::new();
    let mut at = 0;
    while at < text.len() {
        let Some(ch) = text[at..].chars().next() else {
            break;
        };
        if !(ch.is_ascii_alphanumeric() || ch == '_') {
            rest.push(ch);
            at += ch.len_utf8();
            continue;
        }
        let start = at;
        let mut end = at + ch.len_utf8();
        while end < text.len() {
            let Some(next) = text[end..].chars().next() else {
                break;
            };
            if next.is_ascii_alphanumeric() || next == '_' {
                end += next.len_utf8();
            } else {
                break;
            }
        }
        let token = &text[start..end];
        let block = if token.eq_ignore_ascii_case("air") {
            None
        } else {
            BlockId::from_name(&token.to_ascii_lowercase())
        };
        match block {
            Some(block) => {
                if !rest.is_empty() {
                    parts.push(Piece::Text(std::mem::take(&mut rest)));
                }
                parts.push(Piece::Block {
                    block,
                    name: token.to_string(),
                });
            }
            None => rest.push_str(token),
        }
        at = end;
    }
    if !rest.is_empty() {
        parts.push(Piece::Text(rest));
    }
    parts
}

/// The name of the icon of `block` in the item atlas: the icon of its item, or the texture of
/// its first face when the block has no item of its own.
pub fn icon_key(block: BlockId) -> Option<String> {
    if let Some(name) = block.name() {
        if let Some(item) = ItemId::from_name(name) {
            let key = format!("{item:?}");
            if !key.is_empty() && key != "Air" {
                return Some(key);
            }
        }
    }
    block
        .look()
        .faces
        .first()
        .filter(|face| !face.is_empty())
        .cloned()
}

/// The sprite of the icon of `block` in the item atlas, when the atlas has it.
pub fn icon_sprite(atlas: &AtlasWrapper, block: BlockId) -> Option<TextureAtlas> {
    let key = icon_key(block)?;
    atlas
        .handles
        .contains_key(&key)
        .then(|| atlas.sprite(&key))
        .flatten()
}

/// The pixels of the item atlas, to draw the icons of blocks into a picture.
pub struct IconSheet<'a> {
    pub atlas: &'a AtlasWrapper,
    pub image: &'a Image,
}

impl IconSheet<'_> {
    /// Where the icon of `block` lies in the atlas, in pixels: left, top, right, bottom.
    fn rect(&self, block: BlockId) -> Option<(u32, u32, u32, u32)> {
        let key = icon_key(block)?;
        let index = *self.atlas.tiles.get(&key)?;
        let rect = *self.atlas.tile_rects.get(index as usize)?;
        let (width, height) = (self.image.width() as f32, self.image.height() as f32);
        let left = (rect.x * width).round() as u32;
        let top = (rect.y * height).round() as u32;
        let right = ((rect.x + rect.z) * width).round() as u32;
        let bottom = ((rect.y + rect.w) * height).round() as u32;
        (right > left && bottom > top).then_some((left, top, right, bottom))
    }

    /// Draws the icon of `block` into `pixels` (a `width` by `height` RGBA picture) at `(x, y)`,
    /// `size` pixels wide and tall, blended over what is there.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &self,
        block: BlockId,
        pixels: &mut [u8],
        width: u32,
        height: u32,
        x: i32,
        y: i32,
        size: u32,
    ) {
        let Some((left, top, right, bottom)) = self.rect(block) else {
            return;
        };
        let Some(source) = self.image.data.as_ref() else {
            return;
        };
        let (source_width, source_height) =
            (self.image.width() as usize, self.image.height() as usize);
        if source.len() < source_width * source_height * 4 || size == 0 {
            return;
        }
        let (span_x, span_y) = (right - left, bottom - top);
        for dy in 0..size {
            let py = y + dy as i32;
            if py < 0 || py >= height as i32 {
                continue;
            }
            let sy = top + (dy * span_y) / size + span_y / 2;
            let sy = sy.min(bottom.saturating_sub(1)) as usize;
            for dx in 0..size {
                let px = x + dx as i32;
                if px < 0 || px >= width as i32 {
                    continue;
                }
                let sx = left + (dx * span_x) / size + span_x / 2;
                let sx = sx.min(right.saturating_sub(1)) as usize;
                let from = (sy * source_width + sx) * 4;
                let alpha = f32::from(source[from + 3]) / 255.0;
                if alpha <= 0.0 {
                    continue;
                }
                let to = (py as usize * width as usize + px as usize) * 4;
                for channel in 0..3 {
                    pixels[to + channel] = (f32::from(pixels[to + channel]) * (1.0 - alpha)
                        + f32::from(source[from + channel]) * alpha)
                        as u8;
                }
                pixels[to + 3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_blocks_become_pieces_and_other_words_stay_text() {
        let parts = pieces("A = {oak_planks, hewn_stone} and sand");
        assert_eq!(
            parts,
            vec![
                Piece::Text("A = {".to_string()),
                Piece::Block {
                    block: BlockId::OakPlanks,
                    name: "oak_planks".to_string()
                },
                Piece::Text(", ".to_string()),
                Piece::Block {
                    block: BlockId::HewnStone,
                    name: "hewn_stone".to_string()
                },
                Piece::Text("} and ".to_string()),
                Piece::Block {
                    block: BlockId::Sand,
                    name: "sand".to_string()
                },
            ]
        );
        // Words that are not blocks, and block names inside longer words, stay text.
        assert_eq!(
            pieces("sandy oak_planks_x gold_block."),
            vec![Piece::Text("sandy oak_planks_x ".to_string())]
                .into_iter()
                .chain([Piece::Block {
                    block: BlockId::GoldBlock,
                    name: "gold_block".to_string()
                }])
                .chain([Piece::Text(".".to_string())])
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn every_named_block_has_an_icon_key() {
        for block in [
            BlockId::OakPlanks,
            BlockId::OakLog,
            BlockId::HewnStone,
            BlockId::Cobblestone,
            BlockId::Sand,
            BlockId::GoldBlock,
            BlockId::RedWool,
            BlockId::GreenWool,
        ] {
            let key = icon_key(block).expect("a block of the stages has an icon key");
            assert!(
                key.chars().all(|ch| ch.is_ascii_alphanumeric()),
                "{key} is a texture name"
            );
        }
    }
}
