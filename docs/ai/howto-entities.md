# User steps: entities

"Entity properties" opens by right-clicking an entity in the world. Labels (English / Spanish UI): Transformations/Transformaciones, Physics/Física, Animations/Animaciones, Replace model/Reemplazar modelo, Enable physics/Activar física, With collision/Con colisión, Delete/Eliminar, Edit/Editar, New script (Rhai)/Nuevo script (Rhai), Entity logic (nodes)/Lógica de entidad (nodos), Projectile/Proyectil, Speed (m/s)/Velocidad (m/s), Lifetime (s)/Duración (s), Affected by gravity/Afectado por gravedad, Gravity scale/Escala de gravedad, Muzzle socket/Socket de boca, Align to velocity/Alinear a la velocidad, Hardness/Dureza, Max bounces/Rebotes máximos, Hit speed loss (0–1)/Pérdida de velocidad al impactar (0–1). Menus: Entity properties/Propiedades de entidad, Convert to Blueprint/Convertir en Blueprint, Quick Build/Construcción rápida, Save/Guardar.

## Create
- 3D character: import the model, then "Create entity" → "Characters" → pick it → "Create character from model" → click in the world.

## Edit (all in "Entity properties")
- Resize, move, rotate: "Transformations" tab.
- Rename: "Edit" (pencil) → name → check.
- Physics: "Physics" tab → "Enable physics" → Dynamic/Static/Kinematic. Environment collision: "With collision".
- Replace model: "Replace model" → pick → "Replace with this model" (not blueprint instances).
- Delete: "Delete" → confirm; with several selected, "Delete (N)".
- Animations: "Animations" tab; 2D "+ New animation", 3D play embedded .glb clips.
- Program: "Program entity" → "New script (Rhai)" or "Entity logic (nodes)".
- Interaction tooltip: "Interaction tooltips" tab → enable "Interactable" → "Create tooltip". The checked one is active; pencil edits, trash deletes.

## Blueprints
- Create: right-click the entity → "Entity properties" → "Convert to Blueprint" → confirm.
- Group: Ctrl+click several entities (for example a house with doors and windows) → right-click → "Convert to Blueprint" → confirm. The blueprint stores every part with its relative position, geometry, scripts, tooltips and interactions; each placed copy creates independent entities, so interacting with one door does not affect the others.
- Use: "Tools" accordion → "Quick Build" → pick category and blueprint → click in the world to place copies. Deleting a blueprint asks whether to delete its instances or keep them as standalone entities.

## Terrain and sculpting (3D, "Tools" accordion)
- "Terraforming tool": brush Circle/Square/Triangle; left click raises, right lowers, wheel resizes, Q/E rotate, Esc exits.
- "Object sculpt": Push/Pull/Smooth/Flatten/Inflate/Pinch; drag left to apply (right inverts), wheel resizes, Q/E strength. Not for imported models or characters. "Reset selected to original shape" allows editing its shape again.
- "Wall" (collider) and "Trigger" (execution area) tools draw invisible planes. The demo scene's own walls are never saved.
- Each stroke is one undo step (Ctrl+Z).

## Projectiles
1. "Create entity" → "Projectiles" → pick the asset (3D: model of the projectiles category, import one first; 2D: image) → "Create projectile from model" (3D, click to place) or "Add projectile" (2D, appears at 0,0). This entity is the template; each shot is a copy that starts there.
2. "Entity properties" → "Projectile" tab: speed, lifetime, gravity, alignment, hardness, bounces, speed loss; in 3D "Muzzle socket" (default "muzzle") is the exit point.
3. Other entities' "Hardness" is in their "Physics" tab. A harder projectile passes through losing speed; equal or softer bounces, and stops with no bounces left; hardness 0 on either side passes through freely.
4. Test with "Test fire (forward -Z)" (3D) or "Test fire (forward +X)" (2D).
5. Firing in game is programmed in an entity or control script (not the scene script). No damage, ammunition, fire rate, sounds or click-to-fire built in; flying projectiles are not saved.
