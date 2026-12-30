use super::*;

impl State {
    pub fn cmd_system(&mut self, cmd: EngineCommand) -> Option<EngineCommand> {
        match cmd {
            EngineCommand::Common(EngineCommandCommon::Ping) => {
                send_event(&EngineEvent::Pong);
            }
            EngineCommand::Common(EngineCommandCommon::SetClearColor { r, g, b }) => {
                self.clear_color = [r as f32, g as f32, b as f32, 1.0f32];
            }
            EngineCommand::Common(EngineCommandCommon::Resize { width, height }) => {
                if !self.embedded {
                    self.resize(PhysicalSize::new(width, height));
                }
            }
            EngineCommand::Common(EngineCommandCommon::PlayAudio { path, loop_ }) => {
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
                log::info!("[audio] detenido por comando externo");
            }
            EngineCommand::Common(EngineCommandCommon::SetTargetFps { fps }) => {
                self.target_fps = if fps == 0 { 0 } else { fps.clamp(1, 1000) };
                if self.target_fps == 0 {
                    log::info!("[render] Límite de FPS actualizado: sin límite");
                } else {
                    log::info!("[render] Límite de FPS actualizado: {}", self.target_fps);
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetCtrlHeld { held }) => {
                self.ctrl_held = held;
            }
            EngineCommand::Common(EngineCommandCommon::Undo) => {
                self.apply_undo();
            }
            EngineCommand::Common(EngineCommandCommon::Redo) => {
                self.apply_redo();
            }
            EngineCommand::Common(EngineCommandCommon::SetLanguage { language }) => {
                log::info!("Idioma configurado: '{}'", language);
                match LocaleId::parse(&language) {
                    Ok(language) => {
                        self.set_active_language(language);
                    }
                    Err(error) => send_event(&EngineEvent::Error {
                        message: format!("Idioma inválido {language:?}: {error}"),
                    }),
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetFormattingLocale { locale }) => {
                log::info!("[IPC] SetFormattingLocale: {}", locale);
                match LocaleId::parse(&locale) {
                    Ok(locale) => {
                        self.set_formatting_locale(locale);
                    }
                    Err(error) => send_event(&EngineEvent::Error {
                        message: format!("Locale de formato inválido {locale:?}: {error}"),
                    }),
                }
            }
            EngineCommand::Common(EngineCommandCommon::SetAutosave { enabled }) => {
                self.autosave_enabled = enabled;
                self.autosave_last_tick = Instant::now();
                log::info!(
                    "[autosave] {}",
                    if enabled { "activado" } else { "desactivado" }
                );
            }
            EngineCommand::Common(EngineCommandCommon::ExportSaveSnapshot) => {
                self.export_save_snapshot();
            }
            EngineCommand::Common(EngineCommandCommon::ResendAllModelClips) => {
                self.resend_all_model_clips_ready();
            }
            EngineCommand::Common(EngineCommandCommon::Shutdown) => {}
            EngineCommand::Only3d(EngineCommand3dOnly::CaptureViewport { path, include_ui }) => {
                if include_ui {
                    if let Err(error) = validate_capture_png_path(&path)
                        .and_then(|()| self.request_ui_capture(&path))
                    {
                        self.report_capture(&path, Err(error));
                    }
                } else {
                    let result = self.capture_viewport_to_png_result(&path);
                    self.report_capture(&path, result);
                }
            }
            EngineCommand::Only3d(EngineCommand3dOnly::ExportGlb { ids, path }) => {
                let result = self.export_glb(&ids, std::path::Path::new(path.trim()));
                let (entities, materials, textures, warnings, error) = match result {
                    Ok(report) => (
                        report.exported_entities,
                        report.exported_materials,
                        report.exported_textures,
                        report.warnings,
                        None,
                    ),
                    Err(error) => {
                        log::error!("[3D] no se pudo exportar el .glb '{path}': {error}");
                        (0, 0, 0, Vec::new(), Some(error))
                    }
                };
                send_event(&EngineEvent::GlbExported {
                    path,
                    error,
                    entities,
                    materials,
                    textures,
                    warnings,
                });
            }
            other => return Some(other),
        }
        None
    }

    pub(crate) fn report_capture(&self, path: &str, result: Result<(u32, u32), String>) {
        let (width, height, error) = match result {
            Ok((width, height)) => (width, height, None),
            Err(error) => {
                log::error!("[viewport] no se pudo capturar '{}': {}", path, error);
                (0, 0, Some(error))
            }
        };
        send_event(&EngineEvent::ViewportCaptured {
            path: path.to_string(),
            width,
            height,
            error,
        });
    }

    fn capture_viewport_to_png_result(&self, path: &str) -> Result<(u32, u32), String> {
        validate_capture_png_path(path)?;
        let renderer = self.frame_renderer.as_ref().ok_or_else(|| {
            "El renderer 3D no está disponible para capturar el viewport".to_string()
        })?;
        let (width, height, rgba) = renderer
            .capture_presented_rgba8()
            .map_err(|error| error.to_string())?;
        write_capture_png(path, width, height, &rgba)
    }
}

/// Downscales to at most 1280 px per side and writes the PNG.
pub(crate) fn write_capture_png(
    path: &str,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(u32, u32), String> {
    let (out_w, out_h, out_rgba) = downscale_rgba8_max_side(rgba, width, height, 1280);
    let image = image::RgbaImage::from_raw(out_w, out_h, out_rgba)
        .ok_or_else(|| "No se pudo construir la imagen RGBA para el PNG".to_string())?;
    if let Some(parent) = std::path::Path::new(path).parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent).map_err(|e| {
            format!(
                "No se pudo crear el directorio de captura '{}': {e}",
                parent.display()
            )
        })?;
    }
    image
        .save_with_format(path, image::ImageFormat::Png)
        .map_err(|e| format!("No se pudo escribir el PNG '{}': {e}", path))?;
    Ok((out_w, out_h))
}

pub(crate) fn validate_capture_png_path(path: &str) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("La ruta de captura está vacía".to_string());
    }
    let is_png = std::path::Path::new(trimmed)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("png"));
    if !is_png {
        return Err("La captura del viewport solo admite rutas .png".to_string());
    }
    Ok(())
}

fn downscale_rgba8_max_side(
    rgba: &[u8],
    width: u32,
    height: u32,
    max_side: u32,
) -> (u32, u32, Vec<u8>) {
    if width == 0 || height == 0 || max_side == 0 {
        return (0, 0, Vec::new());
    }
    let max_dim = width.max(height);
    if max_dim <= max_side {
        return (width, height, rgba.to_vec());
    }
    let scale = max_side as f32 / max_dim as f32;
    let out_w = ((width as f32 * scale).round() as u32).max(1);
    let out_h = ((height as f32 * scale).round() as u32).max(1);
    let mut out = vec![0u8; (out_w as usize) * (out_h as usize) * 4];
    for y in 0..out_h {
        let src_y = ((y as u64 * height as u64) / out_h as u64) as u32;
        for x in 0..out_w {
            let src_x = ((x as u64 * width as u64) / out_w as u64) as u32;
            let src_idx = ((src_y as usize * width as usize) + src_x as usize) * 4;
            let dst_idx = ((y as usize * out_w as usize) + x as usize) * 4;
            if src_idx + 4 <= rgba.len() && dst_idx + 4 <= out.len() {
                out[dst_idx..dst_idx + 4].copy_from_slice(&rgba[src_idx..src_idx + 4]);
            }
        }
    }
    (out_w, out_h, out)
}

#[cfg(test)]
mod tests {
    use super::{downscale_rgba8_max_side, validate_capture_png_path};

    #[test]
    fn validate_capture_png_path_accepts_png_case_insensitive() {
        assert!(validate_capture_png_path("C:/tmp/shot.png").is_ok());
        assert!(validate_capture_png_path("C:/tmp/shot.PNG").is_ok());
    }

    #[test]
    fn validate_capture_png_path_rejects_non_png() {
        assert!(validate_capture_png_path("C:/tmp/shot.jpg").is_err());
        assert!(validate_capture_png_path("C:/tmp/shot").is_err());
        assert!(validate_capture_png_path("").is_err());
    }

    #[test]
    fn downscale_rgba8_max_side_keeps_small_image() {
        let rgba = vec![1u8, 2, 3, 4, 5, 6, 7, 8];
        let (w, h, out) = downscale_rgba8_max_side(&rgba, 2, 1, 1280);
        assert_eq!((w, h), (2, 1));
        assert_eq!(out, rgba);
    }

    #[test]
    fn downscale_rgba8_max_side_limits_largest_side() {
        let rgba = vec![255u8; (2000usize * 1000usize) * 4];
        let (w, h, out) = downscale_rgba8_max_side(&rgba, 2000, 1000, 1280);
        assert_eq!((w, h), (1280, 640));
        assert_eq!(out.len(), (1280usize * 640usize) * 4);
    }

    #[test]
    fn downscale_rgba8_max_side_handles_zero() {
        let (w, h, out) = downscale_rgba8_max_side(&[], 0, 0, 1280);
        assert_eq!((w, h), (0, 0));
        assert!(out.is_empty());
    }
}
