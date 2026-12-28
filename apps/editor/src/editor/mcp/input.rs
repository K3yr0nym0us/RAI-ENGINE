//! `editor_action` `simulate_input`: parses the arguments into engine input.

use rai_engine_3d::host::InjectedInput;
use serde_json::Value;

pub(crate) fn parse(args: &Value) -> Result<InjectedInput, String> {
    let kind = args
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| "simulate_input requires args.type".to_string())?;
    let key = || {
        args.get("key")
            .and_then(Value::as_str)
            .map(str::to_string)
            .ok_or_else(|| format!("{kind} requires args.key"))
    };
    let angle = |name: &str| match args.get(name) {
        None => Ok(0.0),
        Some(v) => v
            .as_f64()
            .map(|v| v as f32)
            .ok_or_else(|| format!("args.{name} must be a number")),
    };
    Ok(match kind {
        "key_down" => InjectedInput::KeyDown(key()?),
        "key_up" => InjectedInput::KeyUp(key()?),
        "key_tap" => InjectedInput::KeyTap(key()?),
        "look" => InjectedInput::Look {
            yaw_degrees: angle("yaw_degrees")?,
            pitch_degrees: angle("pitch_degrees")?,
        },
        "click_menu" => InjectedInput::ClickMenu(
            args.get("key")
                .and_then(|value| {
                    value
                        .as_u64()
                        .or_else(|| value.as_str()?.parse::<u64>().ok())
                })
                .and_then(|id| u32::try_from(id).ok())
                .ok_or_else(|| {
                    "click_menu requires a numeric element id in args.key".to_string()
                })?,
        ),
        "release_all" => InjectedInput::ReleaseAll,
        _ => {
            return Err(format!(
                "unknown input type '{kind}': use key_down, key_up, key_tap, look, click_menu or release_all"
            ));
        }
    })
}

#[cfg(test)]
mod tests {
    use rai_engine_3d::host::InjectedInput;
    use serde_json::json;

    use super::parse;

    #[test]
    fn parses_each_input_type() {
        assert_eq!(
            parse(&json!({"type": "key_tap", "key": "E"})),
            Ok(InjectedInput::KeyTap("E".into()))
        );
        assert_eq!(
            parse(&json!({"type": "look", "yaw_degrees": 90})),
            Ok(InjectedInput::Look {
                yaw_degrees: 90.0,
                pitch_degrees: 0.0
            })
        );
        assert!(parse(&json!({"type": "key_down"})).is_err());
        assert!(parse(&json!({"type": "scroll"})).is_err());
    }
}
