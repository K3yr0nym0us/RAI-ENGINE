use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Instant;

use egui::{FontFamily, RawInput, Rect, TextureId, Vec2};
use rai_engine_ui::overlay::{OverlayRenderer, create_overlay_renderer};
use rai_engine_ui::textures::{EguiTextureSync, PendingTextureOp};
use rai_engine_vulkan::SharedGpu;

use super::theme::apply_game_theme;

/// Contexto egui del juego + renderer Vulkan. Se crea una vez, en el primer
/// frame con HUD visible; si la creación falla se marca no disponible.
pub struct EguiHud {
    pub(super) ctx: egui::Context,
    pub(super) renderer: OverlayRenderer,
    pub(super) textures: EguiTextureSync,
    pub(super) pending: Vec<PendingTextureOp>,
    pub(super) started: Instant,
    registered_fonts: HashSet<String>,
    /// Texturas de imagen del HUD por ruta (botones texturizados e imágenes):
    /// se cargan una sola vez y el `TextureHandle` se conserva siempre
    /// (si se soltara, egui liberaría la textura gestionada).
    textures_by_path: HashMap<String, egui::TextureHandle>,
    /// Rutas que ya fallaron al cargar (aviso único, sin reintentar).
    failed_textures: HashSet<String>,
}

impl EguiHud {
    pub fn new(gpu: &SharedGpu) -> Result<Self, String> {
        let ctx = egui::Context::default();
        apply_game_theme(&ctx);
        // Frame de calentamiento: carga las fuentes del tema (el acceso a
        // `ctx.fonts()` para registrar fuentes de proyecto exige un run
        // previo) y deja el delta de la textura de fuentes en `pending`.
        let mut warmup = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, Vec2::new(1.0, 1.0))),
                ..RawInput::default()
            },
            |_| {},
        );
        let mut pending: Vec<PendingTextureOp> = Vec::new();
        let frees: Vec<_> = warmup.textures_delta.free.drain().collect();
        let sets: Vec<_> = warmup.textures_delta.set.drain().collect();
        EguiTextureSync::stash_skipped(&mut pending, sets, frees);

        let format = gpu.swapchain_format();
        let renderer = create_overlay_renderer(gpu, format)
            .map_err(|error| format!("No se pudo crear el renderer egui del HUD: {error}"))?;
        let textures = EguiTextureSync::new(gpu.clone())?;
        Ok(Self {
            ctx,
            renderer,
            textures,
            pending,
            started: Instant::now(),
            registered_fonts: HashSet::new(),
            textures_by_path: HashMap::new(),
            failed_textures: HashSet::new(),
        })
    }

    /// Registra una fuente de proyecto (mismo archivo que carga el
    /// `TextSystem` vía i18n) en el atlas egui, una sola vez por ruta.
    pub(super) fn register_font(&mut self, path: &str, alias: &str) {
        if self.registered_fonts.contains(path) {
            return;
        }
        let Ok(bytes) = std::fs::read(path) else {
            log::warn!("[player-ui] no se pudo leer la fuente del botón: {path}");
            return;
        };
        let mut definitions = self.ctx.fonts(|fonts| fonts.definitions().clone());
        definitions.font_data.insert(
            alias.to_owned(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        let mut family = vec![alias.to_owned()];
        if let Some(fallback) = definitions.families.get(&FontFamily::Proportional) {
            family.extend(fallback.iter().cloned());
        }
        definitions
            .families
            .insert(FontFamily::Name(alias.into()), family);
        self.ctx.set_fonts(definitions);
        self.registered_fonts.insert(path.to_owned());
    }

    /// Textura egui para una imagen del HUD (ruta ya resuelta por el
    /// proyecto), cargada una sola vez y cacheada por ruta. Devuelve el
    /// `TextureId` gestionado o `None` si no se pudo leer/decodificar.
    pub(super) fn ensure_texture(&mut self, path: &str) -> Option<TextureId> {
        if let Some(handle) = self.textures_by_path.get(path) {
            return Some(handle.id());
        }
        if self.failed_textures.contains(path) {
            return None;
        }
        let fail = |hud: &mut Self| {
            log::warn!("[player-ui] textura HUD no legible: {path}");
            hud.failed_textures.insert(path.to_owned());
            None
        };
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(_) => return fail(self),
        };
        let img = match rai_engine_core::assets::image_decode::decode_image_bytes(&bytes)
            .map(|img| img.to_rgba8())
        {
            Some(img) => img,
            None => return fail(self),
        };
        let (w, h) = img.dimensions();
        if w == 0 || h == 0 {
            return fail(self);
        }
        let color_image =
            egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], img.as_raw());
        let handle =
            self.ctx
                .load_texture(path.to_owned(), color_image, egui::TextureOptions::LINEAR);
        let id = handle.id();
        self.textures_by_path.insert(path.to_owned(), handle);
        Some(id)
    }

    /// Surrender egui focus for a widget (used by engine glue when HUD interaction is disabled).
    pub fn surrender_focus(&self, widget_id: egui::Id) {
        self.ctx
            .memory_mut(|memory| memory.surrender_focus(widget_id));
    }
}
