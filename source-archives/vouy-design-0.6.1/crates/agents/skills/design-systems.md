Design systems

Look first: design_variables list, design_style list, design_component list. Use what is there. Add to it only when something is missing.
A new system, in this order:
1. Variables: colors with light and dark, spaces (4 to 64), radii (8, 12, 16, full).
2. Text styles for each role, then one shadow for floating things.
3. Components: button, input, checkbox, switch, tab, list row, card, dialog, menu, toast. Small ones first, large ones out of them.
4. A page "Foundations" with the colors, sizes and spaces, and a page "Components" with all variants.
5. design_system builds a good start from one accent color. Change it to fit the brand.
Name by role, not by look: "accent", not "blue". design_tokens exports it for code, or reads tokens of a project.
In a team, the lead makes the system and the helpers use it.
