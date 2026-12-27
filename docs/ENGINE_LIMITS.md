# Límites aceptados y notas del motor

Cosas que se evaluaron y se dejaron como están, con el motivo. **Ninguna es un bug
abierto**: si alguna vuelve a molestar, aquí está el porqué y qué costaría cambiarla.

Relacionado con: `docs/yaml/assets/Raiasset_Format.yaml` (horneado por tier),
`docs/yaml/rendering/Texture_Array_3D.yaml` (arrays de texturas),
`docs/yaml/plugins/Plugins_Model.yaml` (contrato FFI de plugins),
`docs/RUST_QUALITY.md` (calidad y alcance de la verificación).

## Límites aceptados

### Decodificación de entradas y límites de seguridad

- **`.raiasset` LZ4:** `MAX_DECOMPRESSED_CHUNK_BYTES = 64 MiB`; el prefijo u32 del chunk
  comprimido debe ser no nulo, `<=` el tope y `<= payload_len * 255 + 64`; se descomprime
  con `lz4_flex::decompress_into` al tamaño exacto. Offsets/tamaños usan `usize::try_from` y
  `checked_add`; un rango inválido devuelve `InvalidData` sin wrap ni pánico.
- **Imágenes:** `assets::image_decode` aplica `MAX_IMAGE_SIDE = 16_384` px por lado y
  `MAX_IMAGE_ALLOC_BYTES = 512 MiB` de `max_alloc` en decodificadores FBX/glTF, HUD/UI,
  sprites/fondos y terreno.
- **Rhai:** `SCRIPT_MAX_OPERATIONS = 250_000`, `SCRIPT_MAX_STRING_BYTES = 1 MiB`,
  `SCRIPT_MAX_ARRAY_LEN = 100_000`, `SCRIPT_MAX_MAP_ENTRIES = 10_000` y
  `SCRIPT_MAX_CALL_LEVELS = 64` (`crates/core/src/scripting/script_engine.rs`).
- **Plugins:** descriptors `PluginStr` <= 4096 bytes; worldgen acepta como máximo 524 288
  vértices, 2 097 152 índices, texturas 1024×1024 / 4 MiB y 200 000 instancias de scatter;
  las salidas se validan y liberan con guards RAII (detalle en `Plugins_Model.yaml`).

### Hornear con el tier ya en Ultra no ahorra nada

El horneado por tier codifica desde el lado del tier hacia abajo, pero si las
texturas de origen son 4K y el tier ya es Ultra (4096), el resultado es la cadena
completa: la misma que se horneaba antes. Medido en `fsb_operator` (debug):

| Tier activo | Texturas | Asset |
|---|---|---|
| cadena completa | 17.719 ms | 264 MB |
| 4096 | 17.618 ms | 264 MB |
| 2048 | 7.175 ms | 197 MB |
| 1024 | 2.106 ms | 63 MB |
| 512 | 538 ms | 28,5 MB |

El ahorro vive en los tiers **por debajo** de la resolución de origen. Un modelo que
importas con el tier ya en Ultra tarda lo mismo que antes.

### El array intermedio cuesta VRAM y los material maps comparten su tope

Con el tier en Ultra (array principal 4096), una fuente 2K no se puede subir al
array 4K (BC7/BC5 no se escalan) y escalarla en el bake estaba prohibido. El
motor mantiene un array intermedio de 2048 por formato (~21 MiB con 4 capas):
el albedo 2K va ahí y el 4K sigue en el principal. Los material maps (MR/AO/
emisivo/normal) comparten un único set 4 por frame, así que cuando el tier pasa
de 2048 todos van al intermedio: un mapa 4K se sirve de sus mips 2K, sin
recodificar. Es el precio de no escalar hacia arriba ni servir 1K desde el
estándar; separar los mapas por material exigiría otro binding en el shader.

### El splat del terreno baja a 32 px por tile en Low

El atlas de splats vive dentro del array estándar y su rejilla es fija (16×16 tiles
por capa), así que el **lado del tile sigue al de la capa**: 64 px con el array a
1024, 32 px con el de 512 (tier Low). El atlas es invariante en UV y `resize_side` lo
reescala como una capa más, sin remapear tiles ni índices.

Mantener 64 px a 512 exigiría una rejilla 8×8 y volver a estampar todas las páginas
desde el plugin, que hoy no puede: **el motor no guarda copia CPU del atlas**, la
única fuente es el plugin y solo habla con el hilo del worker.

Mitigación sin tocar código: subir el tier por defecto a Medium.

### UV del plano de previsualización en `f16`

El plano de suelo del viewport escala sus UV hasta 62,5 en un mundo de 1000 unidades.
Ahí `f16` tiene un error relativo de ~2⁻¹¹, que son ~0,0156 en UV ≈ **0,25 baldosas
del checker** (sub-píxel). El terreno real va clampado a `[0, 1]` y no lo nota.

### Lectura síncrona del `.raiasset` empaquetado del jugador

`enqueue_gpu_from_raiasset` lee el asset del jugador (1 MB) en el hilo del motor al
registrarlo. Es una lectura de un archivo pequeño y ya empaquetado; se dejó así. Los
241 MB de un modelo importado sí van por la ruta diferida.

### El horneado deja dos núcleos libres, y en una máquina pequeña va más lento

El horneado de tiers e importación corre en un pool de rayon propio con
`available_parallelism − 2` hilos (mínimo 1). Con 32 núcleos son 30 y el tiempo no
cambia de forma apreciable; con 4 son 2, y el bake tarda más que usando la máquina
entera. Es el precio de que la ventana siga respondiendo: el pool global ocupaba todos
los núcleos lógicos (17 s de BC7 a 4096 en debug) y el hilo de la UI no corría.

## Notas

### Los `.save` antiguos de `dev/` están obsoletos

`dev/project_3d.save` contiene `.raiasset` en formato v2 contra un importador v12, así
que sus modelos **no cargan**. Vuelve a guardar el proyecto o borra el archivo.

Conviene recordarlo: un `.raiasset` viejo/inválido no puede cargar. La lectura fallida
del mesh del jugador marca el asset como `Failed` y el restore/spawn no bloquea el hilo
del motor esperando (la malla se instala por la cola diferida o se omite con log claro
si falta el asset base).

### El jugador por defecto sí tiene esqueleto

La fuente original (`player_demo_model.fbx`, sin `Deformer`/`Cluster`/`BindPose`)
se convirtió a `player_demo_model.glb` con un esqueleto humanoide compatible con
Mixamo de 65 nodos ajustado a la malla (52 huesos canónicos `HumanoidBone`: 21
articulaciones base, `Spine1` y 30 articulaciones de dedos; más 13 marcadores de
fin; los marcadores van en
`skin.joints` sin pesos; bind pose = pose de la malla). El precocido
(`player_demo_model.raiasset`) trae piezas skinned + esqueleto y 15 clips básicos de
Quaternius (CC0; lista y origen en `assets/Models/player_demo_model.LICENSE.txt`),
así que el jugador por defecto los reproduce y los puede enviar o recibir por
retarget. El motor no elige clips según el estado de movimiento: se reproducen
desde el editor o desde un script (`engine.play_animation`). Se registra como
cualquier modelo importado (`source_path` = GLB, `raiasset_path` = precocido
empaquetado), sin ruta especial por ser el jugador.

### Los logs del motor van en español y el detalle en `debug`

El motor loguea en español y el editor prefija cada línea con su capa (`[3D]`,
`[Assets]`, `[Carga]`, …). Dos consecuencias:

- Los `log::info!` del editor acaban en el sink de la UI, **no en stderr**: para
  diagnósticos capturables desde la CLI hay que usar `eprintln!`.
- El narrado del pipeline de importación (una línea por material, primitiva, pieza y
  cadena de mips) vive en `debug`. En `info` solo salen el arranque, el resumen y los
  errores. Subir la verbosidad de la consola a Debug o Trace lo devuelve entero.
- Un import completo con tres tiers horneados deja **tres líneas `info`** (resumen del
  import, arranque del lote y cierre del lote) más la del pool la primera vez. Todo lo
  que sea por textura, por capa, por tier o por modelo está en `debug`: el repack del
  tier y los arrays de texturas incluidos.

### No commitear los `.spv` junto a los shaders

`crates/engine-3d/build.rs` compila cada shader a `OUT_DIR` y el motor lo embebe con
`include_bytes!`. Cualquier `.spv` que aparezca junto a las fuentes es el resto de una
ejecución manual de `glslc`, no parte del build.
