# Release y auto-actualizaciones (Velopack)

Flujo completo de publicación de RAI-ENGINE: qué versión se empaqueta, qué
ficheros suben a GitHub Releases, cómo llegan al usuario por Velopack y cómo
se revierte una release mala. Este documento describe **lo que los scripts y
el workflow hacen hoy**; si discrepa del código, el código manda y este
fichero se corrige.

El único sistema de actualizaciones es Velopack (crate `velopack` 1.2.161 en
`apps/launcher/`): el launcher nativo es la aplicación principal, el editor
corre como proceso hijo y **no existe** ningún segundo sistema (nada de
Electron/electron-updater). La primera línea de `main()` del launcher es
`VelopackApp::build().run()` (`apps/launcher/src/main.rs`), antes de winit,
Vulkan o egui: Velopack procesa ahí sus hooks de instalador y puede terminar
o reiniciar el proceso.

## 1. Dónde vive la versión

La versión es la del workspace: `version` en `[workspace.package]` del
`Cargo.toml` raíz (hoy `0.0.1`). Todos los crates la heredan
(`version.workspace = true`; en el launcher, `apps/launcher/Cargo.toml:3`).

Para publicar otra versión sin tocar el fichero:

- Windows: `./scripts/build-dist.ps1 -Version 0.2.0`
- Linux: `bash scripts/build-dist.sh 0.2.0`

Sin argumento, ambos scripts leen la primera coincidencia de
`^version = "..."` del `Cargo.toml` raíz. El tag de GitHub debe ser
`v<versión>` (p. ej. `v0.2.0`): el workflow deriva la versión del tag.

## 2. Build y empaquetado (`scripts/build-dist.*`)

Los scripts son la **única** vía de build para publicar (nada de
`cargo build` directo a artefactos):

```powershell
# Windows
./scripts/build-dist.ps1 -Version 0.2.0            # estable (canal win)
./scripts/build-dist.ps1 -Version 0.2.0 -Channel beta
./scripts/build-dist.ps1 -SkipPack                  # solo preparar dist/
```

```bash
# Linux (AppImage)
bash scripts/build-dist.sh 0.2.0                    # estable (canal linux)
bash scripts/build-dist.sh 0.2.0 --channel beta
bash scripts/build-dist.sh 0.2.0 --skip-pack        # solo preparar dist/
```

**Figure textures** (`assets/texture-library.json`, CC0 from ambientCG) are not in the package by default: `build-dist.ps1 -IncludeTextures` (Linux: `RAI_BUNDLE_TEXTURES=1`) fetches them into `dist/texture-library/`, adding about 560 MiB (JPG: 4K colour plus 2K normal/roughness/metalness, so the installer grows by about as much). Without it, an installed engine downloads them on demand from the launcher ("Download textures": resumable, verified against the manifest) into `{userData}/texture-library`, which survives updates; `yarn dev` / `yarn start` fill that folder (skip with `RAI_SKIP_TEXTURE_LIBRARY=1`). Manifest: each file of a material is its own `{entry, size, sha256, url?}` object (`url` overrides the material archive; maps come from the 2K one). The editor block-compresses materials in the background into `{userData}/texture-library/cooked` (about 50 MiB per material, safe to delete); a project keeps about 85 MiB per material used.

Qué hacen, en orden:

1. Compilan en **release** con `CARGO_TARGET_DIR=target-release`:
   `rai_engine_editor` (`-p rai-editor`) y `rai_engine_launcher`
   (`-p rai-launcher`). Si rustc cae con opt-level=3, limpian el perfil
   release una vez y reintentan con opt-level=2
   (`CARGO_PROFILE_RELEASE_OPT_LEVEL=2`).
2. Preparan `dist/` (se borra y recrea en cada pasada): ambos ejecutables,
   `assets/Models`, dos texturas base y `docs/ai/` junto al editor (el
   editor empaquetado lee `docs/ai` desde su propio directorio).
3. Solo Windows: descargan el ZIP de OpenCode «latest» de
   `https://opencode.ai/update/api/latest/...` (con caché en
   `target-release/opencode-cache`), validan su **estructura** (ZIP legible
   con `opencode.exe` en la raíz; sin pin de tamaño, porque upstream publica
   sin avisar) y lo copian junto al editor con un sidecar
   `opencode.sha256` (`exe_sha256`/`zip_sha256`/`zip_size`). En Linux
   OpenCode **no** se empaqueta todavía (hueco documentado en
   `scripts/build-dist.sh`).
4. Salvo `-SkipPack`/`--skip-pack`, ejecutan el CLI `vpk` 1.2.161
   (`dotnet tool install -g vpk --version 1.2.161`) con
   `--packId RAI-ENGINE`, `--mainExe rai_engine_launcher[.exe]` y
   `--channel win|linux` (estable) o `win-beta|linux-beta` (beta), dejando
   los artefactos Velopack en `Releases/`.

Los scripts **no suben nada a GitHub**: solo dejan el paquete en `Releases/`
de la máquina. La publicación es el workflow (§3) o un `vpk upload` manual.

## 3. Publicación en GitHub Releases

**Vía normal (estable):** al pushear un tag `v*`, el workflow
`.github/workflows/release.yml` compila en `windows-latest` y
`ubuntu-latest` ejecutando los mismos scripts de §2 y publica con:

```bash
vpk upload github \
  --repoUrl "https://github.com/K3yr0nym0us/RAI-ENGINE" \
  --token "$GITHUB_TOKEN" \
  --outputDir Releases --publish --merge \
  --tag "v<versión>" --releaseName "RAI-ENGINE v<versión>" \
  --targetCommitish "<sha>"
```

También se puede lanzar a mano (`workflow_dispatch`, con versión opcional).
El workflow publica siempre el canal **estable**; el canal beta se publica
a mano (§4).

**Artefactos que quedan en el release** (los genera `vpk pack`/`upload`):
el instalador (`RAI-ENGINE-Setup.exe` en Windows, AppImage en Linux), el
paquete completo `.nupkg` y los delta `.nupkg` entre versiones, y el feed
`releases.win.json` / `releases.linux.json` según el SO (más el `RELEASES`
legacy). El cliente lee el feed buscando el activo
`releases.<canal>.json` entre las **10 releases más recientes** de GitHub
(límite del `GithubSource` de Velopack: `per_page=10`) y descarga los
`.nupkg` referenciados desde el mismo release. Sin token: el repositorio es
público y aplica el límite anónimo de la API de GitHub.

**El binario del launcher es el cliente, no un extra:** editor, launcher,
assets y (en Windows) `opencode.exe` viajan **dentro** del mismo paquete
Velopack. No hay artefactos separados por componente.

## 4. Canales: estable y beta

Un canal es el sufijo del feed (`releases.<canal>.json`). El cliente sin
configuración sigue el canal con el que se empaquetó su instalador
(`UpdateManager` con `ExplicitChannel = None` lee el canal del manifiesto
instalado), así que por defecto:

| Canal | Feed | Quién lo recibe |
|---|---|---|
| `win` / `linux` (estable) | `releases.win.json` / `releases.linux.json` | Instalaciones normales |
| `win-beta` / `linux-beta` | `releases.win-beta.json` / `releases.linux-beta.json` | Solo quien opta a beta (abajo) |

Los nombres beta llevan el prefijo del SO porque ambos sistemas comparten
los assets del release de GitHub: un único `releases.beta.json` colisionaría
entre Windows y Linux.

**Opt-in de beta (sin recompilar):** variables de entorno al lanzar el
launcher:

```powershell
$env:RAI_UPDATE_CHANNEL = "beta"; .\rai_engine_launcher.exe   # Windows
RAI_UPDATE_CHANNEL=beta ./rai_engine_launcher                  # Linux
```

Con `beta` (sin importar mayúsculas), el updater
(`apps/launcher/src/updater.rs`) construye el `UpdateManager` con
`ExplicitChannel = "<os>-beta"`, `GithubSource(prerelease = true)` — las
releases beta se publican como **prereleases** de GitHub y un cliente
estable nunca las ve — y `AllowVersionDowngrade = true`, imprescindible
para que Velopack ofrezca un movimiento lateral (misma versión, otro canal)
o hacia una beta de versión menor que la estable instalada. Sin la variable,
con `stable` o con cualquier otro valor, el comportamiento es el estable de
siempre (canal del paquete instalado, sin prereleases, sin downgrades) y
una sola línea de log avisa si el valor no se reconoce. El mismo config se
usa para comprobar/descargar y para aplicar: nunca se baja de un canal y se
aplica desde otro.

**Publicar una beta:** bump de versión a una **mayor** que la estable
actual, empaquetar con `-Channel beta` / `--channel beta` y subir los
artefactos de `Releases/` a un **prerelease** de GitHub (tag nuevo, p. ej.
`v0.2.0-beta.1` marcado como prerelease), bien con la web de GitHub o con
`vpk upload github` sobre ese tag. Promover a estable = publicar esa misma
versión (o una posterior) en el canal `win`/`linux` con un tag `v*` normal:
los clientes beta no se mueven solos a estable; siguen en beta hasta que
quiten la variable, y al quitarla Velopack solo les ofrecerá la estable
cuando su versión supere a la beta instalada (para forzar el cambio sin
esperar, reinstalar el `Setup` estable).

## 5. Integridad y firma

**Integridad del paquete: sí.** Cada `.nupkg` lleva sus hashes SHA-256 (y
SHA-1) en el feed `releases.<canal>.json`, y `UpdateManager` verifica el
checksum del fichero descargado **antes** de aplicarlo
(`verify_package_checksum` en el crate `velopack`): si no coincide, la
descarga se descarta y el updater marca `Failed` sin tocar la instalación.
Eso cubre launcher, editor y assets empaquetados, porque todos viajan en el
mismo paquete.

**Firma Authenticode: todavía no.** Ni los scripts ni el workflow pasan
`--signParams` ni `--azureTrustedSignFile` a `vpk pack`, así que el
instalador y los ejecutables no están firmados: Windows puede mostrar la
advertencia de SmartScreen al instalar. Cuando exista certificado, se
firma sin tocar el código del cliente añadiendo a `vpk pack` (vía los
scripts) `--signParams "/td sha256 /fd sha256 /f <ruta cert.pfx> /tr
<timestamp>"` o el JSON de Azure Artifact Signing
(`--azureTrustedSignFile metadata.json`). Hasta entonces, la garantía de
integridad es la del hash del paquete contra el feed publicado en el mismo
release, no una firma de editor.

**Excepción conocida (aceptada):** `opencode.exe` se empaqueta dentro de
Velopack, pero el launcher además lo re-comprueba contra upstream en cada
arranque (Windows) y puede actualizarlo in situ junto al editor; un paquete
Velopack posterior con un `opencode.exe` más viejo queda corregido en el
siguiente arranque. Esa actualización in situ se valida con el sidecar
`opencode.sha256` y comparación SHA-256, al margen del checksum Velopack.

## 6. Actualización con el editor abierto (nunca perder cambios)

El launcher es la app principal y el editor un proceso hijo al que el
launcher oculta su ventana y espera (§ `apps/launcher/AGENTS.md`). El
updater respeta esa semántica:

- El chequeo (al arrancar y cada 6 h) y la descarga corren en el hilo
  `rai-updater`, **nunca** bloquean el loop winit/egui ni tocan el editor.
  Fallos de red/descarga reintentan a los 15 min y solo dejan log +
  estado visible en el footer si la descarga falla (`Failed`).
- Cuando la descarga termina, el footer muestra «Reiniciar para
  actualizar»; ese estado **no caduca** mientras el usuario no lo pulsa
  (el hilo no vuelve a comprobar por encima de una descarga lista).
- La aplicación solo se inicia desde el selector del launcher y solo con
  el editor cerrado: el guard de `UiAction::ApplyUpdate` en
  `apps/launcher/src/app.rs` descarta la acción si hay un editor hijo vivo
  (el updater jamás cierra ni reinicia el editor por su cuenta). Al
  pulsar, el launcher sale del event loop, se destruyen ventana,
  swapchain y objetos Vulkan (`apps/launcher/src/lib.rs`) y recién ahí
  `apply_and_restart` entrega el paquete a Velopack, que espera a que el
  proceso termine, reemplaza los ficheros y reinicia el launcher. El
  editor vuelve a lanzarse a mano, eligiendo proyecto, sin cambios sin
  guardar pisados.

## 7. Rollback

Un cliente estable **nunca** baja de versión solo (`AllowVersionDowngrade`
solo se activa al optar explícitamente a otro canal, §4). El rollback es
una operación de publicación, no del cliente:

1. **Retirar la release mala del feed:** republicar la versión anterior
   (o una corrección con versión mayor) con `vpk pack` + `vpk upload
   github --merge` sobre su tag, para que `releases.win.json` /
   `releases.linux.json` vuelva a señalar el paquete bueno como última
   versión. Los clientes que aún no han actualizado dejan de ver la mala.
2. **Fix-forward (preferido si ya se distribuyó):** publicar un hotfix con
   versión mayor que la mala. Todos los clientes lo reciben por el canal
   normal en el siguiente chequeo.
3. **Equipo ya actualizado a la mala:** instalar a mano el
   `RAI-ENGINE-Setup.exe` (o el AppImage) de la versión anterior desde los
   assets del release en GitHub, o esperar al hotfix del punto 2.

No hay rollback propio en la app: Velopack ya cubre fetch/aplicación de un
paquete concreto del feed, y duplicarlo reintroduciría el riesgo de pisar
una actualización a medias.

## 8. Datos de usuario intactos

El paquete Velopack contiene **únicamente** el contenido de `dist/` (los
ejecutables y assets de §2, `--packDir`). Los datos de usuario viven fuera
del directorio de instalación: preferencias, plugins instalados on-demand
y descargas del asistente en el user-data dir
(`%APPDATA%\RAI-ENGINE` en Windows, `$XDG_CONFIG_HOME/RAI-ENGINE` en
Linux; `rai_engine_core::platform::user_data_dir`). Velopack reemplaza los
ficheros de la app al actualizar y no incluye ni borra ese directorio: una
actualización nunca pisa ajustes ni plugins ya descargados.

## 9. Dev y portable: sin updates, en silencio

En desarrollo o ejecutando el binario suelto, Velopack detecta que la app
no está instalada y `UpdateManager::new` devuelve error: el updater marca
el estado `Disabled`, lo deja en el log («actualizaciones desactivadas»)
y la UI no muestra nada. No hay red ni banner en ese caso, y el flag
`RAI_UPDATE_CHANNEL=beta` tampoco activa nada sin instalación Velopack.

## 10. Verificación post-release (checklist manual)

Sin publicar nada desde el repo hasta completar esto en una máquina limpia:

1. El workflow del tag terminó en verde en ambos SO y el release contiene:
   instalador, `.nupkg` completo (+ delta si aplica) y
   `releases.win.json` / `releases.linux.json` de §3.
2. Instalar el `Setup`/AppImage de la release en una máquina limpia
   (o VM) y comprobar que el launcher abre el selector y lanza el editor.
3. Actualización: con la versión anterior instalada, arrancar el launcher
   y comprobar que ofrece y aplica la nueva al pulsar «Reiniciar para
   actualizar» (con el editor cerrado, §6).
4. Repetir el chequeo beta solo si se publicó beta: instalación estable +
   `RAI_UPDATE_CHANNEL=beta` recibe la beta; sin la variable, no la ve.
5. `settings.json` y plugins de una instalación previa sobreviven a la
   actualización (§8).

## Limitaciones conocidas

- Sin firma Authenticode (§5) hasta que exista certificado.
- El `GithubSource` solo mira las 10 releases más recientes de GitHub
  (§3): un feed correcto en una release más antigua que eso no se encuentra.
- El workflow publica solo estable; la beta es manual (§4) hasta que el
  workflow gane un input de canal.
- En Linux OpenCode no viaja empaquetado (§2) y su actualización in situ es
  solo de Windows.
- Sin despliegue escalonado por porcentaje: Velopack entrega a todos los
  clientes del canal en el siguiente chequeo (6 h); para contener una
  release mala se actúa en el feed (§7), no en el cliente.
