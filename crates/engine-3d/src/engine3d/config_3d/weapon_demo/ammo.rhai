// DEMO AMMO BOX
// Look at it and press E to take the bullets.

fn on_interact(target, actor) {
    engine.give_item(BULLETS_ITEM, BULLETS);
    engine.set_interactable(target.id, false);
    // Gone for this game; it comes back when you stop playing.
    engine.despawn_entity(target.id);
}
