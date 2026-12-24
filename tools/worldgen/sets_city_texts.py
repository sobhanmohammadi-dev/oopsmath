"""The English texts of the Sets City math missions.

tools/worldgen/sets_city.py turns them into the five-language maps of the dummies, panels and
rules. tools/worldgen/translate_sets_city.py fills sets_city_i18n.json with French, Portuguese,
Persian and Arabic; the game falls back to English for a text that is missing.
"""

EN = {
    # Common
    "btn_got": "Got it",
    "btn_continue": "Continue",
    # Stage 1: what is a set
    "s1_title": "Mission 1: What Is a Set?",
    "s1_brief": (
        "A set is a well-defined collection of objects. A clear rule decides what belongs. "
        "Here Set W is the wood blocks. The crate has wood blocks and blocks that are not wood. "
        "Break blocks, then place only the blocks of W on the green cells. "
        "Blocks like cobblestone and sand are not wood, so they are not elements of W."
    ),
    "s1_dummy": "Mission 1: Set W = the wood blocks in the crate. Place only the wood blocks on the green cells.",
    "s1_wrong": "That block is not wood, so it is not in W. A set is well defined: we know exactly what belongs.",
    "s1_done_title": "Well done: W is a set",
    "s1_done": (
        "W = {oak_planks, oak_log}. The rule 'wood blocks' is clear, so every object either "
        "belongs to W or does not. That makes W a well-defined set."
    ),
    # Stage 2: elements
    "s2_title": "Mission 2: Elements of a Set",
    "s2_brief": (
        "The elements of a set are the objects inside it. Set E is the three blocks in the crate. "
        "Break every block of the crate and place all three on the green cells. List each element once."
    ),
    "s2_dummy": "Mission 2: The crate holds the elements of Set E. Break all 3 blocks and place them on the green cells.",
    "s2_done_title": "E has three elements",
    "s2_done": (
        "E = {oak_planks, cobblestone, sand}. The three blocks in the crate are the elements of E. "
        "A set is written with braces { } and each element is listed once."
    ),
    # Stage 3: order does not matter
    "s3_title": "Mission 3: Order Does Not Matter",
    "s3_brief": (
        "Put the three blocks from the crate in the green row, in any order. "
        "Then move the same three blocks to the blue row in a different order. "
        "Watch: the set stays the same."
    ),
    "s3_dummy": "Mission 3: Fill the green row in any order. Then move the same 3 blocks to the blue row in another order.",
    "s3_mid": "Good! Changing the order of the elements does not make a new set. Move the same 3 blocks to the blue row now.",
    "s3_done_title": "Same set, new order",
    "s3_done": (
        "{oak_planks, cobblestone, hewn_stone} and {hewn_stone, oak_planks, cobblestone} are the same set. "
        "The order of the elements does not matter."
    ),
    # Stage 4: no duplicates
    "s4_title": "Mission 4: No Duplicates",
    "s4_brief": (
        "Set U = {oak_planks, cobblestone}. The crate has extra oak planks. Build U in the green tray. "
        "A set cannot contain the same element twice: if you place two oak planks, the game warns you."
    ),
    "s4_dummy": "Mission 4: Build U = {oak_planks, cobblestone} in the green tray. You have extra oak planks. Should a set repeat an element?",
    "s4_dup_title": "Duplicates are not allowed",
    "s4_dup": (
        "A set cannot contain duplicates: each element is unique. Two oak_planks count as one element, not two. "
        "Remove the extra oak_planks and place one cobblestone instead."
    ),
    "s4_done_title": "U is a set",
    "s4_done": (
        "U = {oak_planks, cobblestone}. Every element is unique. "
        "{oak_planks, oak_planks} has the same elements as {oak_planks}, so repeated elements count once."
    ),
    # Stage 5: rearranging
    "s5_title": "Mission 5: Rearranging the Same Set",
    "s5_brief": (
        "Set S has three elements on the red pads: oak_planks, cobblestone and hewn_stone. "
        "Move the same three blocks to the green tray in another order. "
        "Rearranging the elements does not create a new set."
    ),
    "s5_dummy": "Mission 5: Move the 3 blocks from the red pads to the green tray in a different order. Is it a new set?",
    "s5_done_title": "Still the same set",
    "s5_done": (
        "You only moved the elements of S. A set is not about order: "
        "S = {oak_planks, cobblestone, hewn_stone} before and after. Rearranging does not create a different set."
    ),
    # Stage 6: unique and well defined
    "s6_title": "Mission 6: Unique and Well Defined",
    "s6_brief": (
        "Set M is the rock blocks in the crate, and only those. The crate has cobblestone, hewn_stone, "
        "oak_planks and sand. Build M in the green tray: keep each element once, and leave out blocks that are not rock."
    ),
    "s6_dummy": "Mission 6: Build M = the rock blocks in the crate. sand and oak_planks are not rock. Keep each element unique.",
    "s6_wrong": "That block is not a rock block, so it is not in M. A well-defined set has a clear rule about what belongs.",
    "s6_dup": "A set has no duplicates. Keep only one cobblestone and one hewn_stone.",
    "s6_done_title": "You know the properties of a set",
    "s6_done": (
        "M = {cobblestone, hewn_stone}. You used a clear rule to choose elements, kept each element unique, "
        "and ignored order. A set is well defined, has no duplicates, and its order does not matter."
    ),
    # Stage 7: membership gate
    "s7_title": "Mission 7: Membership and the Gate",
    "s7_brief": (
        "The warehouse holds Set R = {oak_planks, oak_log}. The gate opens when you carry both oak_planks "
        "and oak_log and no stone: stone is not in R, so stone ∉ R. Blocks left over from earlier missions "
        "do not close the gate. Put the stone back on the marked shelf, then pass the gate and place "
        "both wood blocks on the green cells inside."
    ),
    "s7_dummy": "Mission 7: Set R = {oak_planks, oak_log}. Carry oak_planks and oak_log, and no stone: stone ∉ R, so put it back.",
    "s7_gate_wrong_title": "The gate is closed",
    "s7_gate_wrong": (
        "You carry stone. Stone does not belong to R = {oak_planks, oak_log}: stone ∉ R. "
        "The gate stays closed until you put the stone back on the marked shelf and carry both oak_planks "
        "and oak_log. Other blocks do not close it."
    ),
    "s7_gate_open": "The gate opens: you carry oak_planks and oak_log, and no stone.",
    "s7_done_title": "R and its members",
    "s7_done": (
        "You passed the gate with members of R and placed them inside. oak_planks ∈ R and oak_log ∈ R: "
        "they belong to R. stone ∉ R: it does not belong to R."
    ),
    # Stage 8: choose a member
    "s8_title": "Mission 8: Choose a Member",
    "s8_brief": (
        "Set R = {oak_planks, oak_log}. A panel asks you to choose a block. To pass, choose a block that belongs to R. "
        "If you choose a block outside R, the panel closes and asks again. Then place your block on the green cell."
    ),
    "s8_dummy": "Mission 8: R = {oak_planks, oak_log}. Choose a block of R in the panel, then place it on the green cell.",
    "s8_choose_title": "Choose a block in R",
    "s8_choose_body": "Which block belongs to R = {oak_planks, oak_log}? Choose a member of R. A wrong choice asks again.",
    "s8_after": "Good choice: that block belongs to R. Place it on the green cell.",
    "s8_done_title": "You chose an element of R",
    "s8_done": (
        "The block you chose belongs to R: it is an element of R, written block ∈ R. "
        "A block outside R, such as sand or cobblestone, is not an element of R: sand ∉ R."
    ),
    # Stage 9: symbols in and not in
    "s9_title": "Mission 9: The Symbols ∈ and ∉",
    "s9_brief": (
        "x ∈ S means x belongs to set S. x ∉ S means x does not belong to set S. "
        "Read the two statements in this room. Only one is true. Break the gold block, then place the gold token "
        "on the tray under the true statement."
    ),
    "s9_dummy": "Mission 9: Only one statement is true. Put the gold token in the tray under the true statement.",
    "s9_state_a": "Statement A: cobblestone ∈ {cobblestone, sand}. Is this true?",
    "s9_state_b": "Statement B: oak_log ∈ {oak_planks, sand}. Is this true?",
    "s9_wrong": (
        "Not that tray. oak_log is not in {oak_planks, sand}, so oak_log ∉ {oak_planks, sand}: Statement B is false, "
        "so the other tray is true. cobblestone belongs to {cobblestone, sand}: cobblestone ∈ {cobblestone, sand}."
    ),
    "s9_done_title": "∈ means belongs to",
    "s9_done": (
        "Statement A is true: cobblestone ∈ {cobblestone, sand}. Statement B is false: oak_log ∉ {oak_planks, sand}. "
        "Use ∈ when an element belongs to a set, and ∉ when it does not."
    ),
    # Stage 10: subsets, collection and button
    "s10_title": "Mission 10: Subsets",
    "s10_brief": (
        "C is the big collection on the shelf: {oak_planks, oak_log, cobblestone, hewn_stone}. "
        "A is the set {oak_planks, oak_log, cobblestone} in the crate. Put A in the green tray, then break the gold "
        "block to press the button and check if every element of A is also in C."
    ),
    "s10_dummy": "Mission 10: Put A = {oak_planks, oak_log, cobblestone} in the green tray. Break the gold button to check A ⊆ C.",
    "s10_wrong": "sand is not in A and not in C. A must contain exactly the elements of A.",
    "s10_done_title": "A is a subset of C",
    "s10_done": (
        "A = {oak_planks, oak_log, cobblestone} and C = {oak_planks, oak_log, cobblestone, hewn_stone}. "
        "Every element of A is also an element of C, so A is a subset of C, written A ⊆ C."
    ),
    # Stage 11: subsets, house inside house
    "s11_title": "Mission 11: A Small House in a Big House",
    "s11_brief": (
        "The floor lines show a big house and, inside it, a small house marked with green cells. "
        "Build the small house inside the big house: put 3 oak_planks and 2 oak_log on the green cells. "
        "Every block of the small house must lie inside the big house."
    ),
    "s11_dummy": "Mission 11: Build the small house inside the big house: 3 oak_planks and 2 oak_log on the green cells.",
    "s11_done_title": "The small set is inside the big set",
    "s11_done": (
        "The blocks of the small house are inside the big house: every element of the small set is also in the big set. "
        "That is a subset. The small house's set is a subset of the big house's set."
    ),
    # Stage 12: subsets true or false
    "s12_title": "Mission 12: Subset or Not?",
    "s12_brief": (
        "C = {oak_planks, oak_log, cobblestone}. A ⊆ C means every element of A is in C. "
        "Read the two statements. Only one is true. Break the gold block, then put the gold token in the tray "
        "under the true statement."
    ),
    "s12_dummy": "Mission 12: Only one statement is true. Put the gold token under the true subset statement.",
    "s12_state_a": "Statement A: {oak_planks, oak_log} ⊆ C.",
    "s12_state_b": "Statement B: {cobblestone, sand} ⊆ C.",
    "s12_wrong": (
        "Not that tray. C has no sand, so sand ∉ C. {cobblestone, sand} is not a subset of C: it has an element "
        "that is not in C. The other statement is true: every element of {oak_planks, oak_log} is in C."
    ),
    "s12_done_title": "⊆ means is a subset of",
    "s12_done": (
        "{oak_planks, oak_log} ⊆ C is true: every element of the first set is an element of C. "
        "{cobblestone, sand} ⊆ C is false because sand ∉ C. The symbol ⊆ means 'is a subset of'."
    ),
    # Stage 13: build a subset
    "s13_title": "Mission 13: Build Your Own Subset",
    "s13_brief": (
        "B is the big set on the shelf: {oak_planks, oak_log, cobblestone, hewn_stone}. "
        "Build any set A with exactly 2 different elements from B on the green cells. "
        "A block that is not in B, or a repeated element, does not make a valid subset."
    ),
    "s13_dummy": "Mission 13: Build a set A of exactly 2 different blocks from B = {oak_planks, oak_log, cobblestone, hewn_stone}.",
    "s13_wrong": "sand is not in B, so sand ∉ B. A set with sand is not a subset of B.",
    "s13_dup": "A set has no duplicates. Choose 2 different elements of B.",
    "s13_done_title": "A ⊆ B",
    "s13_done": (
        "Every element you chose is in B, so your set A is a subset of B: A ⊆ B. "
        "You can build many subsets of B by choosing different elements of B."
    ),
    # Stage 14: intersection circles
    "s14_title": "Mission 14: Intersection and the Purple Overlap",
    "s14_brief": (
        "The floor shows two overlapping circles. Set A = {oak_planks, cobblestone, sand}; "
        "Set B = {cobblestone, sand, hewn_stone}. Sort the 4 blocks from the crate: blocks only in A go in the A circle, "
        "blocks only in B in the B circle, and blocks in both sets go on the purple overlap."
    ),
    "s14_dummy": "Mission 14: Sort blocks into A only, B only, and both. A = {oak_planks, cobblestone, sand}; B = {cobblestone, sand, hewn_stone}.",
    "s14_wrong": (
        "That block is in the wrong area. Blocks in both sets go on the purple overlap. "
        "Blocks only in A go in the A circle, and blocks only in B go in the B circle."
    ),
    "s14_done_title": "The purple overlap is A ∩ B",
    "s14_done": (
        "A = {oak_planks, cobblestone, sand}; B = {cobblestone, sand, hewn_stone}. The blocks in both sets are "
        "cobblestone and sand: A ∩ B = {cobblestone, sand}. The intersection contains the elements common to both sets."
    ),
    # Stage 15: choose a common element
    "s15_title": "Mission 15: Find a Common Element",
    "s15_brief": (
        "Set A and Set B are displayed on the shelves. A panel asks you to choose a block that is in both sets: "
        "an element of A ∩ B. A wrong choice closes the panel and asks again. Then place your block on the purple overlap cell."
    ),
    "s15_dummy": "Mission 15: Choose a block that is in both Set A and Set B: a member of the intersection A ∩ B.",
    "s15_choose_title": "Choose an element of A ∩ B",
    "s15_choose_body": (
        "Which block is in both sets? A = {oak_planks, cobblestone, hewn_stone, sand}; "
        "B = {cobblestone, sand, oak_log}. A wrong choice asks again."
    ),
    "s15_after": "Good choice: it is in both sets. Place it on the purple overlap cell.",
    "s15_done_title": "An element of the intersection",
    "s15_done": (
        "Your block is in A and in B, so it belongs to A ∩ B. A ∩ B = {cobblestone, sand}. "
        "The intersection is the set of elements that are in both sets."
    ),
    # Stage 16: compute intersection
    "s16_title": "Mission 16: Compute A ∩ B",
    "s16_brief": (
        "Set A = {oak_planks, cobblestone, hewn_stone, sand}; Set B = {cobblestone, hewn_stone, oak_log}. "
        "Build A ∩ B on the purple cells: place exactly the blocks that are in both A and B. "
        "Blocks that are only in one set do not belong there."
    ),
    "s16_dummy": "Mission 16: Put A ∩ B on the purple cells. A = {oak_planks, cobblestone, hewn_stone, sand}; B = {cobblestone, hewn_stone, oak_log}.",
    "s16_wrong": "That block is only in one of the sets, so it is not in A ∩ B. The intersection holds elements that are in both A and B.",
    "s16_done_title": "A ∩ B = {cobblestone, hewn_stone}",
    "s16_done": (
        "A ∩ B = {cobblestone, hewn_stone}. cobblestone and hewn_stone are in A and in B; "
        "oak_planks and sand are only in A, and oak_log is only in B. The symbol ∩ means intersection."
    ),
    # Stage 17: union of two warehouses
    "s17_title": "Mission 17: Union of Two Warehouses",
    "s17_brief": (
        "Warehouse A = {oak_planks, oak_log, cobblestone}; Warehouse B = {oak_planks, hewn_stone, cobblestone}. "
        "Move all blocks to the green union tray, each unique block once. oak_planks and cobblestone appear in both "
        "warehouses, but a set lists a repeated element once. Put extra copies in the repeated-elements crate."
    ),
    "s17_dummy": "Mission 17: Move all blocks from both warehouses to the green tray, each unique block once. Extra copies go in the repeated-elements crate.",
    "s17_dup_title": "No duplicates in a set",
    "s17_dup": (
        "A set cannot contain duplicates. A ∪ B has each unique element once: oak_planks appears in both warehouses, "
        "but in the union it is counted once. Put the extra copy in the repeated-elements crate."
    ),
    "s17_done_title": "A ∪ B has every unique element",
    "s17_done": (
        "A ∪ B = {oak_planks, oak_log, cobblestone, hewn_stone}. The union contains every element of A and every "
        "element of B. Repeated elements are counted once, so the two extra copies go in the repeated-elements crate."
    ),
    # Stage 18: union of three sets
    "s18_title": "Mission 18: Union of Three Sets",
    "s18_brief": (
        "Three crates hold three sets: A = {oak_planks, oak_log}; B = {oak_log, hewn_stone}; C = {hewn_stone, sand}. "
        "Move all blocks to the green union tray, one of each unique block, and put extra copies in the repeated-elements crate."
    ),
    "s18_dummy": "Mission 18: Build A ∪ B ∪ C in the green tray, each unique block once. Put extra copies in the repeated-elements crate.",
    "s18_dup_title": "No duplicates in a set",
    "s18_dup": (
        "A set has no duplicates. A ∪ B ∪ C lists each unique element once. "
        "Remove the repeated block from the union tray and put the extra copy in the repeated-elements crate."
    ),
    "s18_done_title": "The union lists each element once",
    "s18_done": (
        "A ∪ B ∪ C = {oak_planks, oak_log, hewn_stone, sand}. The union contains all elements of the three sets, "
        "and the repeated elements oak_log and hewn_stone are counted once."
    ),
    # Stage 19: missing element of a union
    "s19_title": "Mission 19: The Missing Element of a Union",
    "s19_brief": (
        "A = {oak_planks, hewn_stone}; B = {hewn_stone, sand}. The display tray shows part of A ∪ B: hewn_stone and sand. "
        "A panel asks you to choose the block of A ∪ B that is missing from the tray. Then place your block on the green cell."
    ),
    "s19_dummy": "Mission 19: A = {oak_planks, hewn_stone}; B = {hewn_stone, sand}. Choose the missing element of A ∪ B.",
    "s19_choose_title": "Choose the missing element",
    "s19_choose_body": (
        "A ∪ B contains oak_planks, hewn_stone and sand. The tray already shows hewn_stone and sand. "
        "Which block is missing from A ∪ B?"
    ),
    "s19_after": "Correct. Place the block on the green cell to complete the union.",
    "s19_done_title": "A ∪ B is complete",
    "s19_done": (
        "A ∪ B = {oak_planks, hewn_stone, sand}. hewn_stone is shared by A and B and appears once; "
        "oak_planks comes from A and sand from B. The union has all three unique elements."
    ),
    # Stage 20: union of four sets
    "s20_title": "Mission 20: Union of Four Sets",
    "s20_brief": (
        "Four crates hold A = {oak_planks, cobblestone}; B = {cobblestone, hewn_stone}; "
        "C = {hewn_stone, oak_log}; D = {oak_log, sand}. Move every block to the green union tray, each unique block once, "
        "and put the extra copies in the repeated-elements crate."
    ),
    "s20_dummy": "Mission 20: Build A ∪ B ∪ C ∪ D in the green tray. Each unique block once; extra copies go in the repeated-elements crate.",
    "s20_dup_title": "No duplicates in a set",
    "s20_dup": (
        "A set has no duplicates. However many sets you join, the union lists each unique element once. "
        "Put the extra copy in the repeated-elements crate."
    ),
    "s20_done_title": "A ∪ B ∪ C ∪ D",
    "s20_done": (
        "A ∪ B ∪ C ∪ D = {oak_planks, cobblestone, hewn_stone, oak_log, sand}. The union contains every element "
        "of all four sets, and each repeated element is counted only once."
    ),
    # Stage 21: difference, two farms
    "s21_title": "Mission 21: Alex's Farm and Emily's Farm",
    "s21_brief": (
        "Inspect both farms. Each farm has its own set of products. The yellow area is the answer zone. "
        "Step into the yellow area to get the task. Then take blocks from the crate and place your answer "
        "on the green cells inside the yellow area."
    ),
    "s21_dummy": "Mission 21: Inspect Alex's farm and Emily's farm. Then step into the yellow area to read the task.",
    "s21_alex": "Alex's farm products: pumpkins (orange wool), apples (red wool), grapes (purple wool), cabbages (green wool).",
    "s21_emily": "Emily's farm products: grapes (purple wool), cabbages (green wool), wheat (yellow wool).",
    "s21_task_title": "Alex's products, except Emily's",
    "s21_task_body": (
        "Display all of Alex's products, except for the resources that are also available on Emily's farm. "
        "Put exactly those blocks on the green cells in the yellow area."
    ),
    "s21_wrong": (
        "That product is also on Emily's farm, so it is in Alex's set and in Emily's set. Remove it from the difference. "
        "The answer is in Alex's set but not in Emily's set."
    ),
    "s21_done_title": "Alex \\ Emily",
    "s21_done": (
        "Alex \\ Emily = {orange_wool, red_wool}: pumpkins and apples. They are Alex's products that are not on Emily's farm. "
        "The difference A \\ B contains the elements of A that are not in B."
    ),
    # Stage 22: compute difference
    "s22_title": "Mission 22: Compute A \\ B",
    "s22_brief": (
        "Set A = {oak_planks, cobblestone, hewn_stone, sand}; Set B = {cobblestone, hewn_stone, oak_log}. "
        "Build A \\ B on the green cells: place the blocks that are in A and not in B."
    ),
    "s22_dummy": "Mission 22: Build A \\ B on the green cells. A = {oak_planks, cobblestone, hewn_stone, sand}; B = {cobblestone, hewn_stone, oak_log}.",
    "s22_wrong": (
        "That block is in B, so it is removed from A \\ B. oak_log is not in A at all. "
        "A \\ B contains elements of A that are not in B."
    ),
    "s22_done_title": "A \\ B = {oak_planks, sand}",
    "s22_done": (
        "A \\ B = {oak_planks, sand}. Start with A and remove every element that is also in B: "
        "cobblestone and hewn_stone are removed. oak_log is in B but not in A, so it is not in A \\ B."
    ),
    # Stage 23: empty difference
    "s23_title": "Mission 23: The Empty Difference",
    "s23_brief": (
        "A = {oak_planks, cobblestone}; B = {oak_planks, cobblestone, hewn_stone}. Build A \\ B on the green tray. "
        "Test your answer: pick blocks from the crate and place them on the tray. "
        "The gold block is locked until you fill the tray. When you find that A \\ B has no elements, "
        "remove your test blocks and break the gold block to answer."
    ),
    "s23_dummy": "Mission 23: Build A \\ B on the green tray. Fill the tray to test your answer. If A \\ B is empty, remove the blocks and break the gold block.",
    "s23_wrong": (
        "A \\ B is empty: every element of A is also in B, so A ⊆ B. "
        "Remove the blocks from the tray, then break the gold block to answer."
    ),
    "s23_need_test_title": "Test the tray first",
    "s23_need_test": (
        "The gold block is locked until you test the tray. Pick a block from the crate and place it on the green tray: "
        "check whether it is in A and not in B. A = {oak_planks, cobblestone}; B = {oak_planks, cobblestone, hewn_stone}. "
        "Only after you fill the tray does the gold block break, so remove your test blocks and break the gold block to answer."
    ),
    "s23_done_title": "A \\ B = ∅",
    "s23_done": (
        "A \\ B = ∅, the empty set. Every element of A is also in B (A ⊆ B), so nothing remains when the elements "
        "of B are removed from A. The empty set has no elements and is written { } or ∅."
    ),
    # Graduation and city
    "grad_title": "Sets City complete!",
    "grad_body": (
        "You completed all 23 stages of Sets City. You learned that a set is well defined, has unique elements, "
        "and does not care about order. You used membership (∈, ∉), subsets (⊆), intersection (∩), union (∪) "
        "and difference (\\). The east gate is now open. Explore Sets City and review any lesson with the dummies."
    ),
    "grad_dummy": "Congratulations! You mastered sets. The east gate is open: explore Sets City.",
    "gallery_dummy": "Gallery of Sets. A set is a well-defined collection of unique elements. Order does not matter.",
    "city_welcome": "Welcome to Sets City! You finished the academy. Visit the market, the farms and the plaza.",
    "city_sign": "Sets City: where every element belongs.",
}
