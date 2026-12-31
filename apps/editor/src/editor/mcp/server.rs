use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::Duration;

use serde_json::Value;
use winit::event_loop::EventLoopProxy;

use super::events;
use super::protocol;
use super::{UiCall, UiResult};
use crate::editor::user_event::UserEvent;

const MAX_CONNECTIONS: usize = 32;
const MAX_HEADER_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 8 * 1024 * 1024;
const READ_TIMEOUT: Duration = Duration::from_secs(30);

static STARTED: AtomicBool = AtomicBool::new(false);
static STOP: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
static LISTEN_ADDR: OnceLock<std::net::SocketAddr> = OnceLock::new();
static AUTH_TOKEN: OnceLock<String> = OnceLock::new();
static PUBLISHED_DISCOVERY: OnceLock<rai_engine_mcp::discovery::McpDiscovery> = OnceLock::new();
static SCOPED_DISCOVERY_PATHS: LazyLock<Mutex<Vec<PathBuf>>> =
    LazyLock::new(|| Mutex::new(Vec::new()));

fn remember_scoped_discovery_path(path: PathBuf) {
    let mut paths = SCOPED_DISCOVERY_PATHS
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    if !paths.contains(&path) {
        paths.push(path);
    }
}

pub(crate) fn start(
    proxy: EventLoopProxy<UserEvent>,
    project: Option<String>,
) -> Result<(), String> {
    if STARTED.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    STOP.store(false, Ordering::SeqCst);

    let listener = TcpListener::bind("127.0.0.1:0").map_err(|e| format!("MCP bind failed: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("MCP local_addr failed: {e}"))?;
    let _ = LISTEN_ADDR.set(addr);

    let token = generate_token()?;
    let _ = AUTH_TOKEN.set(token.clone());
    let url = format!("http://127.0.0.1:{}", addr.port());
    let workspace = crate::editor::plugin_runtime::assistant_workspace_dir()
        .to_string_lossy()
        .into_owned();
    let discovery = rai_engine_mcp::discovery::McpDiscovery {
        url,
        token,
        pid: std::process::id(),
        project,
        workspace: Some(workspace),
        started_at_ms: rai_engine_core::platform::now_unix_ms(),
    };
    let default_discovery = rai_engine_mcp::discovery::discovery_path();
    let scoped_discovery = crate::editor::plugin_runtime::assistant_discovery_path();
    rai_engine_mcp::discovery::write_discovery(&default_discovery, &discovery)?;
    if scoped_discovery != default_discovery {
        rai_engine_mcp::discovery::write_discovery(&scoped_discovery, &discovery)?;
        remember_scoped_discovery_path(scoped_discovery);
    }
    let _ = PUBLISHED_DISCOVERY.set(discovery);

    log::info!("[editor] MCP server listening on 127.0.0.1:{}", addr.port());

    std::thread::Builder::new()
        .name("rai-mcp-server".into())
        .spawn(move || accept_loop(listener, proxy))
        .map_err(|e| format!("MCP accept thread failed: {e}"))?;
    Ok(())
}

/// Mirrors this editor's discovery into the active project's bridge file
/// (used when a new project is saved under its durable project root).
pub(crate) fn publish_for_active_scope() {
    let Some(discovery) = PUBLISHED_DISCOVERY.get() else {
        return;
    };
    let path = crate::editor::plugin_runtime::assistant_discovery_path();
    if rai_engine_mcp::discovery::write_discovery(&path, discovery).is_ok() {
        remember_scoped_discovery_path(path);
    }
}

pub(crate) fn shutdown_for_exit() {
    STOP.store(true, Ordering::SeqCst);
    let pid = std::process::id();
    rai_engine_mcp::discovery::remove_discovery_if_pid(
        &rai_engine_mcp::discovery::discovery_path(),
        pid,
    );
    if let Ok(paths) = SCOPED_DISCOVERY_PATHS.lock() {
        for path in paths.iter() {
            rai_engine_mcp::discovery::remove_discovery_if_pid(path, pid);
        }
    }
    if let Some(addr) = LISTEN_ADDR.get()
        && let Ok(stream) = TcpStream::connect_timeout(addr, Duration::from_millis(100))
    {
        let _ = stream.shutdown(Shutdown::Both);
    }
}

fn accept_loop(listener: TcpListener, proxy: EventLoopProxy<UserEvent>) {
    for stream in listener.incoming() {
        if STOP.load(Ordering::SeqCst) {
            break;
        }
        let stream = match stream {
            Ok(s) => s,
            Err(_) => {
                if STOP.load(Ordering::SeqCst) {
                    break;
                }
                continue;
            }
        };
        if STOP.load(Ordering::SeqCst) {
            let _ = stream.shutdown(Shutdown::Both);
            break;
        }
        if ACTIVE.load(Ordering::SeqCst) >= MAX_CONNECTIONS {
            let _ = respond_service_unavailable(stream);
            continue;
        }
        ACTIVE.fetch_add(1, Ordering::SeqCst);
        let proxy = proxy.clone();
        let _ = std::thread::Builder::new()
            .name("rai-mcp-conn".into())
            .spawn(move || {
                let _ = handle_connection(stream, proxy);
                ACTIVE.fetch_sub(1, Ordering::SeqCst);
            });
    }
}

fn handle_connection(
    mut stream: TcpStream,
    proxy: EventLoopProxy<UserEvent>,
) -> Result<(), String> {
    let _ = stream.set_read_timeout(Some(READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(READ_TIMEOUT));

    let (head, mut body_prefix) = match read_http_head(&mut stream) {
        Ok(v) => v,
        Err(err) => {
            write_error(&mut stream, err.status, &err.message, err.jsonrpc_parse)?;
            return Ok(());
        }
    };

    let request = match parse_http_head(&head) {
        Ok(v) => v,
        Err(err) => {
            write_error(&mut stream, err.status, &err.message, err.jsonrpc_parse)?;
            return Ok(());
        }
    };

    if request.method != "POST" || request.path != "/mcp" {
        write_http_response(&mut stream, 404, "text/plain; charset=utf-8", b"Not Found")?;
        return Ok(());
    }

    let expected = AUTH_TOKEN.get().map(String::as_str).unwrap_or("");
    let auth = request
        .headers
        .get("authorization")
        .map(String::as_str)
        .unwrap_or("");
    if !bearer_matches(auth, expected) {
        write_http_response(
            &mut stream,
            401,
            "text/plain; charset=utf-8",
            b"Unauthorized",
        )?;
        return Ok(());
    }

    let Some(content_length) = request.content_length else {
        write_http_response(
            &mut stream,
            411,
            "text/plain; charset=utf-8",
            b"Content-Length required",
        )?;
        return Ok(());
    };
    if content_length > MAX_BODY_BYTES {
        write_http_response(
            &mut stream,
            413,
            "text/plain; charset=utf-8",
            b"Payload too large",
        )?;
        return Ok(());
    }

    if body_prefix.len() > content_length {
        body_prefix.truncate(content_length);
    }
    let mut body = body_prefix;
    if body.len() < content_length {
        let mut rest = vec![0u8; content_length - body.len()];
        stream.read_exact(&mut rest).map_err(|e| e.to_string())?;
        body.extend_from_slice(&rest);
    }

    let value: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => {
            let payload = serde_json::to_vec(&serde_json::json!({
                "jsonrpc":"2.0","id":null,
                "error":{"code":-32700,"message":format!("Parse error: {e}")}
            }))
            .unwrap_or_default();
            write_http_response(&mut stream, 200, "application/json", &payload)?;
            return Ok(());
        }
    };

    let mut call_ui = |tool: &str, args: &Value| call_ui_via_proxy(&proxy, tool, args);
    let response = protocol::handle_rpc_with_log(&value, &mut call_ui, events::global());
    match response {
        None => write_http_response(&mut stream, 202, "application/json", b"")?,
        Some(resp) => {
            let payload = serde_json::to_vec(&resp).unwrap_or_default();
            write_http_response(&mut stream, 200, "application/json", &payload)?;
        }
    }
    Ok(())
}

fn call_ui_via_proxy(
    proxy: &EventLoopProxy<UserEvent>,
    tool: &str,
    args: &Value,
) -> Result<UiResult, String> {
    let since_seq = events::current_seq();
    let (tx, rx) = mpsc::sync_channel::<Result<UiResult, String>>(1);
    proxy
        .send_event(UserEvent::Mcp(UiCall {
            tool: tool.to_string(),
            arguments: args.clone(),
            reply: tx,
        }))
        .map_err(|_| "editor UI did not respond".to_string())?;
    match rx.recv_timeout(rai_engine_mcp::bridge::ui_reply_timeout(args)) {
        Ok(result) => result,
        // The call is queued/running on the editor thread: report acceptance
        // instead of a failure so agents do not retry a write that happened.
        Err(mpsc::RecvTimeoutError::Timeout) => match rx.try_recv() {
            Ok(result) => result,
            Err(_) => Ok(still_running_result(since_seq)),
        },
        Err(mpsc::RecvTimeoutError::Disconnected) => Err("editor UI did not respond".to_string()),
    }
}

pub(crate) fn still_running_result(since_seq: u64) -> UiResult {
    UiResult {
        value: serde_json::json!({
            "accepted": true,
            "stillRunning": true,
            "since_seq": since_seq,
            "message": format!(
                "accepted, still running; do not resend; check events/logs with since_seq {since_seq}"
            ),
        }),
        baseline_seq: since_seq,
    }
}

#[derive(Debug)]
struct HttpRequest {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    content_length: Option<usize>,
}

#[derive(Debug)]
struct HttpError {
    status: u16,
    message: String,
    jsonrpc_parse: bool,
}

fn read_http_head(stream: &mut TcpStream) -> Result<(String, Vec<u8>), HttpError> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 1024];
    loop {
        let n = stream.read(&mut chunk).map_err(|_| HttpError {
            status: 400,
            message: "Bad Request".into(),
            jsonrpc_parse: false,
        })?;
        if n == 0 {
            return Err(HttpError {
                status: 400,
                message: "Bad Request".into(),
                jsonrpc_parse: false,
            });
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > MAX_HEADER_BYTES {
            return Err(HttpError {
                status: 431,
                message: "Headers too large".into(),
                jsonrpc_parse: false,
            });
        }
        if let Some(pos) = find_header_end(&buf) {
            let head = String::from_utf8_lossy(&buf[..pos]).into_owned();
            let rest = buf[pos + 4..].to_vec();
            return Ok((head, rest));
        }
    }
}

fn parse_http_head(head: &str) -> Result<HttpRequest, HttpError> {
    let mut lines = head.split("\r\n");
    let first = lines.next().ok_or_else(|| HttpError {
        status: 400,
        message: "Bad Request".into(),
        jsonrpc_parse: false,
    })?;
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();
    let _version = parts.next().unwrap_or_default();
    if method.is_empty() || path.is_empty() {
        return Err(HttpError {
            status: 400,
            message: "Bad Request".into(),
            jsonrpc_parse: false,
        });
    }

    let mut headers = HashMap::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((name, value)) = parse_header_line(line) {
            headers.insert(name, value);
        }
    }
    let content_length = parse_content_length(headers.get("content-length").map(String::as_str))
        .map_err(|message| HttpError {
            status: 400,
            message,
            jsonrpc_parse: false,
        })?;
    Ok(HttpRequest {
        method,
        path,
        headers,
        content_length,
    })
}

pub(crate) fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

pub(crate) fn parse_header_line(line: &str) -> Option<(String, String)> {
    let (name, value) = line.split_once(':')?;
    let name = name.trim().to_ascii_lowercase();
    if name.is_empty() {
        return None;
    }
    Some((name, value.trim().to_string()))
}

pub(crate) fn parse_content_length(value: Option<&str>) -> Result<Option<usize>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err("Invalid Content-Length".to_string());
    }
    let parsed = trimmed
        .parse::<usize>()
        .map_err(|_| "Invalid Content-Length".to_string())?;
    Ok(Some(parsed))
}

pub(crate) fn bearer_matches(header: &str, expected: &str) -> bool {
    let Some((scheme, token)) = header.trim().split_once(' ') else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("bearer") {
        return false;
    }
    constant_time_eq(token.trim().as_bytes(), expected.as_bytes())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn write_http_response(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> Result<(), String> {
    let reason = match status {
        200 => "OK",
        202 => "Accepted",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        411 => "Length Required",
        413 => "Payload Too Large",
        431 => "Request Header Fields Too Large",
        503 => "Service Unavailable",
        _ => "OK",
    };
    let header = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(header.as_bytes())
        .map_err(|e| e.to_string())?;
    if !body.is_empty() {
        stream.write_all(body).map_err(|e| e.to_string())?;
    }
    stream.flush().map_err(|e| e.to_string())
}

fn write_error(
    stream: &mut TcpStream,
    status: u16,
    message: &str,
    jsonrpc_parse: bool,
) -> Result<(), String> {
    if jsonrpc_parse {
        let payload = serde_json::to_vec(&serde_json::json!({
            "jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":message}
        }))
        .unwrap_or_default();
        return write_http_response(stream, 200, "application/json", &payload);
    }
    write_http_response(
        stream,
        status,
        "text/plain; charset=utf-8",
        message.as_bytes(),
    )
}

fn respond_service_unavailable(mut stream: TcpStream) -> Result<(), String> {
    write_http_response(
        &mut stream,
        503,
        "text/plain; charset=utf-8",
        b"Service Unavailable",
    )
}

fn generate_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("token generation failed: {e}"))?;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push_str(&format!("{byte:02x}"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::{bearer_matches, find_header_end, parse_content_length, parse_header_line};

    #[test]
    fn parses_content_length() {
        assert_eq!(parse_content_length(Some("42")).unwrap(), Some(42));
        assert!(parse_content_length(Some("nope")).is_err());
        assert_eq!(parse_content_length(None).unwrap(), None);
    }

    #[test]
    fn parses_header_line_case_insensitive_name() {
        let (name, value) = parse_header_line("Authorization: Bearer abc").unwrap();
        assert_eq!(name, "authorization");
        assert_eq!(value, "Bearer abc");
    }

    #[test]
    fn bearer_match_requires_exact_token() {
        assert!(bearer_matches("Bearer secret", "secret"));
        assert!(bearer_matches("bearer secret", "secret"));
        assert!(!bearer_matches("Bearer nope", "secret"));
        assert!(!bearer_matches("Basic secret", "secret"));
    }

    #[test]
    fn finds_header_end() {
        let buf = b"POST /mcp HTTP/1.1\r\nHost: x\r\n\r\n{}";
        assert_eq!(find_header_end(buf), Some(27));
    }

    #[test]
    fn still_running_result_is_accepted_with_the_baseline_seq() {
        let result = super::still_running_result(17);
        assert_eq!(result.baseline_seq, 17);
        assert_eq!(result.value["accepted"], true);
        assert_eq!(result.value["stillRunning"], true);
        assert_eq!(result.value["since_seq"], 17);
        assert!(
            result.value["message"]
                .as_str()
                .unwrap()
                .contains("since_seq 17")
        );
    }
}
