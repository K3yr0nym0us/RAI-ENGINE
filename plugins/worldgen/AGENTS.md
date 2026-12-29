# AGENTS.md — World generator plugin (`plugins/worldgen/`)

## World design rules
Mandatory invariants for any change to generation or configuration, valid for every seed, map size and preset.

1. The terrain is always sloped, so there is a high zone and a low zone. The elevation difference in metres between them grows with the generated map size; the gradient does not need to get steeper.
2. Mountains:
   - Every mountain has a different shape.
   - Mountains spawn only in the higher (uphill) half of the map, using the whole half.
   - Mountains are big: no base is wider than 60% of the world's width, and typical ones are close to it (none below about 50%).
   - No needles: height is about 0.34 × the base width (about 0.20 × the world side; about 100 m in a 500 m world), whatever older configs ask for.
   - Keep the requested count. Separate them as much as the zone allows (bases apart); if they cannot fit, bases may partially touch but summits stay clearly distinct.
   - They keep looking like mountains at that size: ridges, peaks and gullies.
   - A 500 m world has at most 3 mountains.
   - No map has more than 6 mountains.
   - The separation between mountains increases in larger worlds.
3. Hills spawn far from water and from mountains.
4. Rivers always start at a map edge in the high zone and end either in a lake or at a map edge in the low zone. They always flow strictly downhill, never level; meandering is allowed.
   - When there are lakes, rivers end in them: one river per lake; only a river without a free lake goes to the low edge. A river never runs through a lake.
   - Every configured lake appears inside the visible world whenever it physically fits (low half preferred). A lake is never removed because a river passes by: the river goes around it or ends in it.
5. Deserts always spawn in the lowest zone of the map (its lower half, so that the 50% maximum fits on a dry map) and far from every water source. Water takes priority: if both cannot be met (e.g. rivers or lakes occupy that zone), reduce the desert and report it to the user; never move or remove rivers or lakes for it.
   - The desert size the user can choose in the world generation modal is limited by the amount of water sources configured (rivers and lakes): the more water, the smaller the maximum desert. Maximum share of the map, in percent: `50 − 20 × rivers/max rivers for the size − 20 × lakes/max lakes for the size`, rounded, never below 10; disabled water counts as zero and cave pools do not count (at 500 m: no water 50, 1+2 → 37, 2+4 → 23, 3+6 → 10). The excess goes to the other enabled biomes (to grassland if the desert was alone).
   - The desert has no grass (tufts) and no pebbles (small stones) at all. The engine ground cover decides it by the desert biome weight of each point (bare above 25%), not by how the ground looks, so rocky or blended desert ground stays bare too. No grass or small stone model is offered or kept in the desert scatter list, saved projects included; the succulent (`cheiridopsis_succulent`), dead trunks, dry branches and boulders are allowed.
   - Pebbles (engine ground cover) look like real stones, never near-circular: 8 deterministic shapes (rounded river pebbles with smooth normals to faceted angular fragments, flat contact base slightly buried, about 80 triangles, one instanced mesh per shape), random yaw, non-uniform scale and slight tilt, grey, brown and ochre tints and varied roughness. Many sizes at or below the current maximum, never noticeably bigger. Their spawn chance is 0.85 of the base one without changing tufts or dry branches.
   - The engine generates no branch, twig or root geometry in any biome. Ground cover branches are only the three loose branches of `dry_branches_medium_01` (0.45-0.95 m long, one shape per branch): spawn chance `0.027 × forest weight`, plus `0.005 × grass weight` outside the desert, so grassland has far fewer than forest. They use the engine mesh LODs: LOD1 mesh up close, LOD2 mesh at the first LOD distance, none beyond the second. Without the model in the plugin nothing is drawn in their place. The desert scatter entry for the same model is independent.
   - Grass tufts (engine ground cover) look alive, never flat solid triangles: several shapes (common, many-tipped, short and dense, tall and sparse, dry and bent) with curved tapered blades, very dark foot and veins with light tips in deep greens, per-blade and per-tuft colour variation, random yaw, scale and lean. Their spawn chance does not depend on the shape, the textures are generated in code and they have no wind animation. They grow only in grassland (`0.75 × grass weight`), never in forest, and fade out across the grassland-forest blend.
6. The whole wet basin of every river and lake is pure mud: bed, inner walls (also steep ones, where rock, snow and sand must not win) and up to the water edge, along the full course (meanders, mouths, map-edge ends). Mud continues about 1 m (one world cell) past the water edge, then may fade, so the surrounding ground looks damp.
7. Lakes and rivers grow in proportion to the map, and the larger the map the more meanders a river can have.
8. The visible water of a river is about 4% of the world's side (20 m at 500 m), with a minimum of 3 m in tiny worlds. Config and editor defaults must not distort it.
9. The visible water of a lake is at least 4× the river width across (about 80–125 m at 500 m), with or without a river flowing into it. A lake that does not fit away from the other lakes and the mountains is not planted.
10. Snow is not a biome share and has no switch: it is always on mountain summits, which must look clearly white (upper part of every mountain, however steep).
    - Only on giant maps (side 1000 m or more) it also covers the whole mountain and the ground around its foot, with an irregular edge: about 15 m past the foot at 1000 m, up to 60 m at 2000 m.
    - Snow never covers mud, water or basins, and never reaches the desert zone.
    - Scatter models assigned to snow and footsteps follow the snow.
    - Mountain summits hold 60% fewer trees (`fir_tree_01`, `pine_tree_01`, `pine_sapling_small`, `tree_small_02`, `jacaranda_tree`) than placement would give, whatever their biome. The summit zone is from 35% of a mountain's relative height, fading in from 25%. It is applied after placement, so lower ground is unchanged and removed trees are not placed elsewhere; each model still appears at least once.
11. Grassland, forest and desert are the only ground biomes: their shares add up to 100% of the usable ground, which is the visible ground inside the world disk excluding mountain footprints and water (rivers, lakes and cave pools). The desert share is the real share of that usable ground the user chose (subject to rule 5). With none enabled the ground is grassland. Old projects with a snow share are renormalised proportionally.
    - Forest only spawns in the high (uphill) half of the map (from the upper edge of the desert zone, also when desert is disabled or zero, and in climate mode without shares) and near water sources (rivers and lakes), within a band of about 6% of the visible side (18–90 m; about 35 m in a 584 m world). If the forest share cannot fit in that zone, shrink it and hand the excess to the other ground biomes; never move water or mountains.
12. Snow and mud are surfaces with their own configurable texture and footstep sound.
13. Caves: neither stalactites nor stalagmites avoid pools; they may hang over them or stand in them.
14. Scatter defaults:
    - Default amounts are a density per area: the count is defined at the reference 256 m side and scales with world area as `(side / 256)²`, clamped by `model_instance_cap` and the plugin's `MAX_SCATTER_INSTANCES` (200 000 per model). Grassland vegetation is dense enough to cover the ground at 256 m; trees keep the forest density. Grassland grass (`grass_medium_01` and `grass_medium_02`) is 2400 each at 256 m and stops growing at 40 000 each on the largest worlds. Everything else a forest has by default is at 90% of its former amount, except ferns (175) and dead trunks (10, 16 outside forest): shrub_03 288, stumps 18, pine_roots 18 at 256 m; engine ground cover forest pebbles 0.018 and dry branches 0.027 per forest weight.
    - Changing the world size recomputes the entries still on defaults for the new size. An entry edited by the user keeps its stored rules. Old saved projects without the customized flag keep their stored counts. New entries and restored defaults use the size-derived default.
15. Cave mouths blend into the surrounding ground like any other material transition, at every LOD and without cracks: never hard squares or polygons of rock against the ground. The mesher gives each carved vertex a continuous rock weight from its depth below the terrain (none at the rim, full from `ROCK_FULL_DEPTH`) and the terrain shader breaks the edge with noise; never paint rock per whole triangle or cell.

Every new world design requirement from the owner must be added to this file.

These describe the target behavior: where the current code differs, the rules win. If a rule cannot be satisfied for a seed or config, do not break it silently.
