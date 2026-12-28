use crate::error::{AppResult, CancelToken, ErrorCode, LauncherError};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::Value;

#[derive(serde::Serialize, Clone)]
pub struct Appearance {
    skin: String,
    cape: Option<String>,
    slim: bool,
}

fn unavailable() -> LauncherError {
    LauncherError::new(
        ErrorCode::DownloadFailed,
        "Предпросмотр недоступен",
        "Проверьте соединение и наличие скина в личном кабинете.",
    )
}
async fn fetch(http: &reqwest::Client, url: &str, limit: usize) -> AppResult<Vec<u8>> {
    let res = http
        .get(url)
        .timeout(std::time::Duration::from_secs(8))
        .send()
        .await
        .map_err(|_| unavailable())?;
    if res.status() != reqwest::StatusCode::OK {
        return Err(unavailable());
    }
    crate::http::read_limited(res, limit, &CancelToken::new()).await
}
async fn texture(http: &reqwest::Client, value: &Value) -> AppResult<String> {
    let url = value["url"].as_str().ok_or_else(unavailable)?;
    let re =
        regex::Regex::new(r"^https://(eu\.)?abiclub\.of\.by/api/textures/[0-9a-fA-F]{32,64}\.png$")
            .unwrap();
    if !re.is_match(url) {
        return Err(unavailable());
    }
    let bytes = fetch(http, url, 2 * 1024 * 1024).await?;
    if bytes.len() < 24
        || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        || [16, 20]
            .iter()
            .any(|&i| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap()) > 2048)
    {
        return Err(unavailable());
    }
    Ok(format!("data:image/png;base64,{}", STANDARD.encode(bytes)))
}
pub async fn load(uuid: String) -> AppResult<Appearance> {
    let id = uuid.replace('-', "");
    if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(unavailable());
    }
    let http = crate::http::build_http_client();
    let mut profile = None;
    for base in ["https://abiclub.of.by", "https://eu.abiclub.of.by"] {
        let url = format!(
            "{base}/api/yggdrasil/sessionserver/session/minecraft/profile/{id}?unsigned=true"
        );
        if let Ok(data) = fetch(&http, &url, 65536).await {
            profile = serde_json::from_slice::<Value>(&data).ok();
            if profile.is_some() {
                break;
            }
        }
    }
    let profile = profile.ok_or_else(unavailable)?;
    let data = profile["properties"]
        .as_array()
        .and_then(|props| props.iter().find(|p| p["name"] == "textures"))
        .and_then(|p| p["value"].as_str())
        .ok_or_else(unavailable)?;
    let payload: Value = serde_json::from_slice(&STANDARD.decode(data).map_err(|_| unavailable())?)
        .map_err(|_| unavailable())?;
    let t = &payload["textures"];
    Ok(Appearance {
        skin: texture(&http, &t["SKIN"]).await?,
        cape: texture(&http, &t["CAPE"]).await.ok(),
        slim: t["SKIN"]["metadata"]["model"] == "slim",
    })
}
