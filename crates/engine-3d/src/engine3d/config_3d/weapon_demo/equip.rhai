// DEMO: hold or put away a weapon you have taken.

fn on_press(entity, control_key) {
    if engine.item_count(WEAPON) == 0 { return; }
    if engine.get_var("equipped") == WEAPON {
        engine.set_var("equipped", "");
    } else {
        engine.set_var("equipped", WEAPON);
    }
}
