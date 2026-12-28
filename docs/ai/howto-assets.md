# User steps: assets and plugins

Left sidebar = accordions; viewport = scene. Spanish UI names: scenes=Escenas, mundo=Ajustes del mundo, camera=Cámara, resources=Recursos, entities=Crear entidad, ui=Interfaz de usuario, herramientas=Herramientas, controles=Controles, git=Estado de GIT.

## Import a 3D model
"Resources" accordion → "Models" → "Import models" → pick a category tab → "Import in this category" → choose a .glb/.gltf/.fbx file. If it holds several variants, group parts by variant name (category can be changed there) and press "Import variants". The card shows a loader while textures bake; do not delete it until the loader ends.

## Textures on figures
Select the figure → properties window → "Shape" tab → "Texture library" → click a thumbnail; adjust size under "Tiling". CC0 materials shipped with the engine ("Preparing textures n/total" the first time). "Texture image (optional)" loads an own image. To keep own images listed by category: "Resources" → "Textures" → "Manage textures" → category tab → "Import in this category". The project keeps copies of the ones used.

## Texture quality
Right sidebar → "Texture quality" → Low / Medium / High / Ultra. Applies to everything; locked while applying or while models bake.

## Plugins
"Plugins" button at the bottom of the left sidebar → "Install" on a card (World Generator; AI Texture Upscale, ~42 MB).

## World generator
Plugins window → open the World Generator card → set size, biomes, features and environment models → generate. Counts are limited by map size; rivers, lakes and mountains scale with it. A world made before newer terrain shapes must be generated again to get them.

## AI texture upscale
With the plugin enabled, open "Texture Upscale" → pick an imported model → "Enhance texture" (next tier by default, up to 4096). It runs in the background; in "Texture finished" press "Accept" or "Reject". Only textures embedded in .glb, Windows x64 only.

## Distance LOD
Right sidebar → "Distance LOD": on/off, "LOD 1 distance" and "LOD 2 distance". Far trees and plants are drawn as flat images.
