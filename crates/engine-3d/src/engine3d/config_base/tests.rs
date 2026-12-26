use super::*;

#[test]
fn demo_textures_are_available_and_decodable() {
    let dir = State::resolve_engine_assets_dir()
        .unwrap_or_else(|| panic!("no se encontró la carpeta assets del motor"));
    for name in ["Brick_Wall_BaseColor.jpg", "FootBall_BaseColor.jpg"] {
        let path = dir.join(name);
        let img = image::open(&path)
            .unwrap_or_else(|error| panic!("textura ilegible {}: {error}", path.display()))
            .to_rgba8();
        let (w, h) = img.dimensions();
        assert!(w > 0 && h > 0, "{name} vacía");
        assert_eq!(img.as_raw().len(), (w * h * 4) as usize, "{name} RGBA");
    }
}
