// DEMO WEAPON
// Everything about this weapon is here: copy the script to another model,
// change the values above and SOUNDS, and it works with the same keys.
// Look at it and press E to take it, press the number of its belt slot to hold
// it, left click to shoot and R to play its reload.

// E on the weapon: it goes to the first free belt slot, with some bullets.
fn on_interact(target, actor) {
    if engine.item_count(ITEM) > 0 { return; }
    engine.give_item(ITEM);
    engine.give_item(BULLETS, BULLETS_ON_TAKE);
    // The picture of each slot: a snapshot of a model, or an image file path.
    engine.set_item_icon(ITEM, target.id);
    engine.set_item_icon(BULLETS, BULLET);
    engine.set_interactable(target.id, false);
    let at = engine.get_position(target.id);
    if at != () {
        engine.play_sound_at(SOUNDS.pickup.id, at.x, at.y, at.z, SOUNDS.pickup.volume, SOUNDS.pickup.pitch);
    } else {
        engine.play_sound(SOUNDS.pickup.id);
    }
    engine.log(ITEM + ": taken");
}

// Every frame of the game.
fn update(entity, dt) {
    let held_key = "held:" + ITEM;
    if engine.item_count(ITEM) == 0 {
        engine.set_var(held_key, false);
        return;
    }
    let player = engine.player_id();
    let held = engine.get_var(held_key) == true;

    // Taken but its slot is not selected: let go of it and hide it.
    if engine.selected_item() != ITEM {
        if held {
            engine.set_var(held_key, false);
            let at = engine.get_position(player);
            if at != () {
                engine.play_sound_at(SOUNDS.holster.id, at.x, at.y, at.z, SOUNDS.holster.volume, SOUNDS.holster.pitch);
            } else {
                engine.play_sound(SOUNDS.holster.id);
            }
        }
        engine.detach(entity.id);
        engine.set_visible(entity.id, false);
        return;
    }

    // Just held: play its equip sound while it goes into the hand.
    if !held {
        engine.set_var(held_key, true);
        let at = engine.get_position(player);
        if at != () {
            engine.play_sound_at(SOUNDS.equip.id, at.x, at.y, at.z, SOUNDS.equip.volume, SOUNDS.equip.pitch);
        } else {
            engine.play_sound(SOUNDS.equip.id);
        }
    }

    // In the hand. SOCKET is on the player: where the weapon sits in the hand
    // and how it is turned are edited there.
    engine.set_visible(entity.id, true);
    engine.attach(entity.id, player, SOCKET);
    engine.request_animation(player, AIM_ANIMATION, 35);
    // Raise or lower the barrel with the view.
    let pitch = engine.fp_look_pitch();
    engine.set_attach_tilt(entity.id, pitch);

    // R reloads the weapon (single sound event).
    if engine.key_pressed("R") {
        let at = engine.get_position(player);
        if at != () {
            engine.play_sound_at(SOUNDS.reload.id, at.x, at.y, at.z, SOUNDS.reload.volume, SOUNDS.reload.pitch);
        } else {
            engine.play_sound(SOUNDS.reload.id);
        }
    }

    // Left click shoots, once per press.
    if !engine.key_pressed("MOUSE_LEFT") { return; }

    // Where the player looks, and "up" as seen on screen.
    let ax = engine.play_aim_dir_x();
    let ay = engine.play_aim_dir_y();
    let az = engine.play_aim_dir_z();
    let yaw = engine.fp_look_yaw();
    let ux = sin(yaw) * sin(pitch);
    let uy = cos(pitch);
    let uz = cos(yaw) * sin(pitch);

    // The shot starts at the end of the barrel and flies where you look.
    let x = entity.x + ax * MUZZLE_FORWARD + ux * MUZZLE_UP;
    let y = entity.y + ay * MUZZLE_FORWARD + uy * MUZZLE_UP;
    let z = entity.z + az * MUZZLE_FORWARD + uz * MUZZLE_UP;
    if !engine.take_item(BULLETS) {
        engine.play_sound_at(SOUNDS.empty.id, x, y, z, SOUNDS.empty.volume, SOUNDS.empty.pitch);
        engine.log(ITEM + ": out of bullets");
        return;
    }
    engine.play_sound_at(SOUNDS.shot.id, x, y, z, SOUNDS.shot.volume, SOUNDS.shot.pitch);
    engine.set_projectile(BULLET, #{ speed: SPEED, lifetime: LIFETIME });
    engine.fire_projectile_at(BULLET, player, x, y, z, ax, ay, az);
}
