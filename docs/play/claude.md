# Claude

In a single-player world, Claude can build with you, play beside you as a player, or take your
controls when you ask. It works when Claude Code is installed and signed in on your computer.

## Talking to it

- Type `/claude <message>` in chat, or press the key that talks to Claude (`.` by default):
  it opens Claude's drawer on the right, over the game, ready for text.
- The Claude button in the pause menu opens the same drawer.
- What you ask for is placed from where you stood and looked as you wrote it.
- `/claude` alone, F12, or the badge at the top right shows the threads: what each agent does,
  its plan, its pictures and what it cost, plus a field to write to it or stop it.

## What it builds

Claude hands work to agents, up to four at once. They act in your world as you: blocks,
commands, items, your inventory and what your hands do.

- They build shapes (domes, cones, pyramids, gable roofs), reshape terrain, lay roads, bridges
  and tunnels, grow woods, and build in the style of an existing building.
- They can see the land from afar and inspect their own builds for holes, floating blocks or
  stairs facing the wrong way.
- Each build is one step of `/undo`. They never move you unless you ask.
- Claude can propose a build as up to three variants shown as holograms. Choose with 1 to 3,
  accept with Enter, or refuse with Esc.
- Settings → Interface → "Claude in the world" hides the in-world markers.

## Playing with you or for you

- **With you**: ask Claude to join your world. It plays under the same rules as you.
- **For you**: ask it to play for you. A banner at the top says so; any key or click takes back
  control at once.

## What it keeps

- Its memory of a world: named places, your preferences, work under way and a journal of what
  its agents built, in `saves/<world>/claude/memory.md`.
- Its skills: scripts that worked, kept in `saves/<world>/claude/skills/` and
  `<game folder>/agent/skills/`.
- `agent/claude.json` in the game folder sets the models of Claude, its agents and the inspector,
  and can turn inspection off.

## For other programs

`/agent on` lets a program on your computer, such as Claude Code, act in your world as you while
you play: see where you are, read blocks, build, run commands and write in chat. `/agent off`,
or leaving the world, turns it off.
