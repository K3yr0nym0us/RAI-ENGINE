use super::context::ScriptEngineProfile;

pub fn api_preamble(profile: ScriptEngineProfile) -> &'static str {
    match profile {
        ScriptEngineProfile::Engine2d => API_PREAMBLE_2D,
        ScriptEngineProfile::Engine3d => API_PREAMBLE_3D,
    }
}

const API_PREAMBLE_2D: &str = r#"
let engine = #{
    log: |msg| { __engine_log(msg); },
    set_language: |language| { __engine_set_language(language); },
    set_locale: |locale| { __engine_set_locale(locale); },
    get_language: || { __engine_get_language() },
    get_locale: || { __engine_get_locale() },
    move_to: |id, x, y| { __engine_move_to(id, x, y); },
    translate: |id, dx, dy| { __engine_translate(id, dx, dy); },
    set_scale: |id, sx, sy| { __engine_set_scale(id, sx, sy); },
    play_animation: |id, name| { __engine_play_animation(id, name); },
    play_animation_restart: |id, name| { __engine_play_animation_opts(id, name, true, true); },
    play_animation_loop: |id, name, loop_| { __engine_play_animation_opts(id, name, loop_, false); },
    play_animation_ex: |id, name, loop_, restart| { __engine_play_animation_opts(id, name, loop_, restart); },
    play_animation_blend: |id, name, loop_, restart, blend| { __engine_play_animation_blend(id, name, loop_, restart, blend); },
    set_default_animation: |id, name| { __engine_set_default_animation(id, name); },
    stop_animation: |id| { __engine_stop_animation(id); },
    set_physics: |id, enabled, body_type| { __engine_set_physics(id, enabled, body_type); },
    move_entity: |id, speed, dir_x, dir_y| { __engine_move_entity(id, speed, dir_x, dir_y); },
    move_entity_facing: |id, speed, amount_x, dir_y| { __engine_move_entity_facing(id, speed, amount_x, dir_y); },
    apply_kinematic_gravity: |id, speed_x, jump_speed_y, gravity| { __engine_apply_kinematic_gravity(id, speed_x, jump_speed_y, gravity); },
    apply_kinematic_impulse: |id, dir_x, dir_y, impulse| { __engine_apply_kinematic_impulse(id, dir_x, dir_y, impulse); },
    move_entity_slide: |id, dx, dy, speed| { __engine_move_entity_slide(id, dx, dy, speed); },
    move_control: |id, speed| { __engine_move_control(id, speed); },
    set_vsync: |enabled| { __engine_set_vsync(enabled); },
    is_play_mode: || { __engine_is_play_mode() },
    mouse_world_x: || { __engine_mouse_world_x() },
    mouse_world_y: || { __engine_mouse_world_y() },
    fire_projectile: |template_id, from_id, dir_x, dir_y, dir_z| { __engine_fire_projectile(template_id, from_id, dir_x, dir_y, dir_z); },
    ui_show_menu: |screen_id| { __engine_ui_show_menu(screen_id); },
    ui_hide_menu: || { __engine_ui_hide_menu(); },
    ui_toggle_menu: |screen_id| { __engine_ui_toggle_menu(screen_id); },
    ui_is_open: || { __engine_ui_is_open() },
    ui_set_text: |key, text| { __engine_ui_set_text(key, text); },
    ui_set_visible: |key, visible| { __engine_ui_set_visible(key, visible); },
    ui_set_color: |key, r, g, b, a| { __engine_ui_set_color(key, r, g, b, a); },
    ui_add_button: |key, text, x, y, width, height| { __engine_ui_add_button(key, text, x, y, width, height); },
    ui_remove_element: |key| { __engine_ui_remove_element(key); },
    set_belt_active: |active| { __engine_set_belt_active(active); },
    activate_ui: |kind, name| { __engine_activate_ui(kind, name); },
    set_inventory_active: |active| { __engine_set_inventory_active(active); },
};
"#;

const API_PREAMBLE_3D: &str = r#"
let engine = #{
    log: |msg| { __engine_log(msg); },
    set_language: |language| { __engine_set_language(language); },
    set_locale: |locale| { __engine_set_locale(locale); },
    get_language: || { __engine_get_language() },
    get_locale: || { __engine_get_locale() },
    move_to: |id, x, y| { __engine_move_to(id, x, y); },
    translate: |id, dx, dy| { __engine_translate(id, dx, dy); },
    set_scale: |id, sx, sy| { __engine_set_scale(id, sx, sy); },
    play_animation: |id, name| { __engine_play_animation(id, name); },
    play_animation_restart: |id, name| { __engine_play_animation_opts(id, name, true, true); },
    play_animation_loop: |id, name, loop_| { __engine_play_animation_opts(id, name, loop_, false); },
    play_animation_ex: |id, name, loop_, restart| { __engine_play_animation_opts(id, name, loop_, restart); },
    play_animation_blend: |id, name, loop_, restart, blend| { __engine_play_animation_blend(id, name, loop_, restart, blend); },
    play_next_animation: |id| { __engine_play_next_animation(id); },
    set_default_animation: |id, name| { __engine_set_default_animation(id, name); },
    stop_animation: |id| { __engine_stop_animation(id); },
    set_physics: |id, enabled, body_type| { __engine_set_physics(id, enabled, body_type); },
    move_entity: |id, speed, dir_x, dir_y| { __engine_move_entity(id, speed, dir_x, dir_y); },
    move_entity_facing: |id, speed, amount_x, dir_y| { __engine_move_entity_facing(id, speed, amount_x, dir_y); },
    set_vsync: |enabled| { __engine_set_vsync(enabled); },
    is_play_mode: || { __engine_is_play_mode() },
    set_taa: |enabled| { __engine_set_taa(enabled); },
    set_camera_filter: |name, enabled| { __engine_set_camera_filter(name, enabled); },
    set_camera_filter_param: |name, value| { __engine_set_camera_filter_param(name, value); },
    set_camera_border_color: |r, g, b, a| { __engine_set_camera_border_color(r, g, b, a); },
    fp_press_key: |key| { __engine_fp_press_key(key); },
    fp_jump: || { __engine_fp_jump(); },
    fp_move: |forward, right| { __engine_fp_move(forward, right); },
    fp_sprint: || { __engine_fp_sprint(); },
    fp_crouch: || { __engine_fp_crouch(); },
    fp_set_walk_speed: |speed| { __engine_fp_set_walk_speed(speed); },
    fp_set_sprint_multiplier: |mult| { __engine_fp_set_sprint_multiplier(mult); },
    fp_set_jump_speed: |speed| { __engine_fp_set_jump_speed(speed); },
    fp_set_crouch_speed: |speed| { __engine_fp_set_crouch_speed(speed); },
    request_animation: |id, name, priority| { __engine_request_animation(id, name, priority, 1.0, true, false); },
    request_animation_ex: |id, name, priority, speed, loop_| { __engine_request_animation(id, name, priority, speed, loop_, false); },
    play_animation_once: |id, name, priority| { __engine_request_animation(id, name, priority, 1.0, false, true); },
    fp_is_crouching: || { __engine_fp_is_crouching() },
    fp_is_moving: || { __engine_fp_is_moving() },
    fp_is_moving_back: || { __engine_fp_is_moving_back() },
    fp_is_on_floor: || { __engine_fp_is_on_floor() },
    fp_is_rising: || { __engine_fp_is_rising() },
    fp_air_time: || { __engine_fp_air_time() },
    fp_ground_time: || { __engine_fp_ground_time() },
    fp_last_air_time: || { __engine_fp_last_air_time() },
    fp_look_pitch: || { __engine_fp_look_pitch() },
    set_active_player_ui: |screen_id| { __engine_set_active_player_ui(screen_id); },
    set_active_player_ui_by_name: |name| { __engine_set_active_player_ui_by_name(name); },
    get_active_player_ui: || { __engine_get_active_player_ui() },
    clear_active_player_ui: || { __engine_clear_active_player_ui(); },
    set_graphics_texture_tier: |tier| { __engine_set_graphics_texture_tier(tier); },
    get_graphics_texture_tier: || { __engine_get_graphics_texture_tier() },
    set_reflection_tier: |tier| { __engine_set_reflection_tier(tier); },
    get_reflection_tier: || { __engine_get_reflection_tier() },
    set_rt_tier: |tier| { __engine_set_rt_tier(tier); },
    set_reflection_mode: |mode| { __engine_set_reflection_mode(mode); },
    set_shadow_tier: |tier| { __engine_set_shadow_tier(tier); },
    get_shadow_tier: || { __engine_get_shadow_tier() },
    get_reflection_mode: || { __engine_get_reflection_mode() },
    get_vsync: || { __engine_get_vsync() },
    get_taa: || { __engine_get_taa() },
    ui_show_menu: |screen_id| { __engine_ui_show_menu(screen_id); },
    ui_hide_menu: || { __engine_ui_hide_menu(); },
    ui_toggle_menu: |screen_id| { __engine_ui_toggle_menu(screen_id); },
    ui_is_open: || { __engine_ui_is_open() },
    ui_set_text: |key, text| { __engine_ui_set_text(key, text); },
    ui_set_visible: |key, visible| { __engine_ui_set_visible(key, visible); },
    ui_set_color: |key, r, g, b, a| { __engine_ui_set_color(key, r, g, b, a); },
    ui_add_button: |key, text, x, y, width, height| { __engine_ui_add_button(key, text, x, y, width, height); },
    ui_remove_element: |key| { __engine_ui_remove_element(key); },
    set_belt_active: |active| { __engine_set_belt_active(active); },
    activate_ui: |kind, name| { __engine_activate_ui(kind, name); },
    set_inventory_active: |active| { __engine_set_inventory_active(active); },
    play_aim_dir_x: || { __engine_play_aim_dir_x() },
    play_aim_dir_y: || { __engine_play_aim_dir_y() },
    play_aim_dir_z: || { __engine_play_aim_dir_z() },
    interact_target: || { __engine_interact_target() },
    interact_pressed: || { __engine_interact_pressed() },
    interact_distance: || { __engine_interact_distance() },
    set_interactable: |id, enabled| { __engine_set_interactable(id, enabled); },
    despawn_entity: |id| { __engine_despawn_entity(id); },
    add_particle_emitter: |id, material, x, y, z| { __engine_add_particle_emitter(id, material, x, y, z); },
    remove_particle_emitter: |id| { __engine_remove_particle_emitter(id); },
    has_particle_emitter: |id| { __engine_has_particle_emitter(id) },
    fire_projectile: |template_id, from_id, dir_x, dir_y, dir_z| { __engine_fire_projectile(template_id, from_id, dir_x, dir_y, dir_z); },
};
"#;

pub fn wrap_user_source(profile: ScriptEngineProfile, user_source: &str) -> String {
    format!("{}\n{}", api_preamble(profile), user_source)
}

/// Script controlador de una pantalla UI Menu: usa la API completa del motor.
pub fn wrap_ui_source(profile: ScriptEngineProfile, user_source: &str) -> String {
    wrap_user_source(profile, user_source)
}

pub fn scene_script_preamble(profile: ScriptEngineProfile) -> &'static str {
    match profile {
        ScriptEngineProfile::Engine3d => SCENE_SCRIPT_PREAMBLE_3D,
        ScriptEngineProfile::Engine2d => SCENE_SCRIPT_PREAMBLE_2D,
    }
}

const SCENE_SCRIPT_PREAMBLE_2D: &str = r#"
let engine = #{
    log: |msg| { __engine_log(msg); },
    set_language: |language| { __engine_set_language(language); },
    set_locale: |locale| { __engine_set_locale(locale); },
    get_language: || { __engine_get_language() },
    get_locale: || { __engine_get_locale() },
    ui_show_menu: |screen_id| { __engine_ui_show_menu(screen_id); },
    ui_hide_menu: || { __engine_ui_hide_menu(); },
    ui_toggle_menu: |screen_id| { __engine_ui_toggle_menu(screen_id); },
    ui_is_open: || { __engine_ui_is_open() },
    ui_set_text: |key, text| { __engine_ui_set_text(key, text); },
    ui_set_visible: |key, visible| { __engine_ui_set_visible(key, visible); },
    ui_set_color: |key, r, g, b, a| { __engine_ui_set_color(key, r, g, b, a); },
    ui_add_button: |key, text, x, y, width, height| { __engine_ui_add_button(key, text, x, y, width, height); },
    ui_remove_element: |key| { __engine_ui_remove_element(key); },
    set_belt_active: |active| { __engine_set_belt_active(active); },
    activate_ui: |kind, name| { __engine_activate_ui(kind, name); },
    set_inventory_active: |active| { __engine_set_inventory_active(active); },
};
"#;

const SCENE_SCRIPT_PREAMBLE_3D: &str = r#"
let engine = #{
    log: |msg| { __engine_log(msg); },
    set_language: |language| { __engine_set_language(language); },
    set_locale: |locale| { __engine_set_locale(locale); },
    get_language: || { __engine_get_language() },
    get_locale: || { __engine_get_locale() },
    set_vsync: |enabled| { __engine_set_vsync(enabled); },
    set_taa: |enabled| { __engine_set_taa(enabled); },
    set_camera_filter: |name, enabled| { __engine_set_camera_filter(name, enabled); },
    set_camera_filter_param: |name, value| { __engine_set_camera_filter_param(name, value); },
    set_camera_border_color: |r, g, b, a| { __engine_set_camera_border_color(r, g, b, a); },
    set_graphics_texture_tier: |tier| { __engine_set_graphics_texture_tier(tier); },
    get_graphics_texture_tier: || { __engine_get_graphics_texture_tier() },
    set_reflection_tier: |tier| { __engine_set_reflection_tier(tier); },
    get_reflection_tier: || { __engine_get_reflection_tier() },
    set_rt_tier: |tier| { __engine_set_rt_tier(tier); },
    set_reflection_mode: |mode| { __engine_set_reflection_mode(mode); },
    set_shadow_tier: |tier| { __engine_set_shadow_tier(tier); },
    get_shadow_tier: || { __engine_get_shadow_tier() },
    get_reflection_mode: || { __engine_get_reflection_mode() },
    get_vsync: || { __engine_get_vsync() },
    get_taa: || { __engine_get_taa() },
    ui_show_menu: |screen_id| { __engine_ui_show_menu(screen_id); },
    ui_hide_menu: || { __engine_ui_hide_menu(); },
    ui_toggle_menu: |screen_id| { __engine_ui_toggle_menu(screen_id); },
    ui_is_open: || { __engine_ui_is_open() },
    ui_set_text: |key, text| { __engine_ui_set_text(key, text); },
    ui_set_visible: |key, visible| { __engine_ui_set_visible(key, visible); },
    ui_set_color: |key, r, g, b, a| { __engine_ui_set_color(key, r, g, b, a); },
    ui_add_button: |key, text, x, y, width, height| { __engine_ui_add_button(key, text, x, y, width, height); },
    ui_remove_element: |key| { __engine_ui_remove_element(key); },
    set_belt_active: |active| { __engine_set_belt_active(active); },
    activate_ui: |kind, name| { __engine_activate_ui(kind, name); },
    set_inventory_active: |active| { __engine_set_inventory_active(active); },
};
"#;

pub fn wrap_scene_source(profile: ScriptEngineProfile, user_source: &str) -> String {
    format!("{}\n{}", scene_script_preamble(profile), user_source)
}
