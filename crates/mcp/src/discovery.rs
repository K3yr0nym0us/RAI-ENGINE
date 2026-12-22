use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MCP_DISCOVERY_ENV: &str = "RAI_MCP_DISCOVERY";
pub const MCP_URL_ENV: &str = "RAI_MCP_URL";
pub const MCP_TOKEN_ENV: &str = "RAI_MCP_TOKEN";
pub const DISCOVERY_FILE_NAME: &str = "rai-engine-mcp.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct McpDiscovery {
    pub url: String,
    pub token: String,
    pub pid: u32,
    #[serde(default)]
    pub project: Option<String>,
    #[serde(default)]
    pub workspace: Option<String>,
    #[serde(default)]
    pub started_at_ms: u64,
}

pub fn default_discovery_path() -> PathBuf {
    rai_engine_core::platform::user_data_dir()
        .join("runtime")
        .join(DISCOVERY_FILE_NAME)
}

pub fn discovery_path_from(value: Option<&OsStr>) -> PathBuf {
    match value {
        Some(value) if !value.is_empty() => PathBuf::from(value),
        _ => default_discovery_path(),
    }
}

pub fn discovery_path() -> PathBuf {
    discovery_path_from(std::env::var_os(MCP_DISCOVERY_ENV).as_deref())
}

pub fn write_discovery(path: &Path, value: &McpDiscovery) -> Result<(), String> {
    validate_discovery(value)?;
    let parent = path.parent().ok_or_else(|| {
        format!(
            "MCP discovery path has no parent directory: {}",
            path.display()
        )
    })?;
    fs::create_dir_all(parent).map_err(|err| {
        format!(
            "Failed to create MCP discovery directory {}: {err}",
            parent.display()
        )
    })?;
    let body = serde_json::to_vec_pretty(value)
        .map_err(|err| format!("Failed to serialize MCP discovery: {err}"))?;
    let temp = temp_path_for(path);
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .map_err(|err| {
            format!(
                "Failed to create temporary MCP discovery file {}: {err}",
                temp.display()
            )
        })?;
    let write_result = (|| {
        file.write_all(&body)
            .map_err(|err| format!("Failed to write MCP discovery {}: {err}", temp.display()))?;
        file.write_all(b"\n")
            .map_err(|err| format!("Failed to write MCP discovery {}: {err}", temp.display()))?;
        file.sync_all()
            .map_err(|err| format!("Failed to sync MCP discovery {}: {err}", temp.display()))
    })();
    if let Err(err) = write_result {
        drop(file);
        let _ = fs::remove_file(&temp);
        return Err(err);
    }
    drop(file);
    replace_file(&temp, path)
}

fn replace_file(temp: &Path, path: &Path) -> Result<(), String> {
    match fs::rename(temp, path) {
        Ok(()) => Ok(()),
        Err(first_err) => {
            if path.exists() {
                fs::remove_file(path).map_err(|err| {
                    let _ = fs::remove_file(temp);
                    format!(
                        "Failed to replace MCP discovery {} (remove old: {err}; rename: {first_err})",
                        path.display()
                    )
                })?;
                match fs::rename(temp, path) {
                    Ok(()) => Ok(()),
                    Err(second_err) => {
                        let _ = fs::remove_file(temp);
                        Err(format!(
                            "Failed to move MCP discovery into place {}: {second_err}",
                            path.display()
                        ))
                    }
                }
            } else {
                let _ = fs::remove_file(temp);
                Err(format!(
                    "Failed to move MCP discovery into place {}: {first_err}",
                    path.display()
                ))
            }
        }
    }
}

fn temp_path_for(path: &Path) -> PathBuf {
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("rai-engine-mcp.json");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    path.with_file_name(format!("{file_name}.{}.{}.tmp", std::process::id(), nonce))
}

fn validate_discovery(value: &McpDiscovery) -> Result<(), String> {
    if value.url.trim().is_empty() {
        return Err("MCP discovery URL is empty".to_string());
    }
    if value.token.trim().is_empty() {
        return Err("MCP discovery token is empty".to_string());
    }
    validate_loopback_http_url(&value.url)?;
    Ok(())
}

pub fn read_discovery(path: &Path) -> Result<McpDiscovery, String> {
    let body = fs::read_to_string(path)
        .map_err(|err| format!("Failed to read MCP discovery {}: {err}", path.display()))?;
    let value: McpDiscovery = serde_json::from_str(&body)
        .map_err(|err| format!("Failed to parse MCP discovery {}: {err}", path.display()))?;
    validate_discovery(&value)?;
    Ok(value)
}

pub fn remove_discovery_if_pid(path: &Path, pid: u32) {
    let Ok(value) = read_discovery(path) else {
        return;
    };
    if value.pid == pid {
        let _ = fs::remove_file(path);
    }
}

pub fn validate_loopback_http_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    let Some(rest) = trimmed.strip_prefix("http://") else {
        return Err(format!(
            "MCP URL must be a loopback HTTP URL (http://127.0.0.1:<port> or http://localhost:<port>): {trimmed}"
        ));
    };
    let authority = rest.trim_end_matches('/');
    if authority.is_empty()
        || authority.contains('/')
        || authority.contains('?')
        || authority.contains('#')
    {
        return Err(format!(
            "MCP URL must not contain a path/query/fragment: {trimmed}"
        ));
    }
    let (host, port_text) = authority
        .rsplit_once(':')
        .ok_or_else(|| format!("MCP URL must include an explicit port: {trimmed}"))?;
    let host_ok = host.eq_ignore_ascii_case("127.0.0.1") || host.eq_ignore_ascii_case("localhost");
    if !host_ok {
        return Err(format!(
            "MCP URL host must be loopback (127.0.0.1 or localhost): {trimmed}"
        ));
    }
    let port: u16 = port_text
        .parse()
        .map_err(|_| format!("MCP URL has an invalid port: {trimmed}"))?;
    if port == 0 {
        return Err(format!("MCP URL has an invalid port: {trimmed}"));
    }
    let canonical_host = if host.eq_ignore_ascii_case("localhost") {
        "localhost"
    } else {
        "127.0.0.1"
    };
    Ok(format!("http://{canonical_host}:{port}"))
}

pub fn resolve_endpoint_with(
    url: Option<&str>,
    token: Option<&str>,
    discovery: Option<&McpDiscovery>,
) -> Result<(String, String), String> {
    let url = url.map(str::trim).filter(|value| !value.is_empty());
    let token = token.map(str::trim).filter(|value| !value.is_empty());
    match (url, token) {
        (Some(url), Some(token)) => Ok((validate_loopback_http_url(url)?, token.to_string())),
        (Some(_), None) | (None, Some(_)) => Err(format!(
            "Both {MCP_URL_ENV} and {MCP_TOKEN_ENV} must be set together"
        )),
        (None, None) => {
            let discovery = discovery.ok_or_else(|| {
                format!(
                    "RAI-ENGINE MCP endpoint not found. Start the RAI-ENGINE editor (it writes {}) or set {MCP_URL_ENV} and {MCP_TOKEN_ENV}.",
                    default_discovery_path().display()
                )
            })?;
            validate_discovery(discovery)?;
            Ok((
                validate_loopback_http_url(&discovery.url)?,
                discovery.token.trim().to_string(),
            ))
        }
    }
}

pub fn resolve_endpoint() -> Result<(String, String), String> {
    let url = std::env::var(MCP_URL_ENV).ok();
    let token = std::env::var(MCP_TOKEN_ENV).ok();
    let url_ref = url.as_deref();
    let token_ref = token.as_deref();
    let has_explicit = url_ref.map(str::trim).filter(|v| !v.is_empty()).is_some()
        || token_ref.map(str::trim).filter(|v| !v.is_empty()).is_some();
    if has_explicit {
        return resolve_endpoint_with(url_ref, token_ref, None);
    }
    let path = discovery_path();
    let discovery = read_discovery(&path).map_err(|err| {
        format!(
            "{err}. Start the RAI-ENGINE editor (it writes the discovery file) or set {MCP_URL_ENV} and {MCP_TOKEN_ENV}."
        )
    })?;
    resolve_endpoint_with(None, None, Some(&discovery))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn sample_discovery() -> McpDiscovery {
        McpDiscovery {
            url: "http://127.0.0.1:43123".to_string(),
            token: "secret-token".to_string(),
            pid: 4242,
            project: Some("demo".to_string()),
            workspace: Some("C:/tmp/demo".to_string()),
            started_at_ms: 123,
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rai-mcp-{name}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn discovery_roundtrip() {
        let dir = temp_dir("roundtrip");
        let path = dir.join(DISCOVERY_FILE_NAME);
        let value = sample_discovery();
        write_discovery(&path, &value).expect("write");
        let loaded = read_discovery(&path).expect("read");
        assert_eq!(loaded, value);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn discovery_path_override_uses_explicit_value() {
        let explicit = OsStr::new("C:/tmp/custom-mcp.json");
        assert_eq!(
            discovery_path_from(Some(explicit)),
            PathBuf::from("C:/tmp/custom-mcp.json")
        );
        assert_eq!(
            discovery_path_from(Some(OsStr::new(""))),
            default_discovery_path()
        );
        assert_eq!(discovery_path_from(None), default_discovery_path());
    }

    #[test]
    fn remove_discovery_only_when_pid_matches() {
        let dir = temp_dir("remove");
        let path = dir.join(DISCOVERY_FILE_NAME);
        let value = sample_discovery();
        write_discovery(&path, &value).expect("write");
        remove_discovery_if_pid(&path, 9999);
        assert!(path.exists(), "different pid must not remove file");
        remove_discovery_if_pid(&path, value.pid);
        assert!(!path.exists(), "matching pid must remove file");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn endpoint_validation_accepts_loopback_and_rejects_others() {
        assert_eq!(
            validate_loopback_http_url("http://127.0.0.1:3210/").expect("valid"),
            "http://127.0.0.1:3210"
        );
        assert_eq!(
            validate_loopback_http_url("http://localhost:9999").expect("valid"),
            "http://localhost:9999"
        );
        for bad in [
            "https://127.0.0.1:3210",
            "http://example.com:3210",
            "http://127.0.0.1",
            "http://127.0.0.1:0",
            "http://127.0.0.1:3210/mcp",
            "http://127.0.0.1:70000",
            "",
        ] {
            assert!(
                validate_loopback_http_url(bad).is_err(),
                "should reject: {bad}"
            );
        }
    }

    #[test]
    fn resolve_endpoint_with_sources() {
        let discovery = sample_discovery();
        let (url, token) = resolve_endpoint_with(None, None, Some(&discovery)).expect("discovery");
        assert_eq!(url, "http://127.0.0.1:43123");
        assert_eq!(token, "secret-token");

        let (url, token) =
            resolve_endpoint_with(Some("http://localhost:5555/"), Some("env-token"), None)
                .expect("env");
        assert_eq!(url, "http://localhost:5555");
        assert_eq!(token, "env-token");

        let err =
            resolve_endpoint_with(Some("http://127.0.0.1:1"), None, None).expect_err("partial");
        assert!(err.contains(MCP_URL_ENV));
        assert!(err.contains(MCP_TOKEN_ENV));

        let err = resolve_endpoint_with(None, None, None).expect_err("missing");
        assert!(err.contains("RAI-ENGINE MCP endpoint not found"));
    }
}
