use crate::http::{HttpResponse, post_json};
use serde_json::{Value, json};
use std::time::Duration;

pub const DEFAULT_BRIDGE_TIMEOUT: Duration = Duration::from_secs(150);
pub const DEFAULT_REQUEST_TIMEOUT_MS: u64 = 5_000;
pub const MAX_REQUEST_TIMEOUT_MS: u64 = 120_000;
/// Slack on top of the caller's `timeout_ms` for dispatching to the editor UI
/// and for transport. Long operations must not lose their answer to a short
/// fixed socket/UI timeout.
pub const TIMEOUT_MARGIN: Duration = Duration::from_secs(15);
/// Ceiling for waiting on the editor UI reply (`timeout_ms` + margin).
pub const MAX_UI_TIMEOUT: Duration = Duration::from_secs(135);
/// Ceiling for one bridged request: UI reply + `wait_for` + margin.
pub const MAX_BRIDGE_TIMEOUT: Duration = Duration::from_secs(270);
pub const MAX_STDIO_LINE_BYTES: usize = 16 * 1024 * 1024;

/// Caller-requested `timeout_ms` from a tool's arguments (clamped to the
/// schema maximum, default 5000 ms).
pub fn request_timeout_ms(args: &Value) -> u64 {
    args.get("timeout_ms")
        .and_then(Value::as_u64)
        .unwrap_or(DEFAULT_REQUEST_TIMEOUT_MS)
        .min(MAX_REQUEST_TIMEOUT_MS)
}

/// How long the editor server waits for the UI thread to answer one tool call.
pub fn ui_reply_timeout(args: &Value) -> Duration {
    Duration::from_millis(request_timeout_ms(args))
        .saturating_add(TIMEOUT_MARGIN)
        .min(MAX_UI_TIMEOUT)
}

/// Socket timeout for forwarding a JSON-RPC request to the editor endpoint.
/// Tool calls get enough time for the UI reply plus the `wait_for` wait; other
/// requests keep the default transport timeout.
pub fn request_bridge_timeout(value: &Value) -> Duration {
    if value.get("method").and_then(Value::as_str) != Some("tools/call") {
        return DEFAULT_BRIDGE_TIMEOUT.min(MAX_BRIDGE_TIMEOUT);
    }
    let empty = json!({});
    let args = value
        .get("params")
        .and_then(|params| params.get("arguments"))
        .unwrap_or(&empty);
    let wait = Duration::from_millis(request_timeout_ms(args));
    ui_reply_timeout(args)
        .saturating_add(wait)
        .saturating_add(TIMEOUT_MARGIN)
        .min(MAX_BRIDGE_TIMEOUT)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BridgeEndpoint {
    pub base_url: String,
    pub token: String,
}

pub fn is_notification(value: &Value) -> bool {
    !value.is_array() && value.get("id").is_none()
}

pub fn forward_message(
    line: &str,
    endpoint: &BridgeEndpoint,
    timeout: Duration,
) -> Result<Option<String>, String> {
    let value: Value =
        serde_json::from_str(line).map_err(|err| format!("Invalid JSON-RPC message: {err}"))?;
    forward_value(&value, line.as_bytes(), endpoint, timeout)
}

pub fn forward_value(
    value: &Value,
    raw_body: &[u8],
    endpoint: &BridgeEndpoint,
    timeout: Duration,
) -> Result<Option<String>, String> {
    let notification = is_notification(value);
    let response = post_json(
        &endpoint.base_url,
        "/mcp",
        Some(&endpoint.token),
        raw_body,
        timeout,
    )?;
    map_http_response(response, notification, value.get("id"))
}

fn map_http_response(
    response: HttpResponse,
    notification: bool,
    id: Option<&Value>,
) -> Result<Option<String>, String> {
    let body_is_empty =
        response.body.is_empty() || response.body.iter().all(|byte| byte.is_ascii_whitespace());
    if notification && (response.status == 202 || response.status == 204 || body_is_empty) {
        return Ok(None);
    }
    if body_is_empty {
        if notification {
            return Ok(None);
        }
        return Ok(Some(json_rpc_error_string(
            id.cloned().unwrap_or(Value::Null),
            -32000,
            &format!(
                "MCP server returned HTTP {} with an empty body",
                response.status
            ),
        )));
    }

    let body_text = String::from_utf8(response.body.clone()).map_err(|_| {
        format!(
            "MCP server returned non-UTF8 response body (HTTP {})",
            response.status
        )
    })?;
    match serde_json::from_str::<Value>(&body_text) {
        Ok(json_body) => Ok(Some(serialize_compact_json(&json_body)?)),
        Err(parse_err) => {
            if notification {
                return Ok(None);
            }
            let snippet = bounded_snippet(&body_text, 512);
            Ok(Some(json_rpc_error_string(
                id.cloned().unwrap_or(Value::Null),
                -32000,
                &format!(
                    "MCP server returned HTTP {} with non-JSON body: {parse_err}; body: {snippet}",
                    response.status
                ),
            )))
        }
    }
}

pub fn json_rpc_error_string(id: Value, code: i64, message: &str) -> String {
    let payload = json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message,
        }
    });
    serialize_compact_json(&payload).unwrap_or_else(|_| {
        "{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32603,\"message\":\"Internal error\"}}"
            .to_string()
    })
}

pub fn json_rpc_parse_error() -> String {
    json_rpc_error_string(Value::Null, -32700, "Parse error")
}

pub fn serialize_compact_json(value: &Value) -> Result<String, String> {
    serde_json::to_string(value)
        .map_err(|err| format!("Failed to serialize JSON-RPC message: {err}"))
}

fn bounded_snippet(text: &str, max_chars: usize) -> String {
    let mut snippet = String::new();
    for ch in text.chars().take(max_chars) {
        snippet.push(ch);
    }
    if text.chars().count() > max_chars {
        snippet.push_str("...");
    }
    snippet
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn spawn_json_server(response_body: &str, status: u16) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let response_body = response_body.to_string();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut buf = [0_u8; 4096];
            let mut received = Vec::new();
            loop {
                let read = stream.read(&mut buf).expect("read");
                if read == 0 {
                    break;
                }
                received.extend_from_slice(&buf[..read]);
                if received.windows(4).any(|w| w == b"\r\n\r\n") {
                    if let Some(len) = content_length(&received) {
                        let header_end =
                            received.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                        if received.len() >= header_end + len {
                            break;
                        }
                    } else {
                        break;
                    }
                }
            }
            let reason = if status == 200 { "OK" } else { "ERROR" };
            let response = format!(
                "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                response_body.len(),
                response_body
            );
            stream.write_all(response.as_bytes()).expect("write");
            stream.flush().expect("flush");
        });
        format!("http://{}", addr)
    }

    fn content_length(bytes: &[u8]) -> Option<usize> {
        let text = std::str::from_utf8(bytes).ok()?;
        let header_end = text.find("\r\n\r\n")?;
        for line in text[..header_end].split("\r\n").skip(1) {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                return value.trim().parse().ok();
            }
        }
        None
    }

    #[test]
    fn forwards_request_and_returns_response() {
        let base_url = spawn_json_server(r#"{"jsonrpc":"2.0","id":1,"result":{"ok":true}}"#, 200);
        let endpoint = BridgeEndpoint {
            base_url,
            token: "t".to_string(),
        };
        let out = forward_message(
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#,
            &endpoint,
            Duration::from_secs(2),
        )
        .expect("forward")
        .expect("response");
        let value: Value = serde_json::from_str(&out).expect("json");
        assert_eq!(value["id"], 1);
        assert_eq!(value["result"]["ok"], true);
    }

    #[test]
    fn notification_returns_none_on_empty_success() {
        let base_url = spawn_json_server("", 202);
        let endpoint = BridgeEndpoint {
            base_url,
            token: "t".to_string(),
        };
        let out = forward_message(
            r#"{"jsonrpc":"2.0","method":"notifications/initialized","params":{}}"#,
            &endpoint,
            Duration::from_secs(2),
        )
        .expect("forward");
        assert!(out.is_none());
    }

    #[test]
    fn request_with_empty_body_gets_error() {
        let base_url = spawn_json_server("", 500);
        let endpoint = BridgeEndpoint {
            base_url,
            token: "t".to_string(),
        };
        let out = forward_message(
            r#"{"jsonrpc":"2.0","id":7,"method":"x"}"#,
            &endpoint,
            Duration::from_secs(2),
        )
        .expect("forward")
        .expect("error");
        let value: Value = serde_json::from_str(&out).expect("json");
        assert_eq!(value["id"], 7);
        assert_eq!(value["error"]["code"], -32000);
    }

    #[test]
    fn parse_error_is_json_rpc() {
        let value: Value = serde_json::from_str(&json_rpc_parse_error()).expect("json");
        assert_eq!(value["error"]["code"], -32700);
        assert!(value["id"].is_null());
    }

    #[test]
    fn request_timeouts_follow_timeout_ms_with_a_cap() {
        assert_eq!(request_timeout_ms(&json!({})), 5_000);
        assert_eq!(request_timeout_ms(&json!({"timeout_ms": 120_000})), 120_000);
        assert_eq!(request_timeout_ms(&json!({"timeout_ms": 999_999})), 120_000);
        assert_eq!(request_timeout_ms(&json!({"timeout_ms": 0})), 0);

        assert_eq!(ui_reply_timeout(&json!({})), Duration::from_secs(20));
        assert_eq!(
            ui_reply_timeout(&json!({"timeout_ms": 120_000})),
            MAX_UI_TIMEOUT
        );
        assert_eq!(
            ui_reply_timeout(&json!({"timeout_ms": 999_999})),
            MAX_UI_TIMEOUT
        );

        let long_call = json!({
            "method": "tools/call",
            "params": {"name": "engine_command", "arguments": {"timeout_ms": 120_000}}
        });
        assert_eq!(request_bridge_timeout(&long_call), MAX_BRIDGE_TIMEOUT);
        let short_call = json!({
            "method": "tools/call",
            "params": {"name": "engine_command", "arguments": {"timeout_ms": 1_000}}
        });
        let timeout = request_bridge_timeout(&short_call);
        assert!(timeout > ui_reply_timeout(&json!({"timeout_ms": 1_000})));
        assert!(timeout < Duration::from_secs(60));
        assert_eq!(
            request_bridge_timeout(&json!({"method": "tools/list"})),
            DEFAULT_BRIDGE_TIMEOUT
        );
    }
}
