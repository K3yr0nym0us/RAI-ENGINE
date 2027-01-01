# rai-worldgen — Plugin de generación procedural de mundos 3D

Crate independiente del motor RAI-ENGINE que genera **terreno natural con
superficies suaves** (Marching Cubes), por chunks, con cuotas configurables por
feature y distribución automática de blueprints.

La lógica vive **solo en Rust**. El editor nativo Rust envía la config y muestra
progreso; el engine 3D sube mallas y splats a GPU. No se duplica generación
en el editor.

## Arquitectura

```
WorldGenConfig (JSON camelCase, validado + fit_config_to_world)
   → FeaturePlan   (planner: sitios con cuotas, lagos lejos de montañas,
                    cuevas, ríos)
   → Terrain       (heightfield + cuevas; lecho de río con suelo mínimo)
   → DensityGrid   (grid con padding por chunk, Y-layer pruning, LOD)
   → mesh_chunk    (Marching Cubes, normales hacia fuera, UV de columna)
   → chunk_splat   (biomas → pesos RGBA; nieve solo en cumbres)
   → scatter       (reglas por blueprint → colocaciones deterministas)
```

Contrato: **todo es función pura de `(seed, config)`**. Sin estado global, sin
relojes, sin entropía externa. Chunks vecinos comparten puntos de grid ⇒ las
costuras coinciden por construcción.

Densidad **positiva = sólido**. El mundo es un **rectángulo** (cuadrado por
defecto); `fit_config_to_world` escala features al área generada.

## Configuración (modal del editor)

`apps/editor/src/editor/worldgen.rs` arma el JSON (`PanelState::config_json`).

- **Tamaño** del mundo visible (m) y **voxel size** (m): el voxel es la celda de
  Marching Cubes. Más pequeño = más detalle y **muchas más columnas** (el chunk
  sigue siendo 32 celdas). El plugin genera un rectángulo mayor (100 % de margen
  por lado) para crecer por una cara sin regenerar; el grade, los rasgos y su
  densidad se escalan al mundo visible (`visibleWidth/visibleLength`).
- **Biomas activos** con **porcentaje del mundo** (`biomes.shares`). Los
  activos suman 100 % y cada uno tiene un mínimo del 10 % (salvo un solo
  bioma al 100 %).
- **Nieve**: no es una zona en planta. Su porcentaje cubre las **cumbres**.
  El desierto usa regiones anisotrópicas (no un disco). Las montañas mezclan
  mesetas y picos. El suelo base tiene relieve amplio y poco ruido fino.
- **Inclinación**: la rampa cardinal escala con el tamaño del mundo. Los
  mundos pequeños usan el mínimo suave; los grandes se acercan al máximo
  (más desnivel absoluto). El cálculo está en
  `scale::land_grade_amplitude`.
- **Lagos / montañas**: huella elíptica con costa irregular. Las
  montañas combinan mesetas y picos con masa + crestas (la referencia
  de diseño no incluye lagos ni ríos).
- Semilla, colinas/llanuras, cuevas, cascadas, scatter.

Límites de tamaño y biomas: `editor/worldgen.rs` (ventana nativa) y `scale.rs` /
`config.rs` (Rust).

## Forma del terreno (`terrain`)

Un mundo guardado se regenera desde su `config_json`.

| Clave | Efecto |
|---|---|
| `erosion` (0–2) | Ruido deformado por ruido y erosión hídrica y térmica sobre una rejilla de 2 m (`field/erosion.rs`) |
| `relief` (0–2) | Relieve de 1–10 m por bioma (`field/relief.rs`) y tierra oscura en las hondonadas |
| `cover` (0–2) | Hierba, piedrecitas, ramas y raíces cerca de la cámara; las genera el engine (`config_3d/worldgen/ground_cover.rs`) |

Montañas, ríos y cuevas:

- **Montañas** (`planner/mountains.rs`, `planner/shape.rs`): cada una con su
  forma, en la mitad alta de la rampa del mundo visible, con bases de hasta el
  60 % de su ancho (0,5–0,6 típicas), altura de un 0,34 de la base (un 0,20
  del lado) y cimas separadas al menos un 30 % del lado. Como mucho 3 por cada
  500 m y 6 por mapa. Las reglas completas están en `AGENTS.md`.
- **Ríos** (`planner/rivers.rs`): hasta tres, uno por pared (la alta o las
  laterales, sorteadas), rodeando las cimas. La semilla y el tamaño deciden
  también hacia qué lado sube la rampa. Acaban en un lago o en una pared, avanzan siempre
  cuesta abajo y su lecho nunca sube (`field/valley.rs`). El macizo se apaga
  cerca del cauce y las depresiones que caerían sobre él se descartan.

- **Limpieza**: el cauce forma parte del mapa de alturas, el terreno suelto de
  cuevas se trata como aire (`field/islands.rs`) y el scatter solo
  apoya modelos donde hay suelo.
- **Proporciones**: ancho de río y radio de lago crecen en proporción al mapa,
  los meandros aumentan con él y un lago que recibe un río mide al menos 3,5
  veces su semiancho de radio.
- **Lodo y desierto**: toda la cuenca mojada y un metro alrededor son lodo
  (`splat.rs`); el desierto tiene un tope según los ríos y lagos pedidos
  (`rai_plugin_api::worldgen_limits::desert_share_cap`).
- **Límites por tamaño** (`rai_plugin_api::worldgen_limits`): cupos de cada
  rasgo, alturas e instancias por modelo. Cada modelo pedido aparece al menos
  una vez.

- **Cuevas transitables** (`planner/caves.rs`, `field/caves.rs`): rampa de
  suelo plano al 30 % (16,7°) hasta una cámara con estalactitas, estalagmitas y
  pozas con agua. Se trazan sobre el terreno terminado.

El detalle sin geometría (guijarros, grietas, variación de color) es del
shader (`shaders/raster/forward.frag`) y no existe con las texturas en `Low`.

## Biomas y splat

Con porcentajes, un campo de **regiones grandes** (`biomes/regions.rs`) se
reparte por cuantiles entre biomas de suelo. Trozo aislado &lt; 4 % del mundo
se funde con el vecino; cada bioma conserva su región mayor.

Splat por columna XZ (64×64, lod 0): R=hierba, G=roca, B=arena, A=nieve.
`wg_chunk_textures` devuelve además el índice del bioma dominante de la
columna (orden canónico de `Biome`, publicado en `rai_plugin_api::worldgen::BIOME_NAMES`)
para los sonidos de pasos por bioma del engine.
El engine **no** sube un splat por capa 1024² del `TextureArray` (256 capas
compartidas con modelos): las columnas van a un **atlas** (16×16 tiles de
64 px por página). Si el array GPU se llena, el chunk nuevo usa fallback;
**no** se pisa el splat de una columna ya en escena.

Las capas de suelo (Grass, Dirt, Clay, Sand, Stone, Snow, Mud, Forest) salen de
la librería de texturas del engine (`assets/texture-library`): el plugin no
trae texturas. La tabla está en
`crates/core/src/texture_library/terrain.rs`; cada capa se repite al tamaño
real del material y se gradúa a su color, salvo arcilla, barro y suelo de
bosque, que conservan el de su textura. La rugosidad viaja en el alfa de cada
capa de color; los normales ocupan otras ocho capas, salvo con texturas en Low o
en Android. El relieve se desvanece entre las distancias LOD1 y LOD2; con el LOD apagado no
se desvanece. El vaso de un lago usa
Mud (resto de los pesos RGBA). Capa 0 del array = checker del editor; Grass no
puede usarla.

## Modelos de entorno

El plugin no trae modelos propios: los modelos por defecto viven en la
librería del motor, en `assets/models-library/environment/` (y se empaquetan con
el engine). Son 23 modelos de Poly Haven (CC0, ver
`assets/models-library/environment/POLYHAVEN_WORLDGEN_LICENSE.md`), a escala
real y con la base en el origen, más `grass_vegitation_mix/` (CC BY 4.0, ver
`ATTRIBUTION.txt` y `THIRD_PARTY_NOTICES.md`), que se ofrece en la pradera sin
preseleccionar. El catálogo, el reparto por bioma, las entradas por defecto y
las reglas de cada modelo están en `apps/editor/src/editor/worldgen/catalog.rs`;
el selector de modelos ofrece esos valores por defecto y además todos los
modelos seleccionables del motor (`app.assets.models`, incluidos los añadidos
por el usuario en `models-library`). `max_instances` por defecto es una
densidad por área: el número definido a 256 m de lado y escalado con el área
`(lado / 256)²`, con tope `model_instance_cap` y `MAX_SCATTER_INSTANCES`. Al
cambiar el tamaño del mundo las entradas sin editar se recalculan; las editadas
por el usuario conservan sus valores (los proyectos antiguos sin marca también).
No añadir modelos cuya licencia no permita redistribuir los archivos fuente.

## Consumo en el engine

`crates/engine-3d/src/engine3d/config_3d/worldgen/`:

1. `world_gen_set_config` solo guarda el JSON. `world_gen_start` despacha al
   hilo `rai-worldgen`, que crea el handle (`wg_world_create`), barre columnas
   (`SCAN_COLUMNS_PER_FRAME` entre eventos `phase: scan`) y meshea
   (`wg_mesh_chunk` / `wg_chunk_textures`). El hilo de render no espera
   ese CPU.
2. `worldgen_tick` drena CPU y sube mallas con presupuesto por frame (mínimo
   `CHUNKS_PER_FRAME`, hasta `MAX_CHUNKS_PER_FRAME` mientras quede
   `CHUNK_UPLOAD_BUDGET`), progreso `phase: mesh`. Tras completar, el scatter
   coloca primero lo cercano a la cámara, con el mismo esquema
   (`PLACEMENTS_PER_FRAME` mínimo, `PLACEMENT_BUDGET`). Los modelos de scatter
   se importan mientras se genera el terreno. Dentro de la biblioteca, el
   muestreo de densidad y el splat se reparten por filas entre hilos de la
   propia llamada (salida idéntica con cualquier número de hilos).
3. Recorte rectangular a los límites visibles; UVs de splat acotadas a
   `[0, 1]`.
4. **Seguimiento automático**: si el plugin ya generó el mundo y se mueve una
   cara, el engine reacciona solo:
   - dentro del margen generado, meshea únicamente las columnas nuevas y
     re-meshea los chunks que tocan el borde movido;
   - al encoger, elimina los chunks y el scatter que quedan fuera;
   - si el mundo supera el área generada, regenera todo con un área nueva.

   Esta ruta vive en `config_3d/worldgen` y solo se activa con la biblioteca
   nativa cargada y un mundo ya generado: el motor 3D normal no genera ni recorta terreno.

Instalación local:
- Windows: `%APPDATA%\RAI-ENGINE\plugins\world-gen\` con `rai_worldgen.dll`.
- Linux: `$XDG_CONFIG_HOME/RAI-ENGINE/plugins/world-gen\` (o
  `~/.config/RAI-ENGINE/plugins/world-gen\`) con `librai_worldgen.so`.

Para uso local, compila y copia manualmente:

```bash
cargo build --manifest-path Cargo.toml --release -p rai-worldgen
# Windows
copy target-release\release\rai_worldgen.dll %APPDATA%\RAI-ENGINE\plugins\world-gen\
# Linux
cp target-release/release/librai_worldgen.so ~/.config/RAI-ENGINE/plugins/world-gen/
```

El editor no debe tener la biblioteca cargada durante la copia. Un cambio de
shader/host GPU pide reiniciar el editor. No reinstalar el plugin desde el
catálogo para una biblioteca local.

Generar el mundo es **CPU** (densidad, mesh, splat) en el hilo `rai-worldgen`.
El tick del engine solo sube GPU. Eso es normal.

## Sistema de plugins (`plugin_ffi`, ABI v3)

La biblioteca `rai_worldgen.dll` (Windows) o `librai_worldgen.so` Linux
(`cdylib`) se instala desde Plugins (GitHub Releases) o desde el build local.
El contrato vive en `crates/plugin-api`; el host (`crates/plugin-host`) valida
el descriptor, descarga, verifica el SHA-256 y carga la biblioteca.

El plugin exporta únicamente `rai_plugin_entry_v1`, que publica `WorldgenApiV1`
con la capacidad `worldgen`. Las funciones `wg_*` son implementación interna
referenciada por esa tabla, no exports ABI independientes.

El ZIP instalable puede incluir un `plugin.json` en la raíz:

```json
{
  "id": "world-gen",
  "name": "World Generator",
  "version": "0.0.3",
  "api_version": 1,
  "capabilities": ["worldgen"],
  "library": "rai_worldgen.dll"
}
```

1. Cada export captura panics (`catch_unwind`).
2. Allocator único: la biblioteca allocó → `wg_free_*`.
3. Errores: `Status` + `wg_last_error`.
4. Cambio de firma → incrementar `ABI_VERSION` en `crates/plugin-api`.

`wg_chunk_status` cachea el pruning Y por columna XZ (no recalcular 3×3
alturas por cada capa Y).

## Tests

- Determinismo (ruido, campo, plan, scatter, hash de mallas).
- Topología MC: costuras, normales hacia fuera, UV en `[0, 1]`.
- Planner: cuotas, lagos lejos de montañas, suelo de lagos/ríos.
- Biomas: porcentajes, nieve en cumbres, orilla de arena continua.
- FFI contra la biblioteca nativa; presupuestos en release (ver `tests/performance.rs`).

## Publicación

```powershell
powershell -File scripts\publish-worldgen.ps1 -Version "1.0.0"
```

```bash
node ./scripts/publish-worldgen.mjs 1.0.0
```

El script cross-platform genera `rai-worldgen-<versión>-win-x64.zip` con
`rai_worldgen.dll` o `rai-worldgen-<versión>-linux-x64.zip` con
`librai_worldgen.so`, e imprime el SHA-256. Ese valor se
configura en `apps/editor/src/editor/plugin_runtime.rs`; el artefacto Linux sigue
pendiente de publicación y no se instala on-demand hasta tener hash verificado.
