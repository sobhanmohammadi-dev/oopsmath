# Add a block

A block is data: an entry in a `.ron` file of `assets/content/rustcraft/` and a texture. No Rust,
no protocol change and no build of the game. Every field is explained in
[docs/reference/content-format.md](../reference/content-format.md).

## 1. Write its entry

Add it to `blocks.ron`, or to a new `.ron` file in `assets/content/rustcraft/` (every `*.ron` of
the folder is read). Its name is snake_case, as commands write it:

```ron
(
    blocks: {
        "amber": (
            hardness: 1.5,
            tools: [Pickaxe],
            light: 6,
        ),
    },
)
```

That defines the block, its item and its drop: breaking it gives the item `amber`, and the item
places it. `like: "stone"` copies every field you leave out from another block.

Engine blocks that have a constant in `BlockId::ENGINE` in
`crates/shared/src/world/blocks.rs` take their name from that constant (for example `Sign` is
`"sign"`). A new data-only block needs no Rust change.

## 2. Give it a texture

The texture is named after the block in PascalCase: `amber` reads
`assets/graphics/base_textures/blocks/Amber.png`, 16x16. A block with a texture per face names
them with `faces: (top: ..., sides: ..., bottom: ...)`.

Before drawing a texture from scratch, look for one in the Pixel Perfection resource pack: see
"Where the textures come from" below. Draw one only when the pack has none.

## 3. Give it a recipe

```ron
(
    recipes: [
        (out: "amber", count: 2, shapeless: ["stone", "#wool"]),
    ],
)
```

Pattern recipes, smelting, fuel and tags are in the content format.

## 4. Check it and try it

```sh
just check-content        # names the file, key and reason for the first error
```

In a running game, content is watched and read again after a save, or at once with `/reload`.
`/give amber 64` hands you the block. An error leaves the game with the content it had and says
why.

## 5. Name it in every language

The language files are `assets/lang/en.ron`, `fr.ron` and `pt.ron`. Every language has the same
keys. Item names use the key `item.<Name>` where `<Name>` is the block's PascalCase name; English
is the fallback for other languages. Add your keys to all three files.

A change players can see adds a fragment to `changelog.d/`
([CONTRIBUTING.md](../../CONTRIBUTING.md#changelog-and-protocol)).

## Where the textures come from

Pixel Perfection (XSSheep's, kept up by Nova_Wostra):
https://github.com/NovaWostra/Pixel-Perfection-Chorus-Eddit

- Item textures are in `assets/minecraft/textures/item/`, block textures in
  `assets/minecraft/textures/block/`.
- In this repository they go in `assets/graphics/base_textures/items/` and
  `assets/graphics/base_textures/blocks/`, named after the content name in PascalCase.
- A block item uses the block texture of the same name, so it needs an item texture only when
  its icon differs.
- Check that the texture is 16x16. An animated block texture is a vertical strip of frames.
- Credit textures from the pack in `docs/ressources.txt`.

## Draw it with a generator

Textures, sounds, music, models and fonts drawn for this repository are made by scripts in
`tools/assetgen/`, one `generate_<target>.py` each: a texture touched by hand is lost when its
script runs again. The scripts form a [uv](https://docs.astral.sh/uv/) project
(`tools/assetgen/pyproject.toml`, `uv.lock`) with one command line, `assetgen`, which
`just assetgen` runs:

```sh
just assetgen list                  # targets and the files each writes
just assetgen list --kind texture   # texture, sound, music, model, font or icon
just assetgen run spawn_eggs        # runs tools/assetgen/generate_spawn_eggs.py
just assetgen run beds -- PATH      # arguments after `--` go to the script
just assetgen check                 # reports differences without running generators
```

`tools/assetgen/assetgen/manifest.toml` records what each target writes under `assets/`, its
`kind`, its `runner` (Python by default, or Blender for models), what it needs (`needs`, `uses`)
and notes. A new generator, or a new output of one, gets its entry there in the same commit.
`assetgen check` reads files only: it lists a listed file that is gone, a file in a folder owned
by generators that no target writes, a file written by two targets, and a target whose files are
all gone.
