/// Comandos que los scripts Rhai pueden solicitar al motor host.
#[derive(Debug, Clone)]
pub enum ScriptCmd {
    SetPosition {
        id: u32,
        x: f32,
        y: f32,
    },
    Translate {
        id: u32,
        dx: f32,
        dy: f32,
    },
    SetScale {
        id: u32,
        sx: f32,
        sy: f32,
    },
    PlayAnimation {
        id: u32,
        name: String,
    },
    /// Reproduce la siguiente animación disponible de una entidad, en ciclo.
    PlayNextAnimation {
        id: u32,
    },
    SetDefaultAnimation {
        id: u32,
        name: String,
    },
    StopAnimation {
        id: u32,
    },
    SetPhysics {
        id: u32,
        enabled: bool,
        body_type: String,
    },
    MoveEntity {
        id: u32,
        speed: f32,
        dir_x: f32,
        dir_y: f32,
    },
    MoveEntityFacing {
        id: u32,
        speed: f32,
        amount_x: f32,
        dir_y: f32,
    },
    ApplyKinematicGravity {
        id: u32,
        speed_x: f32,
        jump_speed_y: f32,
        gravity: f32,
    },
    ApplyKinematicImpulse {
        id: u32,
        dir_x: f32,
        dir_y: f32,
        impulse: f32,
    },
    SlideEntity {
        id: u32,
        dx: f32,
        dy: f32,
        speed: f32,
    },
    Log {
        message: String,
    },
    PlayControllerPressKey {
        key: String,
    },
    PlayControllerJump,
    PlayControllerSetWalkSpeed(f32),
    PlayControllerSetSprintMultiplier(f32),
    PlayControllerSetJumpSpeed(f32),
    SetVsync {
        enabled: bool,
    },
    SetTaa {
        enabled: bool,
    },
    SetActivePlayerUiScreen {
        screen_id: String,
    },
    ClearActivePlayerUiScreen,
    SetActivePlayerUiScreenByName {
        name: String,
    },
    SetGraphicsTextureTier {
        tier: String,
    },
    SetReflectionTier {
        tier: String,
    },
    SetRtTier {
        tier: String,
    },
    SetReflectionMode {
        mode: String,
    },
    /// Nivel de sombras (solo 3D): "off" | "low" | "medium" | "high" | "ultra".
    SetShadowTier {
        tier: String,
    },
    /// Abre una pantalla UI Menu durante play (solo 3D).
    UiShowMenu {
        screen_id: String,
    },
    UiHideMenu,
    UiToggleMenu {
        screen_id: String,
    },
    /// Cambia el texto de un botón del menú abierto (por `key`).
    UiSetText {
        key: String,
        text: String,
    },
    UiSetVisible {
        key: String,
        visible: bool,
    },
    UiSetColor {
        key: String,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    },
    /// Crea un botón en el menú abierto (layout desde Rhai).
    UiAddButton {
        key: String,
        text: String,
        center_x: f32,
        center_y: f32,
        width: f32,
        height: f32,
    },
    UiRemoveElement {
        key: String,
    },
    FireProjectile {
        template_id: u32,
        from_id: u32,
        dir_x: f32,
        dir_y: f32,
        dir_z: f32,
    },
    /// Habilita/deshabilita una entidad interactuable en runtime (solo 3D).
    SetInteractable {
        id: u32,
        enabled: bool,
    },
    /// Elimina una entidad del mundo (solo 3D).
    DespawnEntity {
        id: u32,
    },
    /// Crea o reemplaza un emisor de partículas con un preset del material (solo 3D).
    AddParticleEmitter {
        id: u64,
        material: String,
        position: [f32; 3],
    },
    /// Elimina un emisor de partículas por id (solo 3D).
    RemoveParticleEmitter {
        id: u64,
    },
}
