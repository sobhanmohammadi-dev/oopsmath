# Run the arena of the bodies

The arena (`crates/client/src/solo/agent/brain/arena.rs`) plays whole games of survival with a body of
Claude, headless, on a world generated from a fixed seed: hostile mobs at night, hunger, death and
respawn, as for a player. Each challenge gives the body one goal (`brain::goal::Pursue`, what
`body_goal` starts) from an empty inventory, played through its brain as a body of Claude plays
it: its instincts first (it fights, flees, swims and eats by itself):

- `arena_a_first_pickaxe`: the first pickaxe that harvests stone, within a day;
- `arena_a_first_pickaxe_from_an_islet`: the same from the sandy islet out at sea the bench of
  /claude starts from (seed 20261214), no tree within a hundred blocks: the sea crossed, its
  Drowners lived through;
- `arena_a_stone_pickaxe_from_an_islet`: from the same islet, the pickaxe of the tier over the
  first (stone to mine, a table, sticks), within a day;
- `arena_a_field_from_nothing`: a crop farmed from nothing (a hoe, seeds, a field tilled,
  planted, waited for and reaped), within two days;
- `arena_a_diamond_from_nothing`: a diamond, within four days;
- `arena_three_nights`: three days and nights busy with a long goal, without dying.

```sh
just arena                       # every challenge, one after the other
just arena arena_three_nights    # one of them
```

Each challenge prints one line:

```
ARENA diamond: reached in 21734 ticks (0.9 days), 0 deaths, food 12, health 20, steps 16/16, last: goal reached: have 1 diamond
```

The challenges are ignored by the CI and freeze nothing: they tell how well the brain plays a real
world, and a change of the planner, the skills or the instincts is measured by running them before
and after. A challenge that is not met fails its test, with its line printed above.

The quick tests of the same code, in small worlds built for them, run with the others:
`cargo test -p server --lib brain::`. `brain::goal::tests::a_body_from_nothing_mines_a_diamond`
(ignored too) plays the diamond in a built world, with ore in every layer.
