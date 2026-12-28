use crate::{
    error::{AppResult, ErrorCode, LauncherError},
    types::PackInfoJson,
};
use ring::signature::{UnparsedPublicKey, ED25519};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;
pub fn invalid(msg: impl Into<String>) -> LauncherError {
    LauncherError::new(ErrorCode::ManifestInvalid, "Канал обновлений", msg.into())
}
pub fn preferences(root: &Path) -> Value {
    std::fs::read(root.join("channels.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Value>(&b).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}
#[tauri::command]
pub async fn distribution_settings(
    window: tauri::WebviewWindow,
    state: tauri::State<'_, crate::commands::AppContext>,
    change: Option<Value>,
) -> Result<Value, String> {
    if window.label() != "main" {
        return Err("Нет доступа".into());
    }
    let root = state.service.user_data_dir();
    let mut prefs = preferences(root);
    if let Some(obj) = change {
        let repo = obj["repo"]
            .as_str()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        let channel = obj["channel"].as_str().unwrap_or("");
        let code = obj["code"].as_str().unwrap_or("").trim();
        if !regex::Regex::new(r"^[\w.-]+/[\w.-]+$")
            .unwrap()
            .is_match(&repo)
        {
            return Err("Укажите владельца и репозиторий".into());
        }
        match channel {
            "stable" => {
                prefs.as_object_mut().unwrap().remove(&repo);
            }
            "beta" | "development"
                if code.len() == 32 && code.bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                prefs[repo] =
                    json!({"channel":channel,"hash":hex::encode(Sha256::digest(code.as_bytes()))});
            }
            _ => return Err("Введите выданный автором код из 32 символов".into()),
        }
        crate::fsutil::write_json_atomic(&root.join("channels.json"), &prefs)
            .await
            .map_err(|e| e.to_string())?;
    }
    for v in prefs.as_object_mut().unwrap().values_mut() {
        *v = v["channel"].clone();
    }
    Ok(
        json!({"choices":prefs,"signed":option_env!("ABI_PACK_PUBLIC_KEY").is_some(),"updates":option_env!("ABI_UPDATE_PUBLIC_KEY").is_some()}),
    )
}
pub fn verify(key: &str, text: &str, signature: &str) -> bool {
    let (Ok(pk), Ok(sig)) = (hex::decode(key.trim()), hex::decode(signature)) else {
        return false;
    };
    UnparsedPublicKey::new(&ED25519, pk)
        .verify(text.as_bytes(), &sig)
        .is_ok()
}
pub fn check_update(tag: &str, name: &str, hash: &str, body: &str) -> bool {
    let Some(pk) = option_env!("ABI_UPDATE_PUBLIC_KEY") else {
        return true;
    };
    let prefix = format!("<!-- ABI-ED25519 {name} ");
    body.lines().any(|line| {
        line.trim()
            .strip_prefix(&prefix)
            .and_then(|s| s.strip_suffix(" -->"))
            .is_some_and(|sig| {
                verify(
                    pk,
                    &format!("AbiLauncher/update/v1\n{tag}\n{name}\n{hash}"),
                    sig,
                )
            })
    })
}
pub fn select(
    raw: &str,
    mut info: PackInfoJson,
    pref: &Value,
    official: bool,
) -> AppResult<PackInfoJson> {
    let doc: Value = serde_json::from_str(raw).map_err(|e| invalid(e.to_string()))?;
    let channel = pref["channel"].as_str().unwrap_or("stable");
    let trusted = option_env!("ABI_PACK_PUBLIC_KEY").filter(|_| official);
    let Some(payload) = doc["abiDistribution"]["payload"].as_str() else {
        if channel != "stable" || trusted.is_some() || doc.get("abiDistribution").is_some() {
            return Err(invalid("Не найден канал или обязательная подпись"));
        }
        return Ok(info);
    };
    if let Some(key) = trusted {
        let sig = doc["abiDistribution"]["signature"].as_str().unwrap_or("");
        if !verify(key, &format!("AbiLauncher/distribution/v1\n{payload}"), sig) {
            return Err(invalid("Не удалось подтвердить подпись канала"));
        }
    }
    let data: Value =
        serde_json::from_str(payload).map_err(|_| invalid("Повреждены сведения о каналах"))?;
    if channel != "stable"
        && (!matches!(channel, "beta" | "development")
            || !pref["hash"].is_string()
            || data["invites"][channel] != pref["hash"])
    {
        return Err(invalid(
            "Код доступа к каналу недействителен. Проверьте раздел «Сеть».",
        ));
    }
    let chosen = &data[channel];
    let mut selected: PackInfoJson = serde_json::from_value(chosen["pack"].clone())
        .map_err(|_| invalid("Канал пока не опубликован"))?;
    if selected.id != info.id {
        return Err(invalid("Канал относится к другой сборке"));
    }
    selected.digest = chosen["sha256"].as_str().map(str::to_owned);
    if (trusted.is_some() || channel != "stable") && selected.digest.is_none() {
        return Err(invalid("Нет SHA-256 манифеста"));
    }
    if channel != "stable" {
        selected.name = format!("{} · {channel}", selected.name);
        selected.channel = channel.into();
    }
    let notice = data["notice"].as_str().unwrap_or("");
    if !notice.is_empty() {
        selected.summary = format!("{notice}\n{}", selected.summary)
    }
    if data["maintenance"] == true {
        selected.block = Some(format!("Технические работы. {notice}"))
    }
    if data["blocked"] == selected.version {
        selected.block = Some(format!(
            "Версия {} приостановлена автором. {notice}",
            selected.version
        ))
    }
    if let Some(v) = data["minimum"].as_str().filter(|s| !s.is_empty()) {
        if semver::Version::parse(env!("CARGO_PKG_VERSION")).unwrap()
            < semver::Version::parse(v).map_err(|_| invalid("Ошибка версии лаунчера"))?
        {
            selected.block = Some(format!("Требуется AbiLauncher {v} или новее"))
        }
    }
    info = selected;
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn channels_require_matching_invite_and_keep_stable_separate() {
        let base = json!({"schemaVersion":1,"id":"pack","name":"Demo","version":"1","minecraft":"1.20","loader":{"type":"vanilla"},"manifestUrl":"https://example.org/stable"});
        let mut beta = base.clone();
        beta["version"] = json!("2");
        let payload = json!({"stable":{"pack":base},"beta":{"pack":beta,"sha256":"a".repeat(64)},"invites":{"beta":"test"},"blocked":"2"});
        let raw = json!({"abiDistribution":{"payload":payload.to_string()}}).to_string();
        let choose = |pref: Value| {
            select(
                &raw,
                serde_json::from_value(base.clone()).unwrap(),
                &pref,
                false,
            )
        };
        assert!(choose(json!({"channel":"beta","hash":"wrong"})).is_err());
        let stable = choose(Value::Null).unwrap();
        assert_eq!(stable.version, "1");
        assert!(stable.block.is_none());
        let test = choose(json!({"channel":"beta","hash":"test"})).unwrap();
        assert_eq!(test.channel, "beta");
        assert!(test.block.is_some());
    }
    #[test]
    fn legacy_initial_merge_is_managed_only_by_new_clients() {
        let mut doc=json!({"schemaVersion":1,"packId":"pack","version":"2","minecraft":"1.20","loader":{"type":"vanilla"},
            "files":[{"path":"config/demo.toml","size":1,"sha256":"a".repeat(64),"mode":"initial","required":false,
            "url":"https://github.com/demo/pack/releases/download/v2/demo.toml","policy":{"mode":"merge","keys":["ui.theme"]}}]});
        let parsed=crate::catalog_service::parse_and_validate_manifest(&doc.to_string()).unwrap();
        assert_eq!(parsed.files[0].mode,crate::types::FileMode::Managed);
        assert!(parsed.files[0].required);
        doc["files"][0]["path"]=json!("mods/demo.jar");
        assert!(crate::catalog_service::parse_and_validate_manifest(&doc.to_string()).is_err());
    }
    #[test]
    fn signature_verification() {
        use ring::signature::{Ed25519KeyPair, KeyPair};
        let pair = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new()).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pair.as_ref()).unwrap();
        let key = hex::encode(pair.public_key().as_ref());
        let sig = hex::encode(pair.sign(b"record").as_ref());
        assert!(verify(&key, "record", &sig));
        assert!(!verify(&key, "changed", &sig));
    }
}
