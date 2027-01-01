# Rhai scripting

Sandboxed: engine.*,tr,plain Rhai. IDs stable;names shown only. Numbers: int/decimal.

## Callbacks (all optional)
- Entity: on_start(entity),update(entity,dt),on_stop(entity). entity: id,x,y,z,scale_x,scale_y,animations.
- Events: on_trigger_enter(trigger,actor);on_interact(target,actor) (3D,set_interactable);on_projectile_hit(projectile,target) (3D: id,template_id,shooter_id(-1 none),x,y,z,bounced;target=entity or ()).
- Control (one per key/button): loose body,or on_press(entity,control_key),on_keep(entity,control_key) held.
- Scene: on_scene_start(),on_scene_tick(dt). No projectiles/player control.
- Menu: on_ui_start(),on_ui_click(id),on_ui_close(). Button: on_click(). Inventory: on_ui_drop(from_id,to_id),on_ui_key(key,hovered_id) 1..9. Life bar: on_life_change(id,value,max).
- engine only in callbacks. Reloading a script (same id) reruns on_start.

## Entities
- engine.player_id();engine.get_position(id) {x,y,z} or ();entity ids are stable numbers;engine.log(msg)
- engine.move_to(id,x,y),engine.translate(id,dx,dy): no physics;engine.move_entity(id,speed,dir_x,dir_y),engine.move_entity_facing(id,speed,amount_x,dir_y): with collisions
- engine.set_scale(id,sx,sy);engine.set_physics(id,enabled,"dynamic"|"static")
- 3D: engine.teleport(id,x,y,z);engine.despawn_entity(id);engine.set_interactable(id,enabled)
- 3D: engine.set_visible(id,visible);engine.set_rotation(id,yaw,pitch,roll) rad,yaw 0 faces -Z,+ left,ignored for player;engine.attach(id,parent,socket_id) socket ID,""=origin;engine.detach(id);engine.set_attach_tilt(id,rad) tilt over socket

## State,life,HUD
- engine.set_var(k,v),engine.get_var(k): shared across scenes,cleared on Stop;engine.give_item(id[,n]),engine.take_item(id[,n]),engine.item_count(id) (registered)
- Slots: belt_N/slot_N are one N. engine.select_slot(n) (0 none),engine.selected_slot(),engine.selected_item(),engine.slot_item(n),engine.move_item(from,to) swaps;engine.set_item_icon(id,image_or_entity)
- engine.life(),engine.set_life(v),engine.damage_life(n),engine.heal_life(n),engine.set_max_life(v);0 no-op
- engine.hud_set_text(target,text),engine.hud_set_visible(target,visible): element id
- engine.activate_ui(kind,id) kind "hud","inventory","belt","life","" = none;engine.set_belt_active(b),engine.set_inventory_active(b)
- 3D HUD: engine.set_active_player_ui(screen_id),engine.get_active_player_ui(),engine.clear_active_player_ui()

## Menus and sounds
ById. engine.ui_slot(id) slot number. engine.ui_show_menu(id),engine.ui_hide_menu(),engine.ui_toggle_menu(id),engine.ui_is_open(),engine.ui_set_text(id,text),engine.ui_set_visible(id,v),engine.ui_set_color(id,r,g,b,a),engine.ui_add_button(id,text,x,y,w,h) NDC (0 = new),engine.ui_remove_element(id)
- engine.ui_sound(target,slot),engine.ui_set_sound(target,slot,v);target: element id or screen id;slot hover/select (open/back: screen id);v: sound id,"@builtin","@none","".
- engine.play_sound(id) at UI volume;engine.play_sound_at(id,x,y,z,volume,pitch): sound id at a 3D point (2D ignores position).

## Footsteps (3D)
- Steps: default sound unless the biome/surface has an assigned sound. Ids: built-in/project; empty = default.
- engine.play_footstep(sound,x,y,z,volume): built-in/project sound id at a point;applies master volume,random pitch spread,max distance.
- engine.footstep_settings(): #{master_volume,pitch_variation,stride,max_distance,run_intensity,crouch_intensity}.
- engine.set_footstep_setting(key,value): keys: above (master_volume 0..2,pitch_variation 0..0.5,stride 0.2..3,max_distance 2..200,run_intensity 0.5..2,crouch_intensity 0..1.5).
- engine.set_footstep_entity(id,enabled,intensity): per entity. Default walkers: player,characters,NPCs,character/animal/creature models (true opts in);never attached/hidden/non-selectable or projectiles. Set in play: until stop/restart/scene load. While editing: survives play,unsaved,reset on project load/scene switch.
Footstep mix and biome sounds are saved.

## Input and aiming
- engine.key_pressed(name): "A".."Z","0".."9","SPACE","MOUSE_LEFT",gamepad "GAMEPAD_A".. Silent while a menu is open
- 3D: engine.interact_target() id or -1,engine.interact_pressed(),engine.interact_distance();engine.play_aim_dir_x(),engine.play_aim_dir_y(),engine.play_aim_dir_z()

## Player controller (3D)
- engine.fp_move(forward,right) each -1..1 this frame;engine.fp_sprint();engine.fp_crouch() (dives in deep water);engine.fp_jump() (swims up);engine.fp_press_key(key) (without fp_move/sprint/crouch/jump the bound key acts)
- engine.fp_set_walk_speed(v),engine.fp_set_sprint_multiplier(m),engine.fp_set_jump_speed(v),engine.fp_set_crouch_speed(v)
- engine.fp_is_crouching(),engine.fp_is_moving(),engine.fp_is_moving_back(),engine.fp_is_on_floor(),engine.fp_is_rising(),engine.fp_air_time(),engine.fp_ground_time(),engine.fp_last_air_time()
- engine.fp_look_yaw(),engine.fp_look_pitch() rad;set_rotation(id,yaw,pitch,0) aims a model's -Z where the player looks

## Animation
`anim`: animation id (`anim_...`),not name.
- engine.play_animation(id,anim) loops,no restart if playing;engine.play_animation_restart(id,anim),engine.play_animation_loop(id,anim,loop),engine.play_animation_ex(id,anim,loop,restart),engine.play_animation_blend(id,anim,loop,restart,seconds);engine.set_default_animation(id,anim),engine.stop_animation(id);3D: engine.play_next_animation(id); engine.play_piece_animation(id,clip),engine.reverse_piece_animation(id,clip),engine.stop_piece_animation(id,clip)
- 3D per frame,highest priority wins: engine.request_animation(id,anim,priority),engine.request_animation_ex(id,anim,priority,speed,loop),engine.play_animation_once(id,anim,priority)

## Projectiles and particles
- engine.fire_projectile(template_id,from_id,dir_x,dir_y,dir_z): from_id only excluded from hits (0 none);3D zero dir = socket id or -Z;2D ignores dir_z
- 3D: engine.fire_projectile_at(template_id,from_id,x,y,z,dir_x,dir_y,dir_z);template nose = -Z;engine.set_projectile(id,#{speed:0..500,lifetime:0.05..60})
- 3D: engine.add_particle_emitter(id,material,x,y,z[,cfg]) fire,smoke,fog,rain,snow,sand,water,light;engine.set_particle_emitter(id,cfg) patch(build.md);engine.get_particle_emitter(id) map;engine.remove_particle_emitter(id),engine.has_particle_emitter(id)

## Levels and play state
engine.is_play_mode();3D: engine.load_scene(scene_id) keeps life,variables,inventory;engine.restart_level() resets them to entry

## Graphics and camera (3D)
- engine.set_camera_filter(name,on) "pixelated","vhs","blur","color_borders","black_and_white";engine.set_camera_filter_param(name,v) "pixel_scale" 1..16,"vhs_intensity" 0..1,"blur_radius" 0..16,"border_thickness" 0..128;engine.set_camera_border_color(r,g,b,a)
- "off".."ultra": engine.set_shadow_tier(t),engine.get_shadow_tier(),engine.set_reflection_tier(t),engine.get_reflection_tier(),engine.set_rt_tier(t);engine.set_reflection_mode(m) "off","ssr","rt",engine.get_reflection_mode();engine.set_graphics_texture_tier(t),engine.get_graphics_texture_tier()
- engine.set_taa(b),engine.get_taa(),engine.get_vsync(),engine.set_vsync(b)

## 2D only
engine.move_control(id,speed);engine.move_entity_slide(id,dx,dy,speed);engine.apply_kinematic_gravity(id,speed_x,jump_speed_y,gravity);engine.apply_kinematic_impulse(id,dir_x,dir_y,impulse);engine.mouse_world_x(),engine.mouse_world_y()

## Text and language
engine.set_language(tag),engine.get_language(),engine.set_locale(tag),engine.get_locale(). Globals: tr(key[,source]),tr_n(key,count[,source]),tr_fmt(key,map[,source])
