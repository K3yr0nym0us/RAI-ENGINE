use super::*;
use crate::editor::cli::{Cli, Locale};

fn frame(ctx: &egui::Context, app: &mut EditorApp, width: f32) -> WorldGenWindowSize {
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(
            egui::Pos2::ZERO,
            egui::vec2(width, 800.0),
        )),
        ..Default::default()
    };
    let mut size = None;
    let mut output = ctx.run_ui(input, |ui| size = Some(show_in_window(ui, app)));
    output.textures_delta.clear();
    size.expect("the window draws")
}

#[test]
fn the_content_fits_the_width_it_asks_for_in_every_language() {
    for locale in Locale::all() {
        let mut app = EditorApp::new(Cli::default());
        app.cli.locale = locale;
        app.worldgen.open_scatter_biome = Some(1);
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let first = frame(&ctx, &mut app, 1140.0);
        // Narrower than the content: it keeps its width and scrolls.
        for width in [first.window.x, 700.0] {
            frame(&ctx, &mut app, width);
            let size = frame(&ctx, &mut app, width);
            assert!(
                size.content_width <= size.layout_width + 0.5,
                "{}: {} px of content in {} px",
                locale.as_str(),
                size.content_width,
                size.layout_width,
            );
            // The requested size does not depend on the current one.
            assert!((size.window.x - first.window.x).abs() < 0.5);
        }
    }
}
