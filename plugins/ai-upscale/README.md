# AI Texture Upscale plugin (`rai_ai_upscale`)

Plugin instalable y desacoplado del motor gráfico que mejora texturas de
modelos con **IA real (Real-ESRGAN)** y las reescala por tiers estándar
(512 → 1024 → 2048 → 4096) hasta el tope 4096×4096.

## Backend: binario bundled `real-esrgan-ncnn-vulkan`

El plugin invoca por subprocess el ejecutable oficial
**Real-ESRGAN ncnn-Vulkan** (repo
[xinntao/Real-ESRGAN-ncnn-vulkan](https://github.com/xinntao/Real-ESRGAN-ncnn-vulkan)),
con los modelos del portable oficial de
[xinntao/Real-ESRGAN](https://github.com/xinntao/Real-ESRGAN) release
`v0.2.5.0` (`realesrgan-ncnn-vulkan-20220424-windows.zip`):

| Pieza | Origen | SHA-256 fijado |
|---|---|---|
| `realesrgan-ncnn-vulkan.exe` + `vcomp140.dll` + `models/` | portable v0.2.5.0 windows (20220424) | `ABC02804E17982A3BE33675E4D471E91EA374E65B70167ABC09E31ACB412802D` (del ZIP completo) |
| `realesrgan-ncnn-vulkan-20220424-ubuntu.zip` (futuro Linux) | portable v0.2.5.0 ubuntu | `E5AA6EB131234B87C0C51F82B89390F5E3E642B7B70F2B9BBE95B6A285A40C96` |

Upstream no publica checksums: los SHA de arriba se calcularon sobre las
descargas oficiales de GitHub en el momento del pin y el script de
publicación los verifica en cada ensamblado. Modelo incluido en el
paquete: **`realesr-animevideov3-x2`** (`realesr-animevideov3` a escala
nativa ×2), para generar directamente el siguiente tier ×2 sin producir
un ×4 intermedio ni reducirlo después. Los modelos ×4 del portable quedan
fuera para acotar el tamaño del paquete.

**Licencias** (incluidas en `real-esrgan/licenses/` del paquete):
Real-ESRGAN, BSD-3-Clause; ncnn, BSD-3-Clause; wrapper
Real-ESRGAN-ncnn-vulkan, MIT.

### Invocación

```
realesrgan-ncnn-vulkan.exe -i input.png -o output.png -s 2 -t <tile> \
    -m <models> -n realesr-animevideov3 -f png
```

- El plugin escribe un PNG temporal con la textura decodificada, lanza el
  binario y lee su PNG de salida. **Sin binario/modelos el job falla con un
  mensaje claro** («falta el runtime Real-ESRGAN…»): no hay fallback clásico.
- **Escala por tier**: nuestros tiers crecen ×2 y `realesr-animevideov3` es
  un modelo ×2 nativo (`realesr-animevideov3-x2.{param,bin}`), así que el
  CLI corre siempre a `-s 2` y escribe directamente el siguiente tier
  (512 → 1024 → 2048 → 4096) sin generar un ×4 para luego reducirlo. Si una
  petición no estándar pidiera un tamaño distinto de 2× el origen, el
  plugin ajusta la salida a ese tamaño; los tiers estándar pasan sin
  reescalado.
- **Tile/VRAM**: el presupuesto que el host deriva de la VRAM detectada
  (256 px en 4 GB, 512 gama media, 1024 gama alta) se pasa tal cual a `-t`.
  GPU: se omite `-g`; el binario elige su GPU Vulkan por defecto
  (NVIDIA/AMD/Intel vía el propio Vulkan de ncnn).
- **Cancelar/timeout**: cancelar el job mata el proceso hijo; timeout duro
  de 15 minutos. El CLI no da progreso fino: se reporta por fases
  (preparando → inferencia en GPU → terminado). Exit code/stderr del
  binario se propagan como error visible del job.
- Resolución del bundle sin tocar la ABI: el plugin localiza su propia DLL
  (`real-esrgan/` junto a ella, o junto a ella), con override de dev
  `RAI_REAL_ESRGAN_DIR`.

## Instalación

- Release: `scripts/publish-ai-upscale.ps1` descarga el portable upstream
  pinneado (verifica SHA), compila la DLL en release y ensambla el ZIP
  (`plugin.json` + DLL + `real-esrgan/` con exe, `vcomp140.dll`, modelos y
  licencias). Después hay que subir el ZIP a un release de GitHub
  (`ai-upscale-v<Version>`) y fijar su SHA/tamaño en
  `crates/plugin-host/src/releases.rs` — el script imprime los valores.
- Dev (`yarn dev`): `scripts/run.mjs` siembra DLL + bundle Real-ESRGAN en
  `{userData}/plugins/texture-upscale/`, descargando el ZIP upstream
  pinneado a una caché local si falta (mismo patrón que OpenCode; nunca
  hace fallar el arranque). Omitir con `RAI_SKIP_TEXTURE_UPSCALE_INSTALL=1`.

## Actualizar el binario/modelos

1. Elegir un portable nuevo en la release enlazada arriba y anotar su
   URL/SHA-256/tamaño.
2. Actualizar los pines `REAL_ESRGAN_*_SHA256` en
   `scripts/publish-ai-upscale.ps1` y `scripts/run.mjs`.
3. Ejecutar el script de publicación, subir el ZIP resultante al release
   `ai-upscale-v<Version>` del motor y fijar el nuevo SHA/tamaño en
   `releases.rs`. Los binarios nunca se commitean: viven en el ZIP del
   plugin y en la carpeta instalada.

El flujo de uso (ventana del editor, cola en segundo plano, modal de
comparativa antes/después y aceptación que reemplaza la textura embebida
del GLB y reimporta el modelo para rehornear sus tiers) vive en el editor;
este crate solo procesa píxeles.
