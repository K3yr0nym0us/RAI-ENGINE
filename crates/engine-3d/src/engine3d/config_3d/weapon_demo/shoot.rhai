// DEMO: left click shoots the weapon you are holding. The weapon's own script
// reads "trigger" and fires.

fn on_press(entity, control_key) {
    let held = engine.get_var("equipped");
    if held != () && held != "" {
        engine.set_var("trigger", true);
    }
}
