use super::super::terrain::{TOP_BOXES_ID, TOP_ROW_UNUSED_ID, TopBoxes};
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
fn long_sound_names_do_not_widen_the_columns_and_the_top_boxes_match() {
    for locale in Locale::all() {
        let mut app = EditorApp::new(Cli::default());
        app.cli.locale = locale;
        let id = "long-footsteps".to_owned();
        app.assets.sounds.push(crate::editor::assets::AssetEntry {
            id: Some(id.clone()),
            name: "footsteps on very wet grass after the rain, take 12".to_owned(),
            path: String::new(),
            model_id: None,
            asset: None,
            category: None,
            state: None,
            scene_id: None,
        });
        app.project_state.worldgen_biome_footsteps = Some(std::array::from_fn(|_| id.clone()));
        let ctx = egui::Context::default();
        theme::apply(&ctx);
        let first = frame(&ctx, &mut app, 1140.0);
        for width in [first.window.x, 1500.0] {
            frame(&ctx, &mut app, width);
            frame(&ctx, &mut app, width);
            let size = frame(&ctx, &mut app, width);
            assert!(
                size.content_width <= size.layout_width + 0.5,
                "{}: {} px of content in {} px",
                locale.as_str(),
                size.content_width,
                size.layout_width,
            );
            let boxes = ctx
                .data(|data| data.get_temp::<TopBoxes>(egui::Id::new(TOP_BOXES_ID)))
                .expect("top row drawn");
            assert!(
                (boxes.left - boxes.right).abs() < 0.5,
                "{}: boxes of {} and {} px",
                locale.as_str(),
                boxes.left,
                boxes.right,
            );
            let unused = ctx
                .data(|data| data.get_temp::<f32>(egui::Id::new(TOP_ROW_UNUSED_ID)))
                .expect("top row drawn");
            assert!(
                unused.abs() < 1.5,
                "{}: {unused} px left of the terrain elements at {width} px",
                locale.as_str(),
            );
        }
    }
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
