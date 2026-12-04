use crate::engine2d::mesh::{Mesh, create_cube};

pub fn create_ground_plane() -> Mesh {
    // Fallback liviano para mantener compatibilidad del setup base.
    create_cube()
}
