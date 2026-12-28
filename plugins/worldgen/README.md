# rai-worldgen — Plugin de generación procedural de mundos 3D

Crate independiente del motor RAI-ENGINE que genera **terreno natural con
superficies suaves** (Marching Cubes), por chunks, con cuotas configurables por
feature y distribución automática de blueprints.

La lógica vive **solo en Rust**. El editor nativo Rust envía la config y muestra
progreso; el engine 3D sube mallas y splats a GPU. No se duplica generación
en TypeScript.

## Arquitectura

```
WorldGenConfig (JSON camelCase, validado + fit_config_to_world)
   → FeaturePlan   (planner: sitios con cuotas, lagos lejos de montañas,
                    cuevas, ríos)
   → Terrain       (heightfield + CarveIndex; lecho de río con suelo mínimo)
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
- **Volcánico**: alrededor de las montañas, no manchas sueltas. El desierto
  usa regiones anisotrópicas (no un disco). Las montañas mezclan mesetas y
  picos. El suelo base tiene relieve amplio y poco ruido fino.
- **Inclinación**: la rampa cardinal escala con el tamaño del mundo. Los
  mundos pequeños usan el mínimo suave actual; los grandes se acercan al máximo
  anterior (más desnivel absoluto). El cálculo está en
  `scale::land_grade_amplitude`.
- **Lagos / valles / montañas**: huella elíptica con costa irregular. Las
  montañas combinan mesetas y picos con masa + crestas (la referencia
  de diseño no incluye lagos ni ríos).
- **Ríos** (sin `terrain.version: 2`): nacen en ladera de montaña o en el borde alto del mundo y
  bajan (lago o salida del mapa). No se plantan en un punto interior.
- Semilla, colinas/llanuras/acantilados, cuevas, cascadas, scatter.

Límites de tamaño y biomas: `editor/worldgen.rs` (ventana nativa) y `scale.rs` /
`config.rs` (Rust).

## Forma del terreno (`terrain`)

Un mundo guardado se regenera desde su `config_json`, así que todo lo que
cambia la forma va detrás de `terrain.version`. Sin el bloque (mundos
anteriores) la salida es idéntica a la de antes; `tests/mesher_golden.rs` lo
vigila. Para que un mundo antiguo gane estas formas hay que generarlo de nuevo.

| Clave (`version: 2`) | Efecto |
|---|---|
| `erosion` (0–2) | Ruido deformado por ruido y erosión hídrica y térmica sobre una rejilla de 2 m (`field/erosion.rs`) |
| `relief` (0–2) | Relieve de 1–10 m por bioma (`field/relief.rs`) y tierra oscura en las hondonadas |
| `cover` (0–2) | Hierba, piedrecitas, ramas y raíces cerca de la cámara; las genera el engine (`config_3d/worldgen/ground_cover.rs`) |

Con `version: 2` cambian además las montañas y los ríos:

- **Cordillera**: cimas redondeadas y anchas, que se apoyan sobre el suelo local.
  Son exactamente `maxCount`, juntas en la zona alta del mundo visible y, si hay
  ríos, repartidas a los dos lados de un paso.
- **Ríos** (`planner/rivers_v2.rs`): el principal entra por la pared alta y cruza
  el paso; los demás, hasta tres en total, nacen en las paredes laterales por
  debajo de la cordillera. Acaban en un lago o en una pared, avanzan siempre
  cuesta abajo y su lecho nunca sube (`field/valley.rs`). El macizo se apaga
  cerca del cauce y las depresiones que caerían sobre él se descartan.

- **Limpieza**: el cauce forma parte del mapa de alturas, el terreno suelto de
  cuevas y rocas se trata como aire (`field/islands.rs`) y el scatter solo
  apoya modelos donde hay suelo.
- **Proporciones**: ancho de río y radio de lago crecen con el mapa, y un lago
  que recibe un río mide al menos 3,5 veces su semiancho de radio.
- **Límites por tamaño** (`rai_plugin_api::worldgen_limits`): cupos de cada
  rasgo, alturas e instancias por modelo. Cada modelo pedido aparece al menos
  una vez.

- **Cuevas transitables** (`planner/caves_v2.rs`, `field/caves.rs`): rampa de
  suelo plano al 30 % (16,7°) hasta una cámara con estalactitas, estalagmitas y
  pozas con agua. Se trazan sobre el terreno terminado; `caves.depthMin`,
  `depthMax` y `segments` solo afectan a la versión 1.

El detalle sin geometría (guijarros, grietas, variación de color) es del
shader (`shaders/raster/forward.frag`), vale también para mundos antiguos y no
existe con las texturas en `Low`.

## Biomas y splat

Con porcentajes, un campo de **regiones grandes** (`biomes/regions.rs`) se
reparte por cuantiles entre biomas de suelo. Trozo aislado &lt; 4 % del mundo
se funde con el vecino; cada bioma conserva su región mayor.

Splat por columna XZ (64×64, lod 0): R=hierba, G=roca, B=arena, A=nieve.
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

`assets/models/polyhaven/` contiene 22 modelos de Poly Haven (CC0, ver su
`LICENSE.md`), a escala real y con la base en el origen. `grass_vegitation_mix_gltf/`
(CC BY 4.0, ver `ATTRIBUTION.txt` y `THIRD_PARTY_NOTICES.md`) se ofrece en la
pradera sin preseleccionar. El catálogo, el reparto por bioma, las entradas por
defecto y las reglas de cada modelo están en
`apps/editor/src/editor/worldgen/catalog.rs`; `max_instances` es el total para
todo el mundo. No añadir modelos cuya licencia no permita redistribuir los
archivos fuente.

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

## Sistema de plugins (`plugin_ffi`, ABI v2)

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
  "version": "0.0.1",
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
