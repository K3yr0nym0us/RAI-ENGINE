# Rhai scripting

Sandboxed: no files, network or modules; only engine.*, tr functions and plain Rhai. Entity ids are saved; numbers may be int or decimal.

## Callbacks (all optional)
- Entity: on_start(entity), update(entity, dt), on_stop(entity). entity has id, x, y, z, scale_x, scale_y, animations.
- Entity events: on_trigger_enter(trigger, actor); on_interact(target, actor) (3D, needs set_interactable); on_projectile_hit(projectile, target) (3D: hit entity and template; projectile = id, template_id, shooter_id (-1 none), x, y, z, bounced; target = entity or ()).
- Control scripts (one per key or button): loose body, or on_press(entity, control_key) once per press and on_keep(entity, control_key) every held frame.
- Scene script: on_scene_start(), on_scene_tick(dt). No projectiles or player control there.
- Menu screen script: on_ui_start(), on_ui_click(key), on_ui_close(). Button: on_click(). Inventory: on_ui_drop(from_key,to_key) mouse drag, on_ui_key(key,hovered_key) 1..9. Life bar: on_life_change(key, value, max).
- engine exists only inside callbacks, not helper fns. Reloading a same-named script reruns on_start.

## Entities
- engine.find_entity(name) id or -1; engine.player_id(); engine.get_position(id) map {x,y,z} or (); engine.log(message)
- engine.move_to(id,x,y), engine.translate(id,dx,dy): no physics
- engine.move_entity(id,speed,dir_x,dir_y), engine.move_entity_facing(id,speed,amount_x,dir_y): with collisions
- engine.set_scale(id,sx,sy); engine.set_physics(id,enabled,"dynamic"|"static")
- 3D: engine.teleport(id,x,y,z); engine.despawn_entity(id); engine.set_interactable(id,enabled)
- 3D, play only, never saved: engine.set_visible(id,visible); engine.set_rotation(id,yaw,pitch,roll) radians, yaw 0 faces -Z, positive turns left, ignored for the player; engine.attach(id,parent,socket) socket or bone name, "" = origin; engine.detach(id); engine.set_attach_tilt(id,radians) view tilt over the socket turn

## State, life, HUD
- engine.set_var(name,value), engine.get_var(name): shared, kept across scenes, cleared on Stop
- engine.give_item(name) or (name,count); engine.take_item(name) or (name,count) false if not enough; engine.item_count(name)
- Slots: belt_N and slot_N are one N, new items take the lowest free. engine.select_slot(n) (0 none), engine.selected_slot(), engine.selected_item(), engine.slot_item(n), engine.move_item(from,to) (swaps). Selected belt slot looks like belt_1 in the HUD editor
- engine.set_item_icon(name,image_path_or_entity_id): slot picture; entity (3D) = its model
- engine.life(), engine.set_life(v), engine.damage_life(n), engine.heal_life(n), engine.set_max_life(v). 0 does nothing by itself
- engine.hud_set_text(target,text), engine.hud_set_visible(target,visible): target = button key or element id
- engine.activate_ui(kind,name) kind "hud", "inventory", "belt", "life"; "" = none. engine.set_belt_active(b), engine.set_inventory_active(b)
- 3D HUD choice: engine.set_active_player_ui(screen_id), engine.set_active_player_ui_by_name(name), engine.get_active_player_ui(), engine.clear_active_player_ui()

## Menus (screen must exist)
engine.ui_show_menu(id), engine.ui_hide_menu(), engine.ui_toggle_menu(id), engine.ui_is_open(), engine.ui_set_text(key,text), engine.ui_set_visible(key,v), engine.ui_set_color(key,r,g,b,a), engine.ui_add_button(key,text,x,y,w,h) NDC, engine.ui_remove_element(key), engine.play_sound(name)

## Input and aiming
- engine.key_pressed(name): true on the press frame. "A".."Z", "0".."9", "SPACE", "MOUSE_LEFT", gamepad "GAMEPAD_A", "GAMEPAD_RB", "GAMEPAD_D-UP". Silent while a menu is open
- 3D: engine.interact_target() id or -1, engine.interact_pressed(), engine.interact_distance(); engine.play_aim_dir_x(), engine.play_aim_dir_y(), engine.play_aim_dir_z()

## Player controller (3D, control or entity scripts)
- engine.fp_move(forward,right) each -1..1 for this frame; engine.fp_sprint(); engine.fp_crouch() (dives in deep water); engine.fp_jump() (swims up)
- engine.fp_set_walk_speed(v), engine.fp_set_sprint_multiplier(m), engine.fp_set_jump_speed(v), engine.fp_set_crouch_speed(v)
- engine.fp_is_crouching(), engine.fp_is_moving(), engine.fp_is_moving_back(), engine.fp_is_on_floor(), engine.fp_is_rising(), engine.fp_air_time(), engine.fp_ground_time(), engine.fp_last_air_time()
- engine.fp_look_yaw(), engine.fp_look_pitch() radians; set_rotation(id, yaw, pitch, 0) with them aims a model's -Z where the player looks
- engine.fp_press_key(key): legacy. A control script calling none of fp_move, fp_sprint, fp_crouch, fp_jump lets its own key (WASD, SHIFT, SPACE, CTRL, C) act

## Animation
- engine.play_animation(id,name): loops, no restart if already playing; engine.play_animation_restart(id,name), engine.play_animation_loop(id,name,loop), engine.play_animation_ex(id,name,loop,restart), engine.play_animation_blend(id,name,loop,restart,seconds)
- engine.set_default_animation(id,name), engine.stop_animation(id); 3D: engine.play_next_animation(id)
- 3D per-frame requests, highest priority wins: engine.request_animation(id,name,priority), engine.request_animation_ex(id,name,priority,speed,loop), engine.play_animation_once(id,name,priority)

## Projectiles and particles
- engine.fire_projectile(template_id,from_id,dir_x,dir_y,dir_z): starts at the template; from_id is only excluded from hits (0 none). 3D zero direction = muzzle or -Z; 2D ignores dir_z
- 3D: engine.fire_projectile_at(template_id,from_id,x,y,z,dir_x,dir_y,dir_z) from x,y,z. Mesh follows the flight; template nose = -Z
- 3D: engine.set_projectile(id, #{ speed: 0..500, lifetime: 0.05..60 }) for later shots
- 3D: engine.add_particle_emitter(id,material,x,y,z) material fire, smoke, fog, rain, snow, sand, water; engine.remove_particle_emitter(id), engine.has_particle_emitter(id)

## Levels and play state
engine.is_play_mode(); 3D: engine.load_scene(name) keeps life, variables, inventory; engine.restart_level() resets them to how they were on entry

## Graphics and camera (3D)
- engine.set_camera_filter(name,on) "pixelated", "vhs", "blur", "color_borders", "black_and_white"; engine.set_camera_filter_param(name,v) "pixel_scale" 1..16, "vhs_intensity" 0..1, "blur_radius" 0..16, "border_thickness" 0..128; engine.set_camera_border_color(r,g,b,a)
- Tiers "off".."ultra": engine.set_shadow_tier(t), engine.get_shadow_tier(), engine.set_reflection_tier(t), engine.get_reflection_tier(), engine.set_rt_tier(t); engine.set_reflection_mode(m) "off", "ssr", "rt", engine.get_reflection_mode()
- engine.set_graphics_texture_tier(t) "low".."ultra", engine.get_graphics_texture_tier(); engine.set_taa(b), engine.get_taa(), engine.get_vsync()
- engine.set_vsync(b) (both engines)

## 2D only
engine.move_control(id,speed) direction from the bound key; engine.move_entity_slide(id,dx,dy,speed); engine.apply_kinematic_gravity(id,speed_x,jump_speed_y,gravity) kinematic bodies in play; engine.apply_kinematic_impulse(id,dir_x,dir_y,impulse); engine.mouse_world_x(), engine.mouse_world_y()

## Text and language
engine.set_language(tag), engine.get_language(), engine.set_locale(tag), engine.get_locale(). Globals: tr(key), tr(key,source), tr_n(key,count), tr_n(key,count,source), tr_fmt(key,map), tr_fmt(key,map,source)

## Examples
```rhai
// A door that needs a key
fn on_interact(target, actor) {
    if engine.take_item("Key") { engine.despawn_entity(target.id); }
    else { engine.hud_set_text("hint", "Locked"); }
}
```
```rhai
// Control script body for the forward key
engine.fp_move(1, 0);
```
