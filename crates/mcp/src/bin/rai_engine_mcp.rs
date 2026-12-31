use rai_engine_mcp::bridge::{
    BridgeEndpoint, MAX_STDIO_LINE_BYTES, forward_value, is_notification, json_rpc_error_string,
    json_rpc_parse_error, request_bridge_timeout,
};
use rai_engine_mcp::discovery::resolve_endpoint;
use serde_json::Value;
use std::io::{self, BufRead, Write};
use std::time::{Duration, Instant};

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("--help") | Some("-h") => {
            print_help();
        }
        Some("--version") => {
            println!("rai_engine_mcp {}", env!("CARGO_PKG_VERSION"));
        }
        Some(arg) => {
            eprintln!("Unknown argument: {arg}");
            eprintln!("Run with --help for usage.");
            std::process::exit(2);
        }
        None => {
            if let Err(err) = run_stdio() {
                eprintln!("rai-engine-mcp fatal error: {err}");
                std::process::exit(1);
            }
        }
    }
}

fn print_help() {
    println!("RAI-ENGINE MCP stdio bridge");
    println!();
    println!("Usage:");
    println!("  rai_engine_mcp");
    println!();
    println!("Reads newline-delimited JSON-RPC 2.0 MCP messages from stdin and forwards them");
    println!("to the running RAI-ENGINE editor MCP server.");
    println!();
    println!("Discovery:");
    println!("  1. RAI_MCP_URL + RAI_MCP_TOKEN environment variables");
    println!(
        "  2. {} (or RAI_MCP_DISCOVERY)",
        rai_engine_mcp::discovery::DISCOVERY_FILE_NAME
    );
}

fn run_stdio() -> Result<(), String> {
    let stdin = io::stdin();
    let mut stdin = stdin.lock();
    let stdout = io::stdout();
    let mut stdout = stdout.lock();

    loop {
        let line_bytes = match read_line_capped(&mut stdin, MAX_STDIO_LINE_BYTES) {
            Ok(Some(line_bytes)) => line_bytes,
            Ok(None) => break,
            Err(err) => {
                eprintln!("rai-engine-mcp: {err}");
                write_json_line(&mut stdout, &json_rpc_parse_error())?;
                continue;
            }
        };
        if line_bytes.is_empty() {
            continue;
        }
        let line = match String::from_utf8(line_bytes) {
            Ok(line) => line,
            Err(_) => {
                write_json_line(&mut stdout, &json_rpc_parse_error())?;
                continue;
            }
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let parsed: Value = match serde_json::from_str(trimmed) {
            Ok(value) => value,
            Err(_) => {
                write_json_line(&mut stdout, &json_rpc_parse_error())?;
                continue;
            }
        };
        let notification = is_notification(&parsed);
        let id = parsed.get("id").cloned().unwrap_or(Value::Null);

        let endpoint = match resolve_endpoint_with_retry(notification) {
            Ok(endpoint) => endpoint,
            Err(err) => {
                if !notification {
                    let msg = json_rpc_error_string(id, -32000, &err);
                    write_json_line(&mut stdout, &msg)?;
                } else {
                    eprintln!(
                        "rai-engine-mcp: dropping notification because endpoint is unavailable: {err}"
                    );
                }
                continue;
            }
        };

        match forward_value(
            &parsed,
            trimmed.as_bytes(),
            &endpoint,
            request_bridge_timeout(&parsed),
        ) {
            Ok(Some(response)) => write_json_line(&mut stdout, &response)?,
            Ok(None) => {}
            Err(err) => {
                if !notification {
                    let msg = json_rpc_error_string(
                        id,
                        -32000,
                        &format!("MCP bridge request failed: {err}"),
                    );
                    write_json_line(&mut stdout, &msg)?;
                } else {
                    eprintln!("rai-engine-mcp: notification forwarding failed: {err}");
                }
            }
        }
    }

    Ok(())
}

fn resolve_endpoint_with_retry(notification: bool) -> Result<BridgeEndpoint, String> {
    let deadline = if notification {
        None
    } else {
        Some(Instant::now() + Duration::from_secs(2))
    };

    loop {
        match resolve_endpoint() {
            Ok((base_url, token)) => return Ok(BridgeEndpoint { base_url, token }),
            Err(err) => {
                if let Some(deadline) = deadline
                    && Instant::now() < deadline
                {
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                }
                return Err(err);
            }
        }
    }
}

fn read_line_capped<R: BufRead>(
    reader: &mut R,
    max_bytes: usize,
) -> Result<Option<Vec<u8>>, String> {
    let mut buffer = Vec::new();
    loop {
        let available = reader
            .fill_buf()
            .map_err(|err| format!("Failed to read stdin: {err}"))?;
        if available.is_empty() {
            if buffer.is_empty() {
                return Ok(None);
            }
            trim_line_end(&mut buffer);
            return Ok(Some(buffer));
        }

        let mut consumed = 0usize;
        let mut found_newline = false;
        for byte in available {
            consumed += 1;
            if buffer.len() < max_bytes {
                buffer.push(*byte);
            }
            if *byte == b'\n' {
                found_newline = true;
                break;
            }
        }
        reader.consume(consumed);

        if buffer.len() > max_bytes {
            // Drain until newline, then report oversize as parse error payload trigger.
            if !found_newline {
                drain_until_newline(reader, max_bytes)?;
            }
            return Err(format!(
                "MCP stdio message exceeds maximum line size ({} bytes)",
                max_bytes
            ));
        }

        if found_newline {
            trim_line_end(&mut buffer);
            return Ok(Some(buffer));
        }
    }
}

fn drain_until_newline<R: BufRead>(reader: &mut R, _max_bytes: usize) -> Result<(), String> {
    loop {
        let available = reader
            .fill_buf()
            .map_err(|err| format!("Failed to read stdin: {err}"))?;
        if available.is_empty() {
            return Ok(());
        }
        if let Some(pos) = available.iter().position(|byte| *byte == b'\n') {
            reader.consume(pos + 1);
            return Ok(());
        }
        let len = available.len();
        reader.consume(len);
    }
}

fn trim_line_end(buffer: &mut Vec<u8>) {
    if buffer.last() == Some(&b'\n') {
        buffer.pop();
    }
    if buffer.last() == Some(&b'\r') {
        buffer.pop();
    }
}

fn write_json_line(stdout: &mut dyn Write, line: &str) -> Result<(), String> {
    stdout
        .write_all(line.as_bytes())
        .and_then(|_| stdout.write_all(b"\n"))
        .and_then(|_| stdout.flush())
        .map_err(|err| format!("Failed to write stdout: {err}"))
}
