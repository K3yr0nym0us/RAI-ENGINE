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
            EngineCommand::Common(EngineCommandCommon::LoadSprite { path, name }) => {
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
                                self.sprite_store.insert(path.clone(), (name.clone(), w, h));
                                send_event(&EngineEvent::SpriteLoaded {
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
            EngineCommand::Common(EngineCommandCommon::RemoveSprite { path }) => {
                if self.sprite_store.remove(&path).is_some() {
                    send_event(&EngineEvent::SpriteRemoved { path: path.clone() });
                    log::info!("[sprite] eliminado: {}", path);
                } else {
                    log::warn!("[sprite] intento de eliminar sprite inexistente: {}", path);
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetSpritesList) => {
                let sprites: Vec<crate::engine2d::ipc::SpriteInfo> = self
                    .sprite_store
                    .iter()
                    .map(
                        |(path, &(ref name, w, h))| crate::engine2d::ipc::SpriteInfo {
                            path: path.clone(),
                            name: name.clone(),
                            width: w,
                            height: h,
                        },
                    )
                    .collect();
                send_event(&EngineEvent::SpritesList { sprites });
            }
            EngineCommand::Common(EngineCommandCommon::LoadSound { path, name }) => {
                self.sound_store.insert(path.clone(), name.clone());
                send_event(&EngineEvent::SoundLoaded {
                    path: path.clone(),
                    name: name.clone(),
                });
            }
            EngineCommand::Common(EngineCommandCommon::RemoveSound { path }) => {
                self.game_menu.forget_sound(&path);
                if self.sound_store.remove(&path).is_some() {
                    send_event(&EngineEvent::SoundRemoved { path: path.clone() });
                    log::info!("[sound] eliminado: {}", path);
                } else {
                    log::warn!("[sound] intento de eliminar sonido inexistente: {}", path);
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetMenuSound { sound, path }) => {
                self.set_menu_sound(&sound, path.as_deref());
            }
            EngineCommand::Common(EngineCommandCommon::PreviewMenuSound { sound }) => {
                self.preview_menu_sound(&sound);
            }
            EngineCommand::Common(EngineCommandCommon::GetSoundsList) => {
                let sounds: Vec<crate::engine2d::ipc::SoundInfo> = self
                    .sound_store
                    .iter()
                    .map(|(path, name)| crate::engine2d::ipc::SoundInfo {
                        path: path.clone(),
                        name: name.clone(),
                    })
                    .collect();
                send_event(&EngineEvent::SoundsList { sounds });
            }
            EngineCommand::Common(EngineCommandCommon::LoadFont { path, name }) => {
                let loaded = crate::text::validate_font_file(&path)
                    .and_then(|()| self.i18n.ensure_font(&path, &name).map(|_| ()));
                match loaded {
                    Ok(()) => {
                        self.font_store.insert(path.clone(), name.clone());
                        self.rebuild_player_ui_overlay();
                        send_event(&EngineEvent::FontLoaded {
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
            EngineCommand::Common(EngineCommandCommon::RemoveFont { path }) => {
                if self.font_store.remove(&path).is_some() {
                    let _ = self.i18n.remove_font(&path);
                    self.rebuild_player_ui_overlay();
                    send_event(&EngineEvent::FontRemoved { path: path.clone() });
                    log::info!("[font] eliminada: {}", path);
                } else {
                    log::warn!("[font] intento de eliminar fuente inexistente: {}", path);
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetFontsList) => {
                let fonts: Vec<crate::engine2d::ipc::FontInfo> = self
                    .font_store
                    .iter()
                    .map(|(path, name)| crate::engine2d::ipc::FontInfo {
                        path: path.clone(),
                        name: name.clone(),
                    })
                    .collect();
                send_event(&EngineEvent::FontsList { fonts });
            }
            EngineCommand::Common(EngineCommandCommon::LoadHudImage { path, name }) => {
                match crate::engine2d::hud_image_asset::validate_hud_image_file(&path) {
                    Ok((width, height)) => {
                        self.hud_image_store.insert(
                            path.clone(),
                            crate::engine2d::hud_image_asset::HudImageAssetMeta {
                                name: name.clone(),
                                width_px: width,
                                height_px: height,
                            },
                        );
                        send_event(&EngineEvent::HudImageLoaded {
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
            EngineCommand::Common(EngineCommandCommon::RemoveHudImage { path }) => {
                if self.hud_image_store.remove(&path).is_some() {
                    send_event(&EngineEvent::HudImageRemoved { path: path.clone() });
                    log::info!("[hud-image] eliminada: {}", path);
                } else {
                    log::warn!(
                        "[hud-image] intento de eliminar imagen inexistente: {}",
                        path
                    );
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetHudImagesList) => {
                let images: Vec<crate::engine2d::ipc::HudImageInfo> = self
                    .hud_image_store
                    .iter()
                    .map(|(path, meta)| crate::engine2d::ipc::HudImageInfo {
                        path: path.clone(),
                        name: meta.name.clone(),
                        width: meta.width_px,
                        height: meta.height_px,
                    })
                    .collect();
                send_event(&EngineEvent::HudImagesList { images });
            }
            EngineCommand::Common(EngineCommandCommon::LoadBackgroundAsset { path, name }) => {
                self.background_store.insert(path.clone(), name.clone());
                send_event(&EngineEvent::BackgroundAssetLoaded {
                    path: path.clone(),
                    name: name.clone(),
                });
            }
            EngineCommand::Common(EngineCommandCommon::RemoveBackgroundAsset { path }) => {
                if self.background_store.remove(&path).is_some() {
                    send_event(&EngineEvent::BackgroundAssetRemoved { path: path.clone() });
                    log::info!("[background] eliminado: {}", path);
                } else {
                    log::warn!(
                        "[background] intento de eliminar fondo inexistente: {}",
                        path
                    );
                }
            }
            EngineCommand::Common(EngineCommandCommon::GetBackgroundsList) => {
                let backgrounds: Vec<crate::engine2d::ipc::BackgroundInfo> = self
                    .background_store
                    .iter()
                    .map(|(path, name)| crate::engine2d::ipc::BackgroundInfo {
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
