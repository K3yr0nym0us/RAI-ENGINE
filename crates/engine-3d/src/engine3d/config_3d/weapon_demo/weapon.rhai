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

    // Taken but not in the hand: keep it out of sight under the floor.
    if engine.get_var("equipped") != ITEM {
        engine.teleport(entity.id, entity.x, -20.0, entity.z);
        return;
    }

    let player = engine.player_id();
    let body = engine.get_position(player);
    if body == () { return; }

    // Where the player looks, and the same direction flat on the floor.
    let ax = engine.play_aim_dir_x();
    let ay = engine.play_aim_dir_y();
    let az = engine.play_aim_dir_z();
    let flat = sqrt(ax * ax + az * az);
    if flat < 0.001 { return; }
    let fx = ax / flat;
    let fz = az / flat;

    // Carry the weapon in front of the player, a bit to the right.
    let x = body.x + fx * HOLD_FORWARD - fz * HOLD_RIGHT;
    let y = body.y + HOLD_HEIGHT;
    let z = body.z + fz * HOLD_FORWARD + fx * HOLD_RIGHT;
    engine.teleport(entity.id, x, y, z);
    engine.request_animation(player, "Pistol_Aim_Neutral", 35);

    // "trigger" is raised by the player's left click script.
    if engine.get_var("trigger") != true { return; }
    engine.set_var("trigger", false);
    if !engine.take_item("Bullets") {
        engine.log(ITEM + ": out of bullets");
        return;
    }

    // Shots start where the projectile template is: move it to the muzzle,
    // fire, and put it back on the table.
    let bullet = engine.find_entity("Demo Bullet");
    let rest = engine.get_position(bullet);
    if rest == () { return; }
    engine.teleport(bullet, x + ax * MUZZLE, y + ay * MUZZLE, z + az * MUZZLE);
    engine.fire_projectile(bullet, player, ax, ay, az);
    engine.teleport(bullet, rest.x, rest.y, rest.z);
}
