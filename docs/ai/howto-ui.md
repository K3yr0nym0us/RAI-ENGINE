# User steps: HUD, camera, controls, programming

## HUD and menus ("User interface" accordion)
- "Player UI" creates HUD screens ("Active in play" picks the shown one); "UI Menu" creates menu screens (2D and 3D). The menu's open key (default ESC, set in its script window) opens and closes it; F2 leaves play.
- Belt: "Belt" → "New belt HUD" (9 slots, belt_1..belt_9). Rows: activate, edit, duplicate, globe (all scenes / local), delete. One active per scene.
- Inventory: "Inventory" → "New inventory HUD" (menu screen with an id `inv_*` or the default `menu-inventory`, key TAB, slots slot_1..slot_20, close button). Its checkbox disables it; renaming or repeating a name does not change what is an inventory. New projects already have one, and one belt.
- Life: "Life" subsection. One global value (default 100); click the padlock to edit "Maximum life". "New life bar" only shows it; one active per scene.

## Camera ("Camera" accordion, 3D unless said)
- "Camera type": first person, over the shoulder, third person, top down, isometric, side scroller, front, high angle or fixed tracking.
- Numeric fields (eye position, Yaw, FOV, F. Range, Clip; 2D X/Y and Zoom) are steppers.
- "Filters": Pixelated, VHS camera, Blur, Color borders, Black and white. Saved with the project.
- Coordinates pill at the viewport's top left has a copy button; in play it shows only with debug mode (F3).

## Controls
"Controls" accordion (needs a player in the scene) → "Configure keyboard + mouse (N)" or "Configure gamepads (N)". In 3D each key or button can have a script; with none saved the built-in defaults apply. 2D has no defaults.

## Programming
- Scene: "Scenes" → programming → "Scene script" or "Scene logic (nodes)".
- Entity: right-click → "Entity properties" → "Program entity".
- Quick test: the "Rhai console" under the logs (when the editor is Ready) runs a snippet live; Tab accepts completions, Up/Down browse history. Nothing is saved.
