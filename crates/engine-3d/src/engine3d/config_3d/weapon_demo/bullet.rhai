// DEMO BULLET
// The template every demo weapon fires. This runs when one of its shots hits
// something; "target" is () when what was hit is not an entity.

fn on_projectile_hit(projectile, target) {
    if target != () {
        engine.log("Shot hit entity " + target.id);
    }
}
