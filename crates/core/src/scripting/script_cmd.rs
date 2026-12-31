use crate::player_ui::script_hud::InventoryView;

/// Partial particle emitter configuration. `None` keeps the current value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParticleEmitterPatch {
    pub enabled: Option<bool>,
    pub position: Option<[f32; 3]>,
    pub radius: Option<f32>,
    pub rate: Option<f32>,
    pub max_particles: Option<u32>,
    pub velocity: Option<[f32; 3]>,
    pub spread: Option<f32>,
    pub size: Option<f32>,
    pub size_variation: Option<f32>,
    pub life: Option<f32>,
    pub life_variation: Option<f32>,
    pub gravity: Option<f32>,
    pub drag: Option<f32>,
    pub turbulence: Option<f32>,
    pub cohesion: Option<f32>,
    pub ground_y: Option<f32>,
    pub spin: Option<f32>,
    pub wind: Option<[f32; 2]>,
    pub billboard: Option<u32>,
    pub intensity: Option<f32>,
    pub soft: Option<bool>,
    pub softness: Option<f32>,
    pub ground_collision: Option<bool>,
    pub accumulate: Option<bool>,
    pub splash: Option<bool>,
    pub bounciness: Option<f32>,
    pub friction: Option<f32>,
    pub size_end: Option<f32>,
    pub stretch: Option<f32>,
    pub color: Option<[f32; 3]>,
    pub range: Option<f32>,
    pub cast_shadows: Option<bool>,
    pub light_enabled: Option<bool>,
    pub flicker: Option<f32>,
}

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
        animation_id: String,
    },
    /// `engine.play_animation_ex/blend`: explicit loop/restart and optional
    /// crossfade duration (seconds) for 3D model clips; 2D ignores extras.
    PlayAnimationWithOptions {
        id: u32,
        animation_id: String,
        loop_: bool,
        restart: bool,
        blend_s: f32,
    },
    /// Reproduce la siguiente animación disponible de una entidad, en ciclo.
    PlayNextAnimation {
        id: u32,
    },
    SetDefaultAnimation {
        id: u32,
        animation_id: String,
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
    /// Walk intent for this frame, each axis in -1..=1.
    PlayControllerMove {
        forward: f32,
        right: f32,
    },
    PlayControllerSprint,
    PlayControllerCrouch,
    PlayControllerSetWalkSpeed(f32),
    PlayControllerSetSprintMultiplier(f32),
    PlayControllerSetJumpSpeed(f32),
    PlayControllerSetCrouchSpeed(f32),
    /// Asks for a clip this frame; the highest priority per entity plays.
    RequestAnimation {
        id: u32,
        animation_id: String,
        priority: i32,
        speed: f32,
        loop_: bool,
        /// Keeps asking on its own until the clip ends or is outranked.
        once: bool,
    },
    SetVsync {
        enabled: bool,
    },
    SetTaa {
        enabled: bool,
    },
    /// Activa/desactiva un filtro de cámara por nombre (solo 3D).
    SetCameraFilter {
        name: String,
        enabled: bool,
    },
    /// Fija un parámetro numérico de filtro de cámara por nombre (solo 3D).
    SetCameraFilterParam {
        name: String,
        value: f32,
    },
    /// Fija el color RGBA de los bordes de color de la cámara (solo 3D).
    SetCameraBorderColor {
        color: [f32; 4],
    },
    SetActivePlayerUiScreen {
        screen_id: String,
    },
    ClearActivePlayerUiScreen,
    /// Picks the active hud, inventory, belt or life bar by id; an empty id
    /// leaves none.
    ActivateUi {
        kind: String,
        id: String,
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
    /// Absolute move on the three axes, player included (3D).
    Teleport {
        id: u32,
        position: [f32; 3],
    },
    /// Load another scene of the project by id (3D).
    LoadScene {
        scene_id: u32,
    },
    /// Run the current level again from the start (3D).
    RestartLevel,
    /// Inventory to show in the HUD slots.
    ShowInventory {
        view: InventoryView,
    },
    /// Use a picture of an entity's model as the icon of an item (3D).
    SetItemIconFromEntity {
        item_id: String,
        entity: u32,
    },
    HudSetText {
        id: u32,
        text: String,
    },
    HudSetVisible {
        id: u32,
        visible: bool,
    },
    /// Abre una pantalla UI Menu durante play (solo 3D).
    UiShowMenu {
        screen_id: String,
    },
    UiHideMenu,
    /// A sound slot of the open menu, as the menu editor stores it.
    UiSetSound {
        target: String,
        slot: String,
        value: String,
    },
    /// Built-in or project sound by id.
    PlaySound {
        name: String,
    },
    /// Built-in or project sound by id, with gain and playback rate, at a 3D
    /// world position.
    PlaySoundAt {
        name: String,
        position: [f32; 3],
        volume: f32,
        pitch: f32,
    },
    /// Footstep sound chosen by the script: the engine applies the footstep
    /// mix, a random pitch inside the configured spread and the maximum
    /// hearing distance (3D).
    PlayFootstep {
        sound: String,
        position: [f32; 3],
        volume: f32,
    },
    /// Changes one footstep setting by key (`master_volume`, `stride`, ...)
    /// for the rest of play (3D).
    SetFootstepSetting {
        key: String,
        value: f32,
    },
    /// Turns an entity's footsteps on or off and sets its intensity
    /// multiplier for the rest of play (3D).
    SetFootstepEntity {
        id: u32,
        enabled: bool,
        intensity: f32,
    },
    UiToggleMenu {
        screen_id: String,
    },
    /// Cambia el texto de un botón del menú abierto (por `key`).
    UiSetText {
        id: u32,
        text: String,
    },
    UiSetVisible {
        id: u32,
        visible: bool,
    },
    UiSetColor {
        id: u32,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    },
    /// Crea un botón en el menú abierto (layout desde Rhai).
    UiAddButton {
        id: u32,
        text: String,
        center_x: f32,
        center_y: f32,
        width: f32,
        height: f32,
    },
    UiRemoveElement {
        id: u32,
    },
    /// Daña la barra de vida ACTIVA (clamp `0..=max` en el motor).
    DamageLife {
        amount: f32,
    },
    /// Cura la barra de vida ACTIVA (clamp `0..=max` en el motor).
    HealLife {
        amount: f32,
    },
    /// Fija la vida actual de la barra ACTIVA (clamp `0..=max`).
    SetLife {
        value: f32,
    },
    SetMaxLife {
        value: f32,
    },
    /// Activa/desactiva el grupo Belt de la pantalla de jugador activa.
    SetBeltActive {
        active: bool,
    },
    /// Activa/desactiva las pantallas de menú «Inventory» (deshabilitada no
    /// abre por su tecla y se cierra si estaba abierta).
    SetInventoryActive {
        active: bool,
    },
    FireProjectile {
        template_id: u32,
        from_id: u32,
        dir_x: f32,
        dir_y: f32,
        dir_z: f32,
        /// Where the shot starts; `None` = at the template (3D).
        origin: Option<[f32; 3]>,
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
        config: Option<ParticleEmitterPatch>,
    },
    /// Updates only the given keys of an existing particle emitter (3D).
    SetParticleEmitter {
        id: u64,
        patch: ParticleEmitterPatch,
    },
    /// Tilts an attached entity up or down on top of its socket (3D).
    SetAttachTilt {
        id: u32,
        pitch: f32,
    },
    /// Orientation in radians: yaw around +Y, then pitch, then roll (3D).
    SetRotation {
        id: u32,
        yaw: f32,
        pitch: f32,
        roll: f32,
    },
    /// Carries `id` on a socket or bone of `parent`; empty socket means the
    /// parent's origin (3D).
    Attach {
        id: u32,
        parent: u32,
        socket: String,
    },
    Detach {
        id: u32,
    },
    SetVisible {
        id: u32,
        visible: bool,
    },
    /// Changes a projectile template for the rest of play (3D).
    SetProjectile {
        id: u32,
        speed: Option<f32>,
        lifetime_s: Option<f32>,
    },
    /// Elimina un emisor de partículas por id (solo 3D).
    RemoveParticleEmitter {
        id: u64,
    },
}
