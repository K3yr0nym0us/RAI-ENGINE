// DEMO WEAPON
// Look at it and press E to take it. Press its number key to hold it (again to
// put it away) and left click to shoot. Change the values above to tune it.

// E on the weapon: it goes to the inventory, together with some bullets.
fn on_interact(target, actor) {
    if engine.item_count(ITEM) > 0 { return; }
    engine.give_item(ITEM);
    engine.give_item("Bullets", BULLETS_ON_TAKE);
    engine.set_interactable(target.id, false);
    engine.log(ITEM + ": taken");
}

// Every frame of the game.
fn update(entity, dt) {
    if engine.item_count(ITEM) == 0 { return; }
    let player = engine.player_id();

    // Taken but not in the hand: let go of it and hide it.
    if engine.get_var("equipped") != ITEM {
        engine.detach(entity.id);
        engine.set_visible(entity.id, false);
        return;
    }

    // In the hand: HAND is a socket or a bone of the player, so the weapon
    // follows the animation on its own.
    engine.set_visible(entity.id, true);
    engine.attach(entity.id, player, HAND);
    // Turn it with the view. The barrel of these models is their X axis, so a
    // quarter turn brings it to the front and the up/down look goes to "roll".
    engine.set_rotation(entity.id, engine.fp_look_yaw() + PI() / 2.0, 0.0, engine.fp_look_pitch());
    engine.request_animation(player, "Pistol_Aim_Neutral", 35);

    // Left click shoots, once per press.
    if !engine.key_pressed("MOUSE_LEFT") { return; }
    if !engine.take_item("Bullets") {
        engine.log(ITEM + ": out of bullets");
        return;
    }

    // Shots start where the projectile template is: give it this weapon's
    // speed, move it to the muzzle, fire, and put it back on the table.
    let bullet = engine.find_entity("Demo Bullet");
    let rest = engine.get_position(bullet);
    if rest == () { return; }
    let ax = engine.play_aim_dir_x();
    let ay = engine.play_aim_dir_y();
    let az = engine.play_aim_dir_z();
    engine.set_projectile(bullet, #{ speed: SPEED, lifetime: LIFETIME });
    engine.teleport(bullet, entity.x + ax * MUZZLE, entity.y + ay * MUZZLE, entity.z + az * MUZZLE);
    engine.fire_projectile(bullet, player, ax, ay, az);
    engine.teleport(bullet, rest.x, rest.y, rest.z);
}
