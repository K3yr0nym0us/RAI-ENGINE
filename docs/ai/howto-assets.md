# User steps: assets and plugins

Left sidebar = accordions; viewport = scene. Spanish UI names: scenes=Escenas, mundo=Ajustes del mundo, camera=Cámara, resources=Recursos, entities=Crear entidad, ui=Interfaz de usuario, herramientas=Herramientas, controles=Controles, git=Estado de GIT.

## Import a 3D model
"Resources" accordion → "Models" → "Import models" → pick a category tab → "Import in this category" → choose a .glb/.gltf/.fbx file. If it holds several variants, group parts by variant name (category can be changed there) and press "Import variants". The card shows a loader while textures bake; do not delete it until the loader ends.

## Textures on figures
Select the figure → properties window → "Shape" tab → "Texture library" → click a thumbnail; adjust size under "Tiling". CC0 materials shipped with the engine ("Preparing textures n/total" the first time). "Texture image (optional)" loads an own image. To keep own images listed by category: "Resources" → "Textures" → "Manage textures" → category tab → "Import in this category". The project keeps copies of the ones used.

## Texture quality
Right sidebar → "Texture quality" → Low / Medium / High / Ultra. Applies to everything; locked while applying or while models bake.

## Sounds and footsteps
"Resources" > "Sounds" lists the engine built-ins (copy icon copies their id, play icon previews them, they cannot be deleted) and the project sounds. The "Footsteps" block sets master volume, pitch variation, step stride, max hearing distance and run/crouch intensity; changes apply live and are saved in the project. In 3D, footsteps play automatically on every surface with a default step sound; each biome (and snow/mud) in World Generator > "Biomes" can override it with its own footstep sound button (built-in or project sound; empty uses the default).

## Plugins
"Plugins" button at the bottom of the left sidebar → "Install" on a card (World Generator; AI Texture Upscale, ~42 MB).

## World generator
Plugins window → open the World Generator card → set size, biomes, features, footstep sounds and environment models → generate. Counts are limited by map size; rivers, lakes and mountains scale with it. Each scattered model has a "With collision" switch (also in its edit window) that gives its instances a static collider like the entity properties "With collision" checkbox.

## AI texture upscale
With the plugin enabled, open "Texture Upscale" → pick an imported model → "Enhance texture" (next tier by default, up to 4096). It runs in the background; in "Texture finished" press "Accept" or "Reject". Only textures embedded in .glb, Windows x64 only.

## Distance LOD
Right sidebar → "Distance LOD": on/off, "LOD 1 distance" and "LOD 2 distance". Far trees and plants are drawn as flat images.
