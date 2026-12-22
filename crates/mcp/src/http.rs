use std::io::{Read, Write};
use std::net::{Shutdown, TcpStream, ToSocketAddrs};
use std::time::Duration;

pub const MAX_HTTP_BODY_BYTES: usize = 8 * 1024 * 1024;
const MAX_HTTP_HEADER_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

pub fn parse_loopback_base(base_url: &str) -> Result<(String, u16), String> {
    let trimmed = base_url.trim();
    let Some(rest) = trimmed.strip_prefix("http://") else {
        return Err(format!(
            "Only loopback HTTP URLs are allowed (http://127.0.0.1:<port> or http://localhost:<port>): {trimmed}"
        ));
    };
    let authority = rest.trim_end_matches('/');
    if authority.is_empty()
        || authority.contains('/')
        || authority.contains('?')
        || authority.contains('#')
    {
        return Err(format!(
            "MCP base URL must not include a path/query/fragment: {trimmed}"
        ));
    }
    let (host, port_text) = authority
        .rsplit_once(':')
        .ok_or_else(|| format!("MCP base URL must include an explicit port: {trimmed}"))?;
    let host = if host.eq_ignore_ascii_case("127.0.0.1") {
        "127.0.0.1".to_string()
    } else if host.eq_ignore_ascii_case("localhost") {
        "localhost".to_string()
    } else {
        return Err(format!(
            "MCP base URL host must be loopback (127.0.0.1 or localhost): {trimmed}"
        ));
    };
    let port: u16 = port_text
        .parse()
        .map_err(|_| format!("MCP base URL has an invalid port: {trimmed}"))?;
    if port == 0 {
        return Err(format!("MCP base URL has an invalid port: {trimmed}"));
    }
    Ok((host, port))
}

pub fn post_json(
    base_url: &str,
    path: &str,
    bearer: Option<&str>,
    body: &[u8],
    timeout: Duration,
) -> Result<HttpResponse, String> {
    if body.len() > MAX_HTTP_BODY_BYTES {
        return Err(format!(
            "HTTP request body exceeds limit ({} > {} bytes)",
            body.len(),
            MAX_HTTP_BODY_BYTES
        ));
    }
    let (host, port) = parse_loopback_base(base_url)?;
    let path = normalize_path(path)?;
    let addr = (host.as_str(), port)
        .to_socket_addrs()
        .map_err(|err| format!("Failed to resolve MCP endpoint {host}:{port}: {err}"))?
        .next()
        .ok_or_else(|| format!("Failed to resolve MCP endpoint {host}:{port}: no address"))?;
    let mut stream = TcpStream::connect_timeout(&addr, timeout)
        .map_err(|err| format!("Failed to connect to MCP endpoint {host}:{port}: {err}"))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|err| format!("Failed to set MCP read timeout: {err}"))?;
    stream
        .set_write_timeout(Some(timeout))
        .map_err(|err| format!("Failed to set MCP write timeout: {err}"))?;

    let mut request = String::new();
    use std::fmt::Write as _;
    let _ = write!(request, "POST {path} HTTP/1.1\r\n");
    let _ = write!(request, "Host: {host}:{port}\r\n");
    if let Some(token) = bearer {
        let token = token.trim();
        if !token.is_empty() {
            let _ = write!(request, "Authorization: Bearer {token}\r\n");
        }
    }
    request.push_str("Content-Type: application/json\r\n");
    let _ = write!(request, "Content-Length: {}\r\n", body.len());
    request.push_str("Connection: close\r\n\r\n");

    stream
        .write_all(request.as_bytes())
        .map_err(|err| format!("Failed to send MCP request: {err}"))?;
    stream
        .write_all(body)
        .map_err(|err| format!("Failed to send MCP request body: {err}"))?;
    stream
        .flush()
        .map_err(|err| format!("Failed to flush MCP request: {err}"))?;
    let _ = stream.shutdown(Shutdown::Write);

    read_response(&mut stream)
}

fn normalize_path(path: &str) -> Result<String, String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Ok("/".to_string());
    }
    if !trimmed.starts_with('/') {
        return Err(format!("HTTP path must start with '/': {trimmed}"));
    }
    if trimmed.contains(char::is_whitespace) {
        return Err(format!("HTTP path contains whitespace: {trimmed}"));
    }
    Ok(trimmed.to_string())
}

fn read_response(stream: &mut TcpStream) -> Result<HttpResponse, String> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 8192];
    let header_end;
    loop {
        let read = stream
            .read(&mut chunk)
            .map_err(|err| format!("Failed to read MCP response: {err}"))?;
        if read == 0 {
            return Err("MCP response ended before headers were complete".to_string());
        }
        buffer.extend_from_slice(&chunk[..read]);
        if buffer.len() > MAX_HTTP_HEADER_BYTES + MAX_HTTP_BODY_BYTES {
            return Err("MCP response exceeds size limit".to_string());
        }
        if let Some(pos) = find_header_end(&buffer) {
            header_end = pos;
            break;
        }
        if buffer.len() > MAX_HTTP_HEADER_BYTES {
            return Err("MCP response headers exceed size limit".to_string());
        }
    }

    let (header_bytes, remaining) = buffer.split_at(header_end);
    let headers_text = std::str::from_utf8(header_bytes)
        .map_err(|_| "MCP response headers are not valid UTF-8".to_string())?;
    let mut lines = headers_text.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| "MCP response is missing a status line".to_string())?;
    let status = parse_status_code(status_line)?;

    let mut content_length: Option<usize> = None;
    let mut chunked = false;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(format!("Malformed MCP response header: {line}"));
        };
        if name.trim().eq_ignore_ascii_case("content-length") {
            let value = value.trim();
            let parsed: usize = value
                .parse()
                .map_err(|_| format!("Invalid Content-Length header: {value}"))?;
            content_length = Some(parsed);
        } else if name.trim().eq_ignore_ascii_case("transfer-encoding") {
            let value = value.trim();
            if value.eq_ignore_ascii_case("chunked") {
                chunked = true;
            } else {
                return Err(format!("Unsupported Transfer-Encoding: {value}"));
            }
        }
    }

    if chunked {
        return Err("Chunked MCP responses are not supported".to_string());
    }

    let body = if let Some(content_length) = content_length {
        if content_length > MAX_HTTP_BODY_BYTES {
            return Err(format!(
                "MCP response body exceeds limit ({} > {} bytes)",
                content_length, MAX_HTTP_BODY_BYTES
            ));
        }
        let mut body = Vec::with_capacity(content_length);
        body.extend_from_slice(remaining);
        while body.len() < content_length {
            let read = stream
                .read(&mut chunk)
                .map_err(|err| format!("Failed to read MCP response body: {err}"))?;
            if read == 0 {
                return Err("MCP response ended before the declared Content-Length".to_string());
            }
            body.extend_from_slice(&chunk[..read]);
            if body.len() > content_length {
                return Err("MCP response body exceeded declared Content-Length".to_string());
            }
        }
        body.truncate(content_length);
        body
    } else {
        let mut body = remaining.to_vec();
        loop {
            let read = stream
                .read(&mut chunk)
                .map_err(|err| format!("Failed to read MCP response body: {err}"))?;
            if read == 0 {
                break;
            }
            if body.len() + read > MAX_HTTP_BODY_BYTES {
                return Err(format!(
                    "MCP response body exceeds limit (>{} bytes)",
                    MAX_HTTP_BODY_BYTES
                ));
            }
            body.extend_from_slice(&chunk[..read]);
        }
        body
    };

    Ok(HttpResponse { status, body })
}

fn find_header_end(buffer: &[u8]) -> Option<usize> {
    buffer
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .map(|pos| pos + 4)
}

fn parse_status_code(status_line: &str) -> Result<u16, String> {
    let mut parts = status_line.split_whitespace();
    let version = parts
        .next()
        .ok_or_else(|| format!("Malformed MCP status line: {status_line}"))?;
    if !version.starts_with("HTTP/1.") {
        return Err(format!("Unsupported MCP HTTP version: {version}"));
    }
    let code = parts
        .next()
        .ok_or_else(|| format!("Malformed MCP status line: {status_line}"))?;
    code.parse::<u16>()
        .map_err(|_| format!("Malformed MCP status code: {code}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread;

    fn spawn_one_shot_server(response: Vec<u8>) -> (String, thread::JoinHandle<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind");
        let addr = listener.local_addr().expect("addr");
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut received = Vec::new();
            let mut chunk = [0_u8; 1024];
            loop {
                let read = stream.read(&mut chunk).expect("read");
                if read == 0 {
                    break;
                }
                received.extend_from_slice(&chunk[..read]);
                if received.windows(4).any(|w| w == b"\r\n\r\n") {
                    if let Some(len) = content_length_from_headers(&received) {
                        let header_end = received
                            .windows(4)
                            .position(|w| w == b"\r\n\r\n")
                            .expect("header end")
                            + 4;
                        if received.len() >= header_end + len {
                            break;
                        }
                    } else {
                        break;
                    }
                }
            }
            stream.write_all(&response).expect("write response");
            stream.flush().expect("flush");
            received
        });
        (format!("http://{}", addr), handle)
    }

    fn content_length_from_headers(bytes: &[u8]) -> Option<usize> {
        let text = std::str::from_utf8(bytes).ok()?;
        let header_end = text.find("\r\n\r\n")?;
        let headers = &text[..header_end];
        for line in headers.split("\r\n").skip(1) {
            let (name, value) = line.split_once(':')?;
            if name.eq_ignore_ascii_case("content-length") {
                return value.trim().parse().ok();
            }
        }
        None
    }

    #[test]
    fn parse_loopback_base_accepts_localhost_and_ip() {
        assert_eq!(
            parse_loopback_base("http://127.0.0.1:4000/").expect("ip"),
            ("127.0.0.1".to_string(), 4000)
        );
        assert_eq!(
            parse_loopback_base("http://localhost:8080").expect("localhost"),
            ("localhost".to_string(), 8080)
        );
        assert!(parse_loopback_base("https://127.0.0.1:4000").is_err());
        assert!(parse_loopback_base("http://127.0.0.1").is_err());
        assert!(parse_loopback_base("http://0.0.0.0:4000").is_err());
        assert!(parse_loopback_base("http://127.0.0.1:4000/mcp").is_err());
    }

    #[test]
    fn post_json_sends_request_and_reads_response() {
        let body = br#"{"jsonrpc":"2.0","id":1,"result":{"ok":true}}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            String::from_utf8_lossy(body)
        );
        let (base, handle) = spawn_one_shot_server(response.into_bytes());
        let got = post_json(
            &base,
            "/mcp",
            Some("secret"),
            br#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            Duration::from_secs(2),
        )
        .expect("post");
        let received = handle.join().expect("join");
        let received_text = String::from_utf8(received).expect("utf8");
        assert!(received_text.starts_with("POST /mcp HTTP/1.1\r\n"));
        assert!(
            received_text
                .to_lowercase()
                .contains("authorization: bearer secret")
        );
        assert!(
            received_text
                .to_lowercase()
                .contains("content-type: application/json")
        );
        assert!(received_text.contains("{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}"));

        assert_eq!(got.status, 200);
        assert_eq!(got.body, body);
    }

    #[test]
    fn post_json_rejects_non_loopback_and_oversized_body() {
        let err = post_json(
            "http://example.com:80",
            "/mcp",
            None,
            b"{}",
            Duration::from_secs(1),
        )
        .expect_err("non-loopback");
        assert!(err.contains("loopback"));

        let oversized = vec![b'a'; MAX_HTTP_BODY_BYTES + 1];
        let err = post_json(
            "http://127.0.0.1:1",
            "/mcp",
            None,
            &oversized,
            Duration::from_secs(1),
        )
        .expect_err("oversized");
        assert!(err.contains("exceeds limit"));
    }

    #[test]
    fn post_json_rejects_oversized_response_body() {
        let body = vec![b'x'; 32];
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            MAX_HTTP_BODY_BYTES + 1,
            String::from_utf8_lossy(&body)
        );
        let (base, handle) = spawn_one_shot_server(response.into_bytes());
        let err =
            post_json(&base, "/mcp", None, b"{}", Duration::from_secs(2)).expect_err("too big");
        assert!(err.contains("exceeds limit"));
        let _ = handle.join();
    }
}
