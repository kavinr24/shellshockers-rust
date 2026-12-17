//! Tiny HTTPS client and live map asset cache for the native client.
//!
//! The game client fetches map manifests (`maps/<filename>.json?<hash>`) and
//! the shared prefab kit (`models/map.glb`) directly over HTTPS. Everything is
//! cached under `analysis/maps/` so later launches load from disk.

use anyhow::{Context, Result, bail};
use rustls::pki_types::ServerName;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

const USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36";

pub struct HttpResponse {
    pub status: u16,
    pub location: Option<String>,
    pub body: Vec<u8>,
}

/// Split an HTTP/1.1 response and decode a chunked body when present.
pub fn parse_http_response(raw: &[u8]) -> Result<HttpResponse> {
    let header_end = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .context("HTTP response has no header terminator")?;
    let header_text = String::from_utf8_lossy(&raw[..header_end]);
    let mut lines = header_text.split("\r\n");
    let status_line = lines.next().context("HTTP response has no status line")?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .context("HTTP status line has no code")?
        .parse()
        .with_context(|| format!("invalid HTTP status line {status_line:?}"))?;
    let mut location = None;
    let mut chunked = false;
    let mut content_length = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        match name.trim().to_ascii_lowercase().as_str() {
            "location" => location = Some(value.to_string()),
            "transfer-encoding" if value.to_ascii_lowercase().contains("chunked") => {
                chunked = true
            }
            "content-length" => content_length = value.parse::<usize>().ok(),
            _ => {}
        }
    }
    let raw_body = &raw[header_end + 4..];
    let body = if chunked {
        decode_chunked(raw_body)?
    } else if let Some(len) = content_length {
        raw_body[..len.min(raw_body.len())].to_vec()
    } else {
        raw_body.to_vec()
    };
    Ok(HttpResponse {
        status,
        location,
        body,
    })
}

fn decode_chunked(mut data: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    loop {
        let line_end = data
            .windows(2)
            .position(|window| window == b"\r\n")
            .context("truncated chunked HTTP body")?;
        let size_line = std::str::from_utf8(&data[..line_end]).context("bad chunk size line")?;
        let size_text = size_line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16)
            .with_context(|| format!("invalid chunk size {size_text:?}"))?;
        data = &data[line_end + 2..];
        if size == 0 {
            break;
        }
        if data.len() < size + 2 {
            bail!("truncated chunk data (want {size} bytes, have {})", data.len());
        }
        out.extend_from_slice(&data[..size]);
        data = &data[size + 2..];
    }
    Ok(out)
}

async fn fetch_once(url: &str) -> Result<HttpResponse> {
    let rest = url
        .strip_prefix("https://")
        .with_context(|| format!("only https URLs are supported: {url}"))?;
    let (host_port, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    let host = host_port.split(':').next().unwrap_or(host_port);
    let port = host_port
        .split(':')
        .nth(1)
        .and_then(|p| p.parse::<u16>().ok())
        .unwrap_or(443);
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    #[allow(deprecated)]
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(roots)
        .with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(config));
    let server_name = ServerName::try_from(host.to_string())
        .with_context(|| format!("invalid TLS server name {host:?}"))?;
    let tcp = tokio::time::timeout(Duration::from_secs(20), TcpStream::connect((host, port)))
        .await
        .with_context(|| format!("timed out connecting to {host}:{port}"))??;
    let mut tls = connector
        .connect(server_name, tcp)
        .await
        .with_context(|| format!("TLS handshake failed for {host}"))?;
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {host}\r\nUser-Agent: {USER_AGENT}\r\nAccept: */*\r\nConnection: close\r\n\r\n"
    );
    tls.write_all(request.as_bytes()).await?;
    let mut raw = Vec::new();
    tokio::time::timeout(Duration::from_secs(90), tls.read_to_end(&mut raw))
        .await
        .with_context(|| format!("timed out downloading {url}"))??;
    parse_http_response(&raw).with_context(|| format!("bad HTTP response from {url}"))
}

/// HTTPS GET with up to four redirect hops.
pub async fn fetch_url(url: &str) -> Result<Vec<u8>> {
    let mut current = url.to_string();
    for _ in 0..5 {
        let response = fetch_once(&current).await?;
        match response.status {
            200..=299 => return Ok(response.body),
            301 | 302 | 303 | 307 | 308 => {
                let location = response
                    .location
                    .with_context(|| format!("redirect {} without Location from {current}", response.status))?;
                current = if location.starts_with("https://") {
                    location
                } else if let Some(rest) = location.strip_prefix('/') {
                    let host = current
                        .strip_prefix("https://")
                        .and_then(|s| s.split('/').next())
                        .unwrap_or("shellshock.io");
                    format!("https://{host}/{rest}")
                } else {
                    bail!("unsupported redirect location {location:?}");
                };
            }
            other => bail!("HTTP {other} while fetching {current}"),
        }
    }
    bail!("too many redirects while fetching {url}")
}

fn complete_map_dir(dir: &Path, filename: &str) -> bool {
    dir.join(format!("{filename}.json")).is_file() && dir.join("map.glb").is_file()
}

fn find_cached_glb(cache_root: &Path) -> Option<PathBuf> {
    let direct = cache_root.join("map.glb");
    if direct.is_file() {
        return Some(direct);
    }
    if let Ok(entries) = std::fs::read_dir(cache_root) {
        for entry in entries.flatten() {
            let candidate = entry.path().join("map.glb");
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Ensure the manifest JSON and `map.glb` for a live map index exist locally.
/// Returns the folder that `SceneData::load` can read.
pub async fn ensure_map_assets(map_idx: u8, cache_root: &Path) -> Result<PathBuf> {
    let info = crate::maps::map_info(map_idx)
        .with_context(|| format!("map index {map_idx} is not in the live catalog"))?;
    let legacy = cache_root.join(format!("map{map_idx}"));
    if complete_map_dir(&legacy, info.filename) {
        return Ok(legacy);
    }
    let dir = cache_root.join(format!("{map_idx}_{}", info.filename));
    std::fs::create_dir_all(&dir)
        .with_context(|| format!("failed to create {}", dir.display()))?;
    let manifest_path = dir.join(format!("{}.json", info.filename));
    if !manifest_path.is_file() {
        let url = format!(
            "https://shellshock.io/maps/{}.json?{}",
            info.filename, info.hash
        );
        println!("[assets] downloading map manifest {url}");
        let bytes = fetch_url(&url).await?;
        serde_json::from_slice::<serde_json::Value>(&bytes).context("manifest is not valid JSON")?;
        std::fs::write(&manifest_path, bytes)
            .with_context(|| format!("failed to write {}", manifest_path.display()))?;
    }
    let glb_path = dir.join("map.glb");
    if !glb_path.is_file() {
        if let Some(cached) = find_cached_glb(cache_root) {
            std::fs::copy(&cached, &glb_path)
                .with_context(|| format!("failed to copy {} to {}", cached.display(), glb_path.display()))?;
        } else {
            let url = "https://shellshock.io/models/map.glb";
            println!("[assets] downloading prefab kit {url}");
            let bytes = fetch_url(url).await?;
            if bytes.len() < 20 || &bytes[..4] != b"glTF" {
                bail!("models/map.glb response is not a GLB file");
            }
            std::fs::write(&glb_path, &bytes)
                .with_context(|| format!("failed to write {}", glb_path.display()))?;
            let _ = std::fs::write(cache_root.join("map.glb"), &bytes);
        }
    }
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_plain_and_chunked_http_responses() {
        let plain = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello extra";
        let response = parse_http_response(plain).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"hello");
        assert!(response.location.is_none());

        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6;ext=1\r\n world\r\n0\r\n\r\n";
        let response = parse_http_response(chunked).unwrap();
        assert_eq!(response.body, b"hello world");

        let redirect = b"HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 0\r\n\r\n";
        let response = parse_http_response(redirect).unwrap();
        assert_eq!(response.status, 302);
        assert_eq!(response.location.as_deref(), Some("/other"));
    }

    #[test]
    fn rejects_bad_http_responses() {
        assert!(parse_http_response(b"garbage").is_err());
        assert!(parse_http_response(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n").is_err());
    }
}
