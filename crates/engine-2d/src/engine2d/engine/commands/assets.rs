use crate::engine2d::config_2d::library_textures::resolve_library_path;
use std::sync::Arc;

use rodio::Source as RodioSource;

use crate::engine2d::ipc::{EngineCommand, EngineCommandCommon, EngineEvent, send_event};

use super::super::State;
use super::super::audio::DecodedAudio;

impl State {
    pub(super) fn handle_assets_command(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Common(EngineCommandCommon::PlayAudio { path, loop_ }) => {
                // Decodificar a PCM y enviar al Sink persistente.
                let decoded = std::fs::read(&path).ok().and_then(|b| {
                    let cursor = std::io::Cursor::new(b);
                    rodio::Decoder::new(cursor).ok().map(|dec| {
                        let ch = dec.channels().get();
                        let sr = dec.sample_rate().get();
                        let s: Vec<f32> = dec.collect();
                        Arc::new(DecodedAudio {
                            samples: s,
                            channels: ch,
                            sample_rate: sr,
                        })
                    })
                });
                match decoded {
                    Some(audio) => self.play_audio_internal(audio, loop_),
                    None => log::error!("[audio] no se pudo cargar o decodificar: {path}"),
                }
            }
            EngineCommand::Common(EngineCommandCommon::StopAudio) => {
                self.stop_audio_internal();
            }
            EngineCommand::Common(EngineCommandCommon::LoadSprite { id, path, name }) => {
                let path = resolve_library_path(path);
                // Cargar PNG y almacenar sus dimensiones; no se crea entidad ECS.
                match std::fs::read(&path) {
                    Ok(bytes) => {
                        use image::ImageReader;
                        match ImageReader::new(std::io::Cursor::new(&bytes))
                            .with_guessed_format()
                            .map_err(|e| e.to_string())
                            .and_then(|r| r.decode().map_err(|e| e.to_string()))
                        {
                            Ok(img) => {
                                let img = img.to_rgba8();
                                let (w, h) = img.dimensions();
                                let id = rai_engine_core::resource_id::load_id(
                                    id,
                                    "spr",
                                    &path,
                                    self.sprite_store.iter().map(|(id, s)| (id, s.0.as_str())),
                                );
                                self.sprite_store
                                    .insert(id.clone(), (path.clone(), name.clone(), w, h));
                                send_event(&EngineEvent::SpriteLoaded {
                                    id,
                                    path,
                                    name,
                                    width: w,
                                    height: h,
                                });
                            }
                            Err(e) => {
                                send_event(&EngineEvent::AssetLoadFailed {
                                    kind: "sprite".to_string(),
                                    name,
                                    path,
                                    message: e,
                                });
                            }
                        }
                    }
                    Err(e) => {
                        send_event(&EngineEvent::AssetLoadFailed {
                            kind: "sprite".to_string(),
                            name,
                            path,
                            message: e.to_string(),
                        });
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemoveSprite { id }) => {
                if let Some(s) = self.sprite_store.remove(&id) {
                    let path = s.0;
                    send_event(&EngineEvent::SpriteRemoved {
                        id,
                        path: path.clone(),
                    });
                    log::info!("[sprite] eliminado: {}", path);
                } else {
                    log::warn!("[sprite] intento de eliminar sprite inexistente: {}", id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetSpritesList) => {
                let sprites: Vec<crate::engine2d::ipc::SpriteInfo> = self
                    .sprite_store
                    .iter()
                    .map(
                        |(id, &(ref path, ref name, w, h))| crate::engine2d::ipc::SpriteInfo {
                            id: id.clone(),
                            path: path.clone(),
                            name: name.clone(),
                            width: w,
                            height: h,
                        },
                    )
                    .collect();
                send_event(&EngineEvent::SpritesList { sprites });
            }
            EngineCommand::Common(EngineCommandCommon::LoadSound { id, path, name }) => {
                let id = id.unwrap_or_else(|| rai_engine_core::resource_id::new_resource_id("snd"));
                self.sound_store
                    .insert(id.clone(), (path.clone(), name.clone()));
                send_event(&EngineEvent::SoundLoaded {
                    id,
                    path: path.clone(),
                    name: name.clone(),
                });
            }
            EngineCommand::Common(EngineCommandCommon::RemoveSound { id }) => {
                if let Some((path, _)) = self.sound_store.remove(&id) {
                    self.game_menu.forget_sound(&path);
                    send_event(&EngineEvent::SoundRemoved {
                        id: id.clone(),
                        path: path.clone(),
                    });
                    log::info!("[sound] eliminado: {}", path);
                } else {
                    log::warn!("[sound] intento de eliminar sonido inexistente: {}", id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::PreviewBuiltinSound { sound }) => {
                self.preview_builtin_sound(&sound);
            }
            EngineCommand::Common(EngineCommandCommon::GetSoundsList) => {
                let sounds: Vec<crate::engine2d::ipc::SoundInfo> = self
                    .sound_store
                    .iter()
                    .map(|(id, (path, name))| crate::engine2d::ipc::SoundInfo {
                        id: id.clone(),
                        path: path.clone(),
                        name: name.clone(),
                    })
                    .collect();
                send_event(&EngineEvent::SoundsList { sounds });
            }
            EngineCommand::Common(EngineCommandCommon::LoadFont { id, path, name }) => {
                let loaded = crate::text::validate_font_file(&path)
                    .and_then(|()| self.i18n.ensure_font(&path, &name).map(|_| ()));
                match loaded {
                    Ok(()) => {
                        let id = rai_engine_core::resource_id::load_id(
                            id,
                            "fnt",
                            &path,
                            self.font_store.iter().map(|(id, f)| (id, f.0.as_str())),
                        );
                        self.font_store
                            .insert(id.clone(), (path.clone(), name.clone()));
                        self.rebuild_player_ui_overlay();
                        send_event(&EngineEvent::FontLoaded {
                            id,
                            path: path.clone(),
                            name: name.clone(),
                        });
                    }
                    Err(e) => {
                        send_event(&EngineEvent::AssetLoadFailed {
                            kind: "fuente".to_string(),
                            name,
                            path,
                            message: e,
                        });
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemoveFont { id }) => {
                if let Some(f) = self.font_store.remove(&id) {
                    let path = f.0;
                    let _ = self.i18n.remove_font(&path);
                    self.rebuild_player_ui_overlay();
                    send_event(&EngineEvent::FontRemoved {
                        id,
                        path: path.clone(),
                    });
                    log::info!("[font] eliminada: {}", path);
                } else {
                    log::warn!("[font] intento de eliminar fuente inexistente: {}", id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetFontsList) => {
                let fonts: Vec<crate::engine2d::ipc::FontInfo> = self
                    .font_store
                    .iter()
                    .map(|(id, (path, name))| crate::engine2d::ipc::FontInfo {
                        id: id.clone(),
                        path: path.clone(),
                        name: name.clone(),
                    })
                    .collect();
                send_event(&EngineEvent::FontsList { fonts });
            }
            EngineCommand::Common(EngineCommandCommon::LoadHudImage { id, path, name }) => {
                match crate::engine2d::hud_image_asset::validate_hud_image_file(&path) {
                    Ok((width, height)) => {
                        let id = rai_engine_core::resource_id::load_id(
                            id,
                            "img",
                            &path,
                            self.hud_image_store
                                .iter()
                                .map(|(id, m)| (id, m.path.as_str())),
                        );
                        self.hud_image_store.insert(
                            id.clone(),
                            crate::engine2d::hud_image_asset::HudImageAssetMeta {
                                path: path.clone(),
                                name: name.clone(),
                                width_px: width,
                                height_px: height,
                            },
                        );
                        send_event(&EngineEvent::HudImageLoaded {
                            id,
                            path: path.clone(),
                            name: name.clone(),
                            width,
                            height,
                        });
                    }
                    Err(e) => {
                        send_event(&EngineEvent::AssetLoadFailed {
                            kind: "imagen HUD".to_string(),
                            name,
                            path,
                            message: e,
                        });
                    }
                }
            }
            EngineCommand::Common(EngineCommandCommon::RemoveHudImage { id }) => {
                if let Some(m) = self.hud_image_store.remove(&id) {
                    let path = m.path;
                    send_event(&EngineEvent::HudImageRemoved {
                        id,
                        path: path.clone(),
                    });
                    log::info!("[hud-image] eliminada: {}", path);
                } else {
                    log::warn!("[hud-image] intento de eliminar imagen inexistente: {}", id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetHudImagesList) => {
                let images: Vec<crate::engine2d::ipc::HudImageInfo> = self
                    .hud_image_store
                    .iter()
                    .map(|(id, meta)| crate::engine2d::ipc::HudImageInfo {
                        id: id.clone(),
                        path: meta.path.clone(),
                        name: meta.name.clone(),
                        width: meta.width_px,
                        height: meta.height_px,
                    })
                    .collect();
                send_event(&EngineEvent::HudImagesList { images });
            }
            EngineCommand::Common(EngineCommandCommon::LoadBackgroundAsset { id, path, name }) => {
                let id = rai_engine_core::resource_id::load_id(
                    id,
                    "bg",
                    &path,
                    self.background_store
                        .iter()
                        .map(|(id, b)| (id, b.0.as_str())),
                );
                self.background_store
                    .insert(id.clone(), (path.clone(), name.clone()));
                send_event(&EngineEvent::BackgroundAssetLoaded {
                    id,
                    path: path.clone(),
                    name: name.clone(),
                });
            }
            EngineCommand::Common(EngineCommandCommon::PurgeUserTexture { folder, apply }) => {
                self.purge_user_texture(&folder, apply);
            }
            EngineCommand::Common(EngineCommandCommon::RemoveBackgroundAsset { id }) => {
                if let Some(b) = self.background_store.remove(&id) {
                    let path = b.0;
                    send_event(&EngineEvent::BackgroundAssetRemoved {
                        id,
                        path: path.clone(),
                    });
                    log::info!("[background] eliminado: {}", path);
                } else {
                    log::warn!("[background] intento de eliminar fondo inexistente: {}", id);
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetBackgroundsList) => {
                let backgrounds: Vec<crate::engine2d::ipc::BackgroundInfo> = self
                    .background_store
                    .iter()
                    .map(|(id, (path, name))| crate::engine2d::ipc::BackgroundInfo {
                        id: id.clone(),
                        path: path.clone(),
                        name: name.clone(),
                    })
                    .collect();
                send_event(&EngineEvent::BackgroundsList { backgrounds });
            }
            other => return Some(other),
        }
        None
    }
}
