// BELT SLOT
// The same script is on keys 1 to 9: each one selects the belt slot with its
// number, whatever it holds. The same key again empties the hands.

fn on_press(entity, control_key) {
    let slot = parse_int(control_key);
    if engine.selected_slot() == slot {
        engine.select_slot(0);
    } else {
        engine.select_slot(slot);
    }
}
