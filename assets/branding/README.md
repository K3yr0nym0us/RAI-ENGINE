# Engine branding

Shared runtime assets that belong to RAI-ENGINE, not to a project `.save`.

## `RAI-ENGINE-INTRO.mp4`

Canonical 4K intro for a **shipped game** (standalone `rai_engine_2d` / `rai_engine_3d`).

When the **final game build** is configured, copy or embed this file with the executable and play it at process start so the player sees that the title was made with RAI-ENGINE.

| | |
|---|---|
| Status | Asset only — playback is **not** implemented |
| When | Game export / final build pipeline (not the editor installer) |
| Scope | 2D and 3D shipped runtimes |
| Not for | `rai_engine_editor`, `rai_engine_launcher`, `scripts/build-dist.*` |

Do not replace this with a per-project splash from the `.save`. Project intros, if any, come later and stay separate from this engine credit.
