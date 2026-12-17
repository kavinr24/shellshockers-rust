//! Matchmaker JSON WebSocket: region list, ping probes and findGame.

use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
    tungstenite::{Message, client::IntoClientRequest, http::HeaderValue},
};

pub const MATCHMAKER_URL: &str = "wss://shellshock.io/matchmaker/";

pub type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

#[derive(Debug, Clone, Deserialize)]
pub struct Region {
    pub id: String,
    pub sub: String,
    #[serde(skip)]
    pub ping_ms: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct GameFound {
    pub region: String,
    pub subdomain: String,
    pub id: String,
    pub uuid: String,
    #[serde(default)]
    pub private: bool,
    #[serde(default, rename = "noobLobby")]
    pub noob_lobby: bool,
}

pub async fn connect(url: &str) -> Result<Ws> {
    let mut request = url.into_client_request()?;
    let headers = request.headers_mut();
    headers.insert(
        "User-Agent",
        HeaderValue::from_static(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36",
        ),
    );
    headers.insert("Origin", HeaderValue::from_static("https://shellshock.io"));
    let (ws, _response) = connect_async(request)
        .await
        .with_context(|| format!("failed to connect to {url}"))?;
    Ok(ws)
}

async fn send_json(ws: &mut Ws, value: &Value) -> Result<()> {
    ws.send(Message::Text(value.to_string().into()))
        .await
        .context("failed to send WebSocket text frame")?;
    Ok(())
}

/// Ask the matchmaker for the region list and ping every region.
pub async fn fetch_regions() -> Result<Vec<Region>> {
    let mut ws = connect(MATCHMAKER_URL).await?;
    send_json(&mut ws, &json!({ "command": "regionList" })).await?;

    let regions = tokio::time::timeout(Duration::from_secs(12), async {
        while let Some(message) = ws.next().await {
            let message = message.context("matchmaker socket error")?;
            match message {
                Message::Text(text) => {
                    let value: Value = serde_json::from_str(&text)
                        .with_context(|| format!("invalid matchmaker JSON: {text}"))?;
                    match value.get("command").and_then(Value::as_str) {
                        Some("regionList") => {
                            let list = value.get("regionList").cloned().unwrap_or(Value::Null);
                            let regions: Vec<Region> = serde_json::from_value(list)
                                .context("invalid regionList payload")?;
                            let _ = ws.close(None).await;
                            return Ok::<Vec<Region>, anyhow::Error>(regions);
                        }
                        Some("notice") => continue,
                        _ => continue,
                    }
                }
                Message::Close(frame) => match frame {
                    Some(frame) => bail!(
                        "matchmaker closed before regionList: code={} reason={:?}",
                        u16::from(frame.code),
                        frame.reason.to_string()
                    ),
                    None => bail!("matchmaker closed before sending regionList"),
                },
                Message::Ping(_) | Message::Pong(_) => continue,
                Message::Binary(bytes) => {
                    eprintln!("[match] unexpected binary frame ({} bytes)", bytes.len());
                    continue;
                }
                _ => continue,
            }
        }
        bail!("matchmaker closed before sending regionList")
    })
    .await
    .context("timed out waiting for the region list")??;

    Ok(regions)
}

async fn probe_region(region: &Region) -> Option<u64> {
    let url = format!("wss://{}.shellshock.io/game/", region.sub);
    let start = Instant::now();

    let attempt = async {
        let mut ws = connect(&url).await.ok()?;
        ws.send(Message::Text(r#"{"command":"ping"}"#.into()))
            .await
            .ok()?;
        while let Some(message) = ws.next().await {
            let message = message.ok()?;
            if let Message::Text(text) = message
                && text.contains("ping")
            {
                let _ = ws.close(None).await;
                return Some(start.elapsed().as_millis() as u64);
            }
        }
        None
    };

    tokio::time::timeout(Duration::from_secs(4), attempt)
        .await
        .ok()
        .flatten()
}

/// Ping all regions concurrently and fill in `ping_ms`.
pub async fn probe_regions(regions: &mut [Region]) {
    let results = futures_util::future::join_all(regions.iter().map(probe_region)).await;
    for (region, ping) in regions.iter_mut().zip(results) {
        region.ping_ms = ping;
    }
    regions.sort_by_key(|r| (r.ping_ms.is_none(), r.ping_ms.unwrap_or(u64::MAX)));
}

/// Pick the requested region or the one with the lowest measured ping.
pub fn choose_region<'a>(regions: &'a [Region], requested: Option<&str>) -> Result<&'a Region> {
    if let Some(id) = requested {
        return regions
            .iter()
            .find(|r| r.id.eq_ignore_ascii_case(id))
            .with_context(|| {
                let available: Vec<&str> = regions.iter().map(|r| r.id.as_str()).collect();
                format!("unknown region {id:?}; available: {}", available.join(", "))
            });
    }

    regions
        .iter()
        .min_by_key(|r| r.ping_ms.unwrap_or(u64::MAX))
        .with_context(|| "the matchmaker returned no regions")
}

/// Build the `findGame` JSON request. `map` is only sent for create-private
/// (`playType = 1`), matching the live web client.
pub fn find_game_request(
    session_id: &str,
    region: &str,
    play_type: u8,
    game_type: u8,
    map: Option<u8>,
) -> Value {
    let mut request = json!({
        "command": "findGame",
        "region": region,
        "playType": play_type,
        "gameType": game_type,
        "sessionId": session_id,
        "noobLobby": false,
    });
    if play_type == 1 {
        if let Some(map_idx) = map {
            request["map"] = json!(map_idx);
        }
    }
    request
}

/// Send `findGame` and wait for `gameFound`.
pub async fn find_game(
    session_id: &str,
    region: &str,
    play_type: u8,
    game_type: u8,
    map: Option<u8>,
) -> Result<GameFound> {
    let mut ws = connect(MATCHMAKER_URL).await?;
    let request = find_game_request(session_id, region, play_type, game_type, map);
    send_json(&mut ws, &request).await?;

    let found = tokio::time::timeout(Duration::from_secs(20), async {
        while let Some(message) = ws.next().await {
            let message = message.context("matchmaker socket error")?;
            if let Message::Text(text) = message {
                let value: Value = serde_json::from_str(&text)
                    .with_context(|| format!("invalid matchmaker JSON: {text}"))?;
                if let Some(error) = value.get("error") {
                    bail!("matchmaker rejected findGame: {error}");
                }
                if value.get("command").and_then(Value::as_str) == Some("gameFound") {
                    let found: GameFound =
                        serde_json::from_value(value).context("invalid gameFound payload")?;
                    let _ = ws.close(None).await;
                    return Ok::<GameFound, anyhow::Error>(found);
                }
            }
        }
        bail!("matchmaker closed before sending gameFound")
    })
    .await
    .context("timed out waiting for gameFound")??;

    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_game_request_adds_map_only_for_create_private() {
        let request = find_game_request("session-id", "useast", 1, 2, Some(64));
        assert_eq!(request["command"], "findGame");
        assert_eq!(request["playType"], 1);
        assert_eq!(request["gameType"], 2);
        assert_eq!(request["map"], 64);
        assert_eq!(request["noobLobby"], false);

        let public = find_game_request("session-id", "useast", 0, 2, Some(64));
        assert!(public.get("map").is_none());

        let no_map = find_game_request("session-id", "useast", 1, 3, None);
        assert!(no_map.get("map").is_none());
    }
}

/// Print the region table.
pub fn print_regions(regions: &[Region]) {
    println!("{:<10} {:<40} {:>8}", "REGION", "SUBDOMAIN", "PING");
    for region in regions {
        let ping = match region.ping_ms {
            Some(ms) => format!("{ms} ms"),
            None => "timeout".to_string(),
        };
        println!("{:<10} {:<40} {:>8}", region.id, region.sub, ping);
    }
}
