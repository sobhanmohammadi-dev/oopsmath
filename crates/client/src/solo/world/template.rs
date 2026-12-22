//! Static world templates: the world a new game starts from, saved by the world builder.
//!
//! A template is one RON file: either the single-file `WorldData` the world builder exports or
//! the current `WorldMeta`. New worlds look for it in the assets (`assets/content/world.ron`
//! or `assets/content/world-builder.ron`, including `assets/content/rustcraft/`), and copy its
//! chunks and metadata into the new world's folder. Without one, new worlds use the normal
//! generated world.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use shared::players::game_mode::GameMode;
use shared::world::hostiles::Difficulty;
use shared::world::meta::{write_atomically, write_meta, WorldMeta, WORLD_FILE};
use shared::world::{WorldGenSettings, WorldPreset, WorldSeed};
use shared::NEW_WORLD_TIME;

use super::chunk_files::{write_chunk, CHUNKS_DIR};
use super::format::{WorldData, WORLD_BUILDER_EXPORT_FILE, WORLD_BUILDER_WORLD};

/// The names a static world template may have in the assets or their content folder: a world
/// plan in JSON (`docs/reference/world-mcp.md`), or an export of the world builder in RON.
const TEMPLATE_NAMES: [&str; 3] = ["world.plan.json", "world.ron", "world-builder.ron"];

/// The folders of the assets where a template is looked for, in order.
fn template_places(assets: &Path) -> [PathBuf; 3] {
    [
        assets.join("content"),
        assets.join("content/rustcraft"),
        assets.to_path_buf(),
    ]
}

/// The first template file found in `assets` or its content folders.
pub fn find_template(assets: &Path) -> Option<PathBuf> {
    template_places(assets)
        .into_iter()
        .flat_map(|folder| TEMPLATE_NAMES.map(|name| folder.join(name)))
        .find(|path| path.is_file())
}

/// Parses a template: a world plan in JSON (text starting with `{`), or the single-file
/// `WorldData` the builder writes or a current `WorldMeta`, completed with the names of the
/// content so that the numbers of its blocks, items and mobs are read as those of this game
/// (`normalize_template`).
fn parse_template(contents: &str) -> Result<WorldData, String> {
    if contents.trim_start().starts_with('{') {
        let plan = shared::world::WorldPlan::from_json(contents)?;
        return world_from_plan(&plan);
    }
    let world = if let Ok(world) = ron::from_str::<WorldData>(contents) {
        world
    } else {
        ron::from_str::<WorldMeta>(contents)
            .map(WorldData::from)
            .map_err(|err| format!("not a world template ({err})"))?
    };
    Ok(normalize_template(world))
}

/// Compiles a world plan into a `WorldData`: its chunks, dummies, access marks and rules, in a
/// Void world with the names of the current content so that the export carries them.
fn world_from_plan(plan: &shared::world::WorldPlan) -> Result<WorldData, String> {
    let planned = shared::world::compile_plan(plan)?;
    let mut meta = builder_meta();
    meta.name = plan.name.trim().to_string();
    if meta.name.is_empty() {
        meta.name = "World".to_string();
    }
    meta.game_mode = GameMode::Creative;
    let content = shared::content::content();
    meta.block_names = Some(content.block_names.clone());
    meta.item_names = Some(content.item_names.clone());
    meta.mob_names = Some(content.mob_names.clone());
    let mut world = WorldData::from(meta);
    world.map = planned.map;
    world.places.dummies = planned.dummies;
    world.places.access = planned.access;
    world.places.rules = planned.rules;
    Ok(world)
}

/// Completes a template read from a file: an export made before templates carried the names of
/// the content holds block numbers in the order of the game's content, so the current names are
/// filled in (without them every block of a modern export read as `BlockId::Debug`, the block of
/// letters F/L/T). The marks and the rules are cleaned, and so are the dummies.
fn normalize_template(mut world: WorldData) -> WorldData {
    let content = shared::content::content();
    if world.block_names.is_none() {
        world.block_names = Some(content.block_names.clone());
    }
    if world.item_names.is_none() {
        world.item_names = Some(content.item_names.clone());
    }
    if world.mob_names.is_none() {
        world.mob_names = Some(content.mob_names.clone());
    }
    world.places.access = world.places.access.clone().sanitized();
    world.places.rules = shared::world::sanitize_rules(world.places.rules.clone());
    world.places.rule_state.clear();
    world.places.dummies = world
        .places
        .dummies
        .into_iter()
        .map(|(at, dummy)| (at, dummy.sanitized()))
        .collect();
    world
}

fn io_error(err: impl std::fmt::Display) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, err.to_string())
}

/// Writes the static template `contents` into the new world folder `folder` named `name`: its
/// chunks, its metadata and what stands in it that is not a block (the dummies, the signs, the
/// access marks and the rulebook). The builder's Creative mode becomes Practice, the mode of a
/// built world: no health nor hunger, no attacks, and only the blocks marked for breaking and
/// for placing.
pub fn install_template(folder: &Path, name: &str, contents: &str) -> io::Result<()> {
    let world = parse_template(contents).map_err(io_error)?;
    let mut meta = WorldMeta::from(&world);
    meta.name = name.to_string();
    meta.game_mode = if meta.game_mode == GameMode::Creative {
        GameMode::Practice
    } else {
        meta.game_mode
    };
    if !world.map.is_empty() {
        let chunks_dir = folder.join(CHUNKS_DIR);
        fs::create_dir_all(&chunks_dir)?;
        for (chunk_pos, chunk) in &world.map {
            write_chunk(&chunks_dir, *chunk_pos, chunk)
                .map_err(|err| io::Error::new(err.kind(), format!("chunk {chunk_pos}: {err}")))?;
        }
    }
    world.places.save(Some(folder));
    write_meta(folder, &meta).map_err(io_error)
}

/// Creates the world `name` in `saves`, using the static template in `assets` when there is
/// one. Returns whether a template was used.
pub fn create_world_from_template(saves: &Path, name: &str, assets: &Path) -> io::Result<bool> {
    let Some(template) = find_template(assets) else {
        return Ok(false);
    };
    let contents = fs::read_to_string(&template)?;
    let folder = saves.join(name);
    install_template(&folder, name, &contents)?;
    Ok(true)
}

/// The metadata of the fresh world-builder world: an empty Void world in Creative.
pub fn builder_meta() -> WorldMeta {
    let mut generation = WorldGenSettings::default();
    generation.preset = WorldPreset::Void;
    generation.villages = false;
    generation.dungeons = false;
    generation.deep = false;
    generation.round = false;
    let mut meta = WorldMeta::new(
        WORLD_BUILDER_WORLD.to_string(),
        WorldSeed(42),
        NEW_WORLD_TIME,
        HashMap::new(),
    );
    meta.generation = generation;
    meta.game_mode = GameMode::Creative;
    meta.difficulty = Difficulty::Peaceful;
    meta
}

/// Makes the world-builder world empty again: its folder, and its metadata. Called when the
/// game starts with `--world-builder`; the server adds the single block under the spawn.
pub fn reset_world_builder(saves: &Path) -> io::Result<PathBuf> {
    let folder = saves.join(WORLD_BUILDER_WORLD);
    match fs::remove_dir_all(&folder) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    fs::create_dir_all(&folder)?;
    write_meta(&folder, &builder_meta()).map_err(io_error)?;
    Ok(folder)
}

/// Loads the world or template in `source` into the world-builder world: its chunks, its
/// metadata (in Creative) and its places (dummies, access marks, rules...). The builder world is
/// made again first, as `reset_world_builder` does.
pub fn reset_world_builder_from(saves: &Path, source: &Path) -> io::Result<PathBuf> {
    let contents = fs::read_to_string(source)?;
    let world = parse_template(&contents).map_err(io_error)?;
    let folder = saves.join(WORLD_BUILDER_WORLD);
    match fs::remove_dir_all(&folder) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(err),
    }
    fs::create_dir_all(&folder)?;
    if !world.map.is_empty() {
        let chunks_dir = folder.join(CHUNKS_DIR);
        fs::create_dir_all(&chunks_dir)?;
        for (chunk_pos, chunk) in &world.map {
            write_chunk(&chunks_dir, *chunk_pos, chunk)
                .map_err(|err| io::Error::new(err.kind(), format!("chunk {chunk_pos}: {err}")))?;
        }
    }
    let mut meta = WorldMeta::from(&world);
    meta.name = WORLD_BUILDER_WORLD.to_string();
    meta.game_mode = GameMode::Creative;
    write_meta(&folder, &meta).map_err(io_error)?;
    world.places.save(Some(&folder));
    Ok(folder)
}

/// Writes the current world of the builder as a static template RON to `path`: only the chunks
/// that hold blocks (the empty Void chunks are left out), with the template's blocks, names,
/// metadata and places: the dummies with their skins, animations and texts, the signs, the
/// block access marks and the rules of the rulebook.
pub fn export_template(
    world_map: &crate::solo::world::data::ServerWorldMap,
    seed: WorldSeed,
    generation: WorldGenSettings,
    tick: u64,
    path: &Path,
) -> io::Result<()> {
    let mut meta = WorldMeta::new(
        "world".to_string(),
        seed,
        tick,
        super::save::saved_mobs(&world_map.mobs),
    );
    meta.generation = generation;
    meta.difficulty = world_map.difficulty;
    meta.game_mode = GameMode::Creative;
    meta.boss_defeated = world_map.boss.defeated;
    meta.guardians_defeated = world_map.guardians.to_saved();
    meta.unborn = world_map.unborn.to_saved();
    meta.ziplines = world_map.chunks.ziplines().iter().copied().collect();
    meta.power_lines = world_map.chunks.power_lines().iter().copied().collect();
    meta.tracks = world_map.chunks.tracks().to_map();
    meta.trains = world_map.trains.to_saved();
    meta.dropped_items = world_map.dropped_items.to_saved();
    meta.manifest = world_map.manifest.clone();
    // The numbers of the chunks are those of this process's content: the template carries its
    // names so that another run reads them as the same blocks, items and mobs. Without them
    // an export read every block as `BlockId::Debug`.
    let content = shared::content::content();
    meta.block_names = Some(content.block_names.clone());
    meta.item_names = Some(content.item_names.clone());
    meta.mob_names = Some(content.mob_names.clone());

    let map: HashMap<bevy::math::IVec3, shared::world::Chunk> = world_map
        .chunks
        .chunk_positions()
        .filter_map(|pos| {
            let chunk = world_map.chunks.chunk(pos)?;
            if chunk.is_empty() {
                return None;
            }
            let chunk = super::ether::without_ether_slabs(chunk);
            let chunk = crate::solo::spells::without_conjured(chunk, pos, world_map);
            Some((pos, chunk))
        })
        .collect();
    let mut world = WorldData::from(meta);
    world.map = map;
    world.places = world_map.places.clone();
    world.places.access = world_map.chunks.access().clone();
    // A template starts with a fresh rulebook: the checkpoint belongs to the world it was
    // played in, not to the template.
    world.places.rule_state.clear();
    let text = ron::ser::to_string_pretty(&world, ron::ser::PrettyConfig::new())
        .map_err(|err| io::Error::other(err.to_string()))?;
    write_atomically(path, text.as_bytes())
}

/// The default file name of an exported template in the game folder.
pub const EXPORT_FILE: &str = WORLD_BUILDER_EXPORT_FILE;

/// The `world.ron` name, kept here for callers that only need the constant.
pub const WORLD_META_FILE: &str = WORLD_FILE;

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::IVec3;
    use shared::world::{global_block_to_chunk_pos, BlockData, BlockDirection, BlockId, Chunk};

    fn read_meta(folder: &Path) -> WorldMeta {
        let contents = fs::read_to_string(folder.join(WORLD_FILE)).unwrap();
        ron::from_str(&contents).unwrap()
    }

    fn a_template() -> String {
        let mut chunk = Chunk::new();
        let pos = IVec3::new(0, 64, 0);
        chunk.set(
            pos - global_block_to_chunk_pos(&pos) * 16,
            BlockData::new(BlockId::Stone, BlockDirection::Front),
        );
        let mut world = WorldData::from(builder_meta());
        world.map.insert(global_block_to_chunk_pos(&pos), chunk);
        ron::ser::to_string_pretty(&world, Default::default()).unwrap()
    }

    #[test]
    fn a_template_restores_its_chunks_and_a_standard_game_mode() {
        let folder = tempfile::tempdir().unwrap();
        let world = folder.path().join("Nouveau");
        fs::create_dir(&world).unwrap();
        install_template(&world, "Nouveau", &a_template()).unwrap();

        let meta = read_meta(&world);
        assert_eq!(meta.name, "Nouveau");
        assert_eq!(meta.game_mode, GameMode::Practice);
        assert_eq!(meta.generation.preset, WorldPreset::Void);
        let chunks = world.join(CHUNKS_DIR);
        let files: Vec<_> = fs::read_dir(chunks).unwrap().collect();
        assert_eq!(files.len(), 1);
    }

    #[test]
    fn a_template_is_found_in_the_assets_and_its_content_folder() {
        for place in ["", "content", "content/rustcraft"] {
            let assets = tempfile::tempdir().unwrap();
            let folder = assets.path().join(place);
            fs::create_dir_all(&folder).unwrap();
            assert_eq!(find_template(assets.path()), None);
            fs::write(folder.join("world-builder.ron"), "{}").unwrap();
            assert_eq!(
                find_template(assets.path()),
                Some(folder.join("world-builder.ron"))
            );
            fs::remove_file(folder.join("world-builder.ron")).unwrap();
            fs::write(folder.join("world.ron"), "{}").unwrap();
            assert_eq!(find_template(assets.path()), Some(folder.join("world.ron")));
        }
    }

    #[test]
    fn a_new_world_is_made_from_the_template_when_there_is_one() {
        let folder = tempfile::tempdir().unwrap();
        let saves = folder.path().join("saves");
        let assets = folder.path().join("assets");
        fs::create_dir_all(assets.join("content")).unwrap();
        fs::write(assets.join("content/world-builder.ron"), a_template()).unwrap();

        assert!(create_world_from_template(&saves, "Nouveau", &assets).unwrap());
        assert_eq!(read_meta(&saves.join("Nouveau")).name, "Nouveau");
    }

    #[test]
    fn the_sets_city_plan_compiles_with_known_blocks_and_parsing_rules() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/content/world.plan.json");
        let contents = fs::read_to_string(path).unwrap();
        let world = parse_template(&contents).unwrap();
        assert!(!world.map.is_empty());
        assert!(!world.places.dummies.is_empty());
        assert!(!world.places.access.is_empty());
        assert!(!world.places.rules.is_empty());
        for rule in &world.places.rules {
            shared::world::parse(&rule.source)
                .unwrap_or_else(|err| panic!("rule {} does not parse: {err}", rule.id));
        }
        assert_eq!(world.game_mode, GameMode::Creative);
    }

    #[test]
    fn the_builder_world_is_an_empty_void_world_in_creative() {
        let folder = tempfile::tempdir().unwrap();
        let saves = folder.path().join("saves");
        let world = reset_world_builder(&saves).unwrap();
        let meta = read_meta(&world);
        assert_eq!(meta.name, WORLD_BUILDER_WORLD);
        assert_eq!(meta.game_mode, GameMode::Creative);
        assert_eq!(meta.generation.preset, WorldPreset::Void);
        assert!(!meta.generation.round);
        // a second start wipes what the builder made before
        fs::write(world.join("leftover"), "x").unwrap();
        reset_world_builder(&saves).unwrap();
        assert!(!world.join("leftover").exists());
    }
}
