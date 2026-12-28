//! Who decides what a control binding does on the 3D play character.

/// Calls that make a control script choose the player action by itself.
const INTENT_CALLS: [&str; 4] = [
    "engine.fp_move(",
    "engine.fp_sprint(",
    "engine.fp_crouch(",
    "engine.fp_jump(",
];

/// `true` when the script names its player action, so the name of the key it
/// is bound to must not move the player. Scripts without any of these calls
/// is bound to must not move the player. In scripts without any of these calls
/// the bound key name (W, A, S, D, SHIFT, SPACE, CTRL, C)
///
/// The answer comes from the source text, not from what ran this frame, so a
/// call inside an `if` still counts. Comments are ignored.
#[must_use]
pub fn script_declares_movement(source: &str) -> bool {
    let code = strip_comments(source);
    INTENT_CALLS.iter().any(|call| code.contains(call))
}

fn strip_comments(source: &str) -> String {
    let mut code = String::with_capacity(source.len());
    let mut chars = source.chars().peekable();
    let mut quote = None;
    while let Some(c) = chars.next() {
        if let Some(open) = quote {
            code.push(c);
            if c == '\\' {
                code.extend(chars.next());
            } else if c == open {
                quote = None;
            }
        } else if c == '/' && chars.peek() == Some(&'/') {
            while chars.next_if(|next| *next != '\n').is_some() {}
        } else if c == '/' && chars.peek() == Some(&'*') {
            chars.next();
            let mut previous = ' ';
            for next in chars.by_ref() {
                if previous == '*' && next == '/' {
                    break;
                }
                previous = next;
            }
            code.push(' ');
        } else {
            if matches!(c, '"' | '`' | '\'') {
                quote = Some(c);
            }
            code.push(c);
        }
    }
    code
}

#[cfg(test)]
mod tests {
    use super::script_declares_movement;

    #[test]
    fn only_real_intent_calls_count() {
        assert!(script_declares_movement("engine.fp_move(1, 0);"));
        assert!(script_declares_movement(
            "if engine.fp_is_on_floor() { engine.fp_jump(); }"
        ));
        assert!(!script_declares_movement("engine.fp_set_walk_speed(4.0);"));
        assert!(!script_declares_movement(
            "// engine.fp_move(1, 0);\n/* engine.fp_sprint(); */\n"
        ));
        assert!(script_declares_movement(
            "let url = \"http://x\"; engine.fp_crouch();"
        ));
    }
}
