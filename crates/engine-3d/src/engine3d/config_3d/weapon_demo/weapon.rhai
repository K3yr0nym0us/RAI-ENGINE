// DEMO WEAPON
// Everything about this weapon is here: copy the script to another model,
// change the values above and it works with the same keys.
// Look at it and press E to take it, press the number of its belt slot to hold
// it and left click to shoot.

// E on the weapon: it goes to the first free belt slot, with some bullets.
fn on_interact(target, actor) {
    if engine.item_count(ITEM) > 0 { return; }
    engine.give_item(ITEM);
    engine.give_item("Bullets", BULLETS_ON_TAKE);
    // The picture of each slot: a snapshot of a model, or an image file path.
    engine.set_item_icon(ITEM, target.id);
    engine.set_item_icon("Bullets", engine.find_entity(BULLET));
    engine.set_interactable(target.id, false);
    engine.log(ITEM + ": taken");
}

// Every frame of the game.
fn update(entity, dt) {
    if engine.item_count(ITEM) == 0 { return; }
    let player = engine.player_id();

    // Taken but its slot is not selected: let go of it and hide it.
    if engine.selected_item() != ITEM {
        engine.detach(entity.id);
        engine.set_visible(entity.id, false);
        return;
    }

    // In the hand. SOCKET is on the player: where the weapon sits in the hand
    // and how it is turned are edited there.
    engine.set_visible(entity.id, true);
    engine.attach(entity.id, player, SOCKET);
    engine.request_animation(player, "Pistol_Aim_Neutral", 35);
    // Raise or lower the barrel with the view.
    let pitch = engine.fp_look_pitch();
    engine.set_attach_tilt(entity.id, pitch);

    // Left click shoots, once per press.
    if !engine.key_pressed("MOUSE_LEFT") { return; }
    if !engine.take_item("Bullets") {
        engine.log(ITEM + ": out of bullets");
        return;
    }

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
    let bullet = engine.find_entity(BULLET);
    engine.set_projectile(bullet, #{ speed: SPEED, lifetime: LIFETIME });
    engine.fire_projectile_at(bullet, player, x, y, z, ax, ay, az);
}
