# Third-Party Notices / Avisos de terceros

Este archivo concentra los créditos, licencias y referencias de componentes de
terceros cuyo código ha sido portado o adaptado dentro de RAI-ENGINE. Los avisos
se mantienen aquí para cumplir con las obligaciones de atribución de sus
licencias; los módulos correspondientes apuntan a este documento en lugar de
repetirlos en cada archivo fuente.

---

## Ruido procedimental — FastNoise Lite

- **Uso en RAI-ENGINE:** dependencia `fastnoise-lite` (port Rust del original)
  usada por `plugins/worldgen/src/noise.rs`. Antes era un puerto propio del
  algoritmo y de las tablas de gradientes; ahora el crate aporta el algoritmo,
  las tablas y los fractales.
- **Licencia:** MIT — Copyright (c) 2020 Jordan Peck (jordan.me2@gmail.com);
  Copyright (c) 2020 Contributors.

> MIT License
>
> Copyright(c) 2020 Jordan Peck (jordan.me2@gmail.com)
> Copyright(c) 2020 Contributors
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

---

## Núcleo físico de fluidos

- **Uso en RAI-ENGINE:** puerto a Rust del núcleo físico del sistema de fluidos,
  analizado shader a shader
  (`crates/engine-3d/src/engine3d/particles/fluid.rs`).
- **Licencia:** MIT — Copyright (c) 2026 Team_Bruteforce.

> MIT License
>
> Copyright (c) 2026 Team_Bruteforce
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

---

## Tablas de Marching Cubes

- **Referencias:** Paul Bourke (1994), *Polygonising a scalar field*; tabla de
  aristas/corners de Cory Gene Bloyd.
- **Uso en RAI-ENGINE:** tablas canónicas de Marching Cubes en
  `plugins/worldgen/src/mesher/tables.rs`. Los literales se transcriben
  de las tablas de referencia y conservan dígitos que exceden la mantisa de f32
  (warning cosmético).

---

## Referencias de diseño (worldgen)

El generador de mundos toma como guía de diseño (patrones de seeds por dominio,
temas de features, optimización de chunks y convención de densidad) referencias
conceptuales de:

- Sistemas procedurales de terreno voxel con Marching Cubes.
- Hilos de biomas y estructura de chunks por capas Y.
- Clasificación de biomas por temperatura y humedad, con aproximación de lapse
  rate.

Se usaron como referencia conceptual; el código de RAI-ENGINE está implementado
en Rust dentro del crate `worldgen`.

---

## Convenciones de interfaz y API (referencias conceptuales)

Patrones de interacción y de API que sirvieron de guía, sin código copiado:

- Esquema de navegación de viewport estilo DCC (MMB órbita, Shift+MMB paneo,
  Ctrl+MMB dolly, rueda zoom, Numpad `.` encuadrar) y corrección de orientación
  Z-up → Y-up en la importación glTF.
- Patrón de cuerpo cinemático para el deslizamiento multi-paso con snap al suelo
  y atlas de glifos para la UI del jugador.
- Mirar alrededor con el botón derecho del ratón.

---

## Referencias académicas (solver de fluidos)

Las ecuaciones del solver de fluidos
(`crates/engine-3d/src/engine3d/particles/fluid.rs`) se basan en:

- M. Macklin y M. Müller, "Position Based Fluids", *ACM Transactions on
  Graphics* 32(4), 2013 — λ, Δp y término de corrección de superficie s_corr
  (Ec. 13).
- M. Macklin et al., "Unified Particle Physics for Real-Time Applications",
  *ACM Transactions on Graphics* 33(4), 2016 — compliance `alpha/dt²` en el
  constraint de densidad (XPBD).
- N. Akinci et al., "Versatile Surface Tension and Adhesion for SPH Fluids",
  *ACM Transactions on Graphics* 32(6), 2013 — cohesión con spline C(r)
  (atracción a r≈h/2, repulsión de cerca).
- N. Akinci et al., "Versatile Rigid-Fluid Coupling for Incompressible SPH",
  *IEEE Transactions on Visualization and Computer Graphics* 18(12), 2012 —
  partículas de frontera: lattice virtual fuera de las paredes con masa
  efectiva ψ que reconstruye la media cáscara de vecinos que las paredes quitan.
- Viscosidad XSPH (Macklin & Müller, 2013) — difusión de velocidad entre vecinos.

---

## rstar (vendor local)

- **Uso en RAI-ENGINE:** `vendor/rstar/` contiene una copia de
  `rstar 0.13.1` (crate usado por `parry3d`/`rapier3d`) con una unica
  modificacion: la dependencia `heapless` pasa de `0.8` a `0.9` para eliminar
  los avisos RUSTSEC-2026-0574..0582 (unsound). La API que rstar utiliza
  (`binary_heap::BinaryHeap::new/push/pop`) es compatible entre ambas versiones.
  Se aplica mediante `[patch.crates-io]` en `Cargo.toml`.
- **Licencia original:** MIT OR Apache-2.0 - Copyright (c) Stefan Altmayer y
  los contribuidores de geo-rust. Se conservan `Cargo.toml`, `Cargo.toml.orig`,
  `README.md` y `CHANGELOG.md` del crate original. Textos completos de la
  licencia: https://github.com/georust/rstar
- **Retirada:** cuando `parry3d` pase a usar `rstar >= 0.14` (que ya depende de
  `heapless 0.9`), eliminar el directorio `vendor/rstar` y la entrada `[patch.crates-io]`.

---

## Poly Haven (modelos 3D de worldgen y texturas integradas)

- **Uso en RAI-ENGINE:** `assets/models-library/environment/` (los 23 modelos
  de worldgen en sus carpetas por id), vegetación, troncos y rocas de los biomas
  (p. ej. `sand_rocks_small_01`, https://polyhaven.com/a/sand_rocks_small_01), y
  `assets/texture-library/` (`snow_02`, `forest_leaves_03`, `brown_mud_03`,
  `corrugated_iron`). La lista de assets y los cambios aplicados están en
  `assets/models-library/environment/POLYHAVEN_WORLDGEN_LICENSE.md`,
  `assets/models-library/environment/LICENSES.txt` y
  `assets/texture-library/LICENSE.txt`.
- **Origen:** https://polyhaven.com
- **Licencia:** CC0 1.0, https://creativecommons.org/publicdomain/zero/1.0/
  (no exige atribución).

---

## ambientCG y TextureCan (texturas PBR integradas)

- **Uso en RAI-ENGINE:** `assets/texture-library/` contiene texturas PBR CC0
  comprimidas para el motor (color/normal/roughness/metalness/thumbnail). La lista
  exacta de assets, páginas de origen y cambios aplicados está en
  `assets/texture-library/LICENSE.txt`.
- **ambientCG:** https://ambientcg.com
- **TextureCan:** https://www.texturecan.com
- **Licencia:** CC0 1.0, https://creativecommons.org/publicdomain/zero/1.0/
  (no exige atribución).

---

## Grass Vegitation Mix (modelo 3D de worldgen)

- **Uso en RAI-ENGINE:** `assets/models-library/environment/grass_vegitation_mix/`,
  opción de vegetación del bioma de pradera.
- **Autor:** UJJWAL CHAUHAN.
- **Origen:**
  https://sketchfab.com/3d-models/grass-vegitation-mix-81317d6bbe0244acad3de44046d077df
- **Licencia:** Creative Commons Attribution 4.0 International (CC BY 4.0),
  https://creativecommons.org/licenses/by/4.0/
- **Cambios:** convertido a glTF por el servicio de descarga; los archivos se
  distribuyen sin otras modificaciones.

---

## Inter (fuentes del editor y del HUD)

- **Uso en RAI-ENGINE:** `assets/fonts/` contiene
  `Inter_18pt-Regular.ttf` e `Inter_18pt-Bold.ttf`, enlazadas dentro del binario
  del motor con `include_bytes!` (`crates/core/src/embedded_fonts.rs`).
  Son las fuentes fijas de la UI egui y del HUD del jugador; no se leen fuentes
  del sistema operativo. A los TTF embebidos se les han retirado los mapeos del
  Área de Uso Privado (U+E000..U+F8FF) para que no sustituyan a los iconos
  Phosphor; el resto de la fuente es la Inter original.
- **Licencia:** SIL Open Font License 1.1 — Copyright 2020 The Inter Project
  Authors (https://github.com/rsms/inter). El texto completo se conserva en
  `assets/fonts/OFL.txt`.

---

## Fuentes de fallback deterministas

- **Uso en RAI-ENGINE:** fuentes empaquetadas sin modificar en
  `assets/fonts/` para el fallback determinista de texto árabe,
  hebreo, chino simplificado y monoespaciado, sin depender de fuentes del
  sistema operativo.
- **Origen de Noto Sans Arabic, Noto Sans Hebrew y Fira Mono:** copias de los
  archivos incluidos en el directorio `fonts/` del crate `cosmic-text 0.19.0`
  (https://crates.io/crates/cosmic-text/0.19.0). Las fuentes Noto proceden del
  proyecto Google Noto; Fira Mono fue publicada originalmente por Mozilla
  Foundation y Telefonica S.A.
- **Noto Sans Arabic y Noto Sans Hebrew:** `NotoSansArabic.ttf` y
  `NotoSansHebrew.ttf`. **Licencia:** SIL Open Font License 1.1 — Copyright 2012
  Google Inc. All Rights Reserved. El texto completo se conserva en
  `assets/fonts/NotoSansArabic-Hebrew-LICENSE.txt`.
- **Fira Mono:** `FiraMono-Medium.ttf`. **Licencia:** SIL Open Font License 1.1 —
  Digitized data copyright (c) 2012-2015, The Mozilla Foundation and Telefonica
  S.A. El texto completo se conserva en
  `assets/fonts/FiraMono-LICENSE.txt`.
- **Origen de Noto Sans SC:** descargado del repositorio Google Fonts:
  `https://raw.githubusercontent.com/google/fonts/main/ofl/notosanssc/NotoSansSC%5Bwght%5D.ttf`.
  Se generan dos instancias estáticas, `NotoSansSC-Medium.ttf` (`wght=500`) y
  `NotoSansSC-Bold.ttf` (`wght=700`), porque egui no aplica el eje variable y
  usaría la instancia Thin (`wght=100`) por defecto. La licencia se conserva en
  `NotoSansSC-OFL.txt`, obtenida de
  `https://raw.githubusercontent.com/google/fonts/main/ofl/notosanssc/OFL.txt`.
- **Licencia de Noto Sans SC:** SIL Open Font License 1.1 — Copyright 2014-2021
  Adobe (http://www.adobe.com/), with Reserved Font Name 'Source'.
- **Origen de Noto Sans JP:** descargado del repositorio Google Fonts:
  `https://raw.githubusercontent.com/google/fonts/main/ofl/notosansjp/NotoSansJP%5Bwght%5D.ttf`.
  Se generan dos instancias estáticas, `NotoSansJP-Medium.ttf` (`wght=500`) y
  `NotoSansJP-Bold.ttf` (`wght=700`), por el mismo motivo. La licencia se conserva
  en `NotoSansJP-OFL.txt`, obtenida de
  `https://raw.githubusercontent.com/google/fonts/main/ofl/notosansjp/OFL.txt`.
- **Licencia de Noto Sans JP:** SIL Open Font License 1.1 — Copyright 2014-2021
  Adobe (http://www.adobe.com/), with Reserved Font Name 'Source'.

---

## Sonidos de armas integrados (CC0)

- **Uso en RAI-ENGINE:** `assets/sounds/weapons/` contiene los WAV mono de
  44.1 kHz incrustados en el binario con `include_bytes!` para los sonidos
  integrados (`crates/core/src/built_in_sounds.rs`). La lista completa de
  archivos, su URL de origen, su autor y los cambios aplicados está en
  `assets/sounds/LICENSE.txt`.
- **Orígenes:**
  - `weapon_pistol_shot.wav`, `weapon_rifle_shot.wav`,
    `weapon_sniper_shot.wav`: "Gunshots" de kurt,
    https://opengameart.org/content/gunshots
  - `weapon_equip.wav`, `weapon_holster.wav`, `weapon_empty.wav`:
    "equipment clicks III" de LFA,
    https://opengameart.org/content/equipment-clicks-iii
  - `weapon_pickup.wav`: "Gun Reload Sound Effects" de BMacZero,
    https://opengameart.org/content/gun-reload-sound-effects
  - `weapon_reload.wav`: "Handgun Reload Sound Effect" de zer0_sol,
    https://opengameart.org/content/handgun-reload-sound-effect
- **Licencia:** CC0 1.0 Universal (dominio público),
  https://creativecommons.org/publicdomain/zero/1.0/

---

## Sonidos de pasos integrados (CC0)

- **Uso en RAI-ENGINE:** `assets/sounds/footsteps/footstep_*.ogg` contiene
  los OGG originales incrustados en el binario con `include_bytes!` para los
  sonidos integrados de pasos (`crates/core/src/built_in_sounds.rs`). La lista
  completa de archivos, su URL de origen, su autor y el archivo original de
  cada uno está en `assets/sounds/LICENSE.txt`.
- **Orígenes:**
  - `footstep_grass_*.ogg`, `footstep_snow_*.ogg`, `footstep_default_*.ogg`:
    "Impact Sounds" de Kenney, https://kenney.nl/assets/impact-sounds
  - `footstep_forest_1.ogg`, `footstep_forest_2.ogg`, `footstep_dirt_1.ogg`:
    "Different steps on wood, stone, leaves, gravel and mud" de tinyworlds,
    https://opengameart.org/content/different-steps-on-wood-stone-leaves-gravel-and-mud
  - `footstep_dirt_2.ogg`, `footstep_dirt_3.ogg`, `footstep_clay_*.ogg`:
    "100 CC0 SFX #2" de rubberduck,
    https://opengameart.org/content/100-cc0-sfx-2
  - `footstep_mud_*.ogg`: "25 CC0 Mud SFX" de rubberduck,
    https://opengameart.org/content/25-cc0-mud-sfx
  - `footstep_sand_*.ogg`, `footstep_rock_*.ogg`:
    "Fantozzi's Footsteps (Grass/Sand & Stone)" de Fantozzi (subido por qubodup),
    https://opengameart.org/content/fantozzis-footsteps-grasssand-stone
  - `footstep_water_*.ogg`: "40 CC0 water / splash / slime SFX" de rubberduck,
    https://opengameart.org/content/40-cc0-water-splash-slime-sfx
- **Licencia:** CC0 1.0 Universal (dominio público),
  https://creativecommons.org/publicdomain/zero/1.0/

---

## Emoji de saludo (Twemoji)

- **Uso en RAI-ENGINE:** `assets/rai-agent/greeting-wave.png` es el glifo Twemoji
  `1f44b` (72x72), incrustado con `include_bytes!` para el saludo de RAI-AGENT.
- **Autor:** Twitter, Inc. y contribuidores de Twemoji (repo `jdecked/twemoji`).
- **Licencia:** CC-BY 4.0, https://creativecommons.org/licenses/by/4.0/
- **Fuente:** https://github.com/jdecked/twemoji
