---
kind: feature
area: world
---
The first map of the math game is **Sets City**: a city with a storage depot, Garage A for wood and Garage B for stone. Its first mission, written in Rasa, asks you to sort the blocks into sets: break the 6 oak planks and 6 stone blocks in storage and place every wood block in Garage A and every stone block in Garage B. Dummies and large panels tell you the mission and say when a block is in the wrong garage; a wooden pickaxe is given at the start, and the completion panel explains what a set is. The game loads a world plan JSON as a template and with `--world-builder world.plan.json`; the new `world-mcp` crate is an MCP server and command-line tool for building and editing world plans with an AI, and Rasa has the new `blocks.count` query for missions that count blocks in a box. The Journal now holds only the world map: the progress and Codex tabs are removed, and the Claude button is removed from the pause menu.
