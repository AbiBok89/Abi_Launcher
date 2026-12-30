use crate::commands::AppContext;
use crate::types::{Loader, ModChange};
use serde_json::{json, Value};
use tauri::{State, WebviewWindow};

struct Snapshot {
    key: String,
    when: String,
    preview: Value,
    created: std::time::Instant,
}
static SNAPSHOT: std::sync::Mutex<Option<Snapshot>> = std::sync::Mutex::new(None);

fn player_name(name: &str) -> Option<&str> {
    ((3..=16).contains(&name.len()) && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_'))
        .then_some(name)
}

fn attach_name(body: &mut Value, preview: &Value, consent: bool) {
    if consent {
        if let Some(name) = preview["nickname"].as_str().and_then(player_name) {
            body["summary"]["nickname"] = json!(name);
            body["nicknameConsent"] = json!(true);
        }
    }
}

pub(crate) fn share_files(bytes: Vec<u8>, personal: Vec<String>) -> Option<Value> {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).ok()?;
    let mut files = json!({});
    let omit=regex::Regex::new(r"(?i)\[chat\]|<(?:chat|whisper)>|chat message|private message|/login\b|/register\b|/(?:msg|tell|w)\s|command.line|jvm arguments|authorization|access.?token|refresh.?token|client.?token|password|api.?key|webhook|cookie|secret|--session|environment variables:").ok()?;
    let private=regex::Regex::new(r#"(?i)https?://[^\s"]+|[a-z]:(?:\\+|/)[^\s"]+|/(?:home|users|root)/[^\s"]+|[\w.+-]+@[\w.-]+|\b(?:\d{1,3}\.){3}\d{1,3}\b|\b[0-9a-f]{8}-[0-9a-f-]{27}\b|\b[a-z0-9_-]{32,}\b"#).ok()?;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).ok()?;
        let name = entry.name().ok()?.into_owned();
        let dest = match name.as_str() {
            "summary.json" => "environment.json",
            "java-threads.txt"
            | "logs/latest.log"
            | "logs/debug.log"
            | "logs/launcher.log"
            | "crash-report.txt"
            | "mods-list.txt"
            | "options-safe.txt"
            | "java-list.txt"
            | "recent-mod-changes.json"
            | "PROMPT_FOR_GEMINI.md"
            | "GEMINI_REPORT.md" => name.as_str(),
            s if s.starts_with("hs_err_pid") && s.ends_with(".log") => "hs_err.log",
            _ => continue,
        };
        let mut raw = String::new();
        if dest == "java-threads.txt" {
            entry.take(9 * 1024 * 1024).read_to_string(&mut raw).ok()?;
            let mut short = String::new();
            for part in raw.split("Снимок потоков Java").skip(1).take(2) {
                short.push_str("Снимок потоков Java");
                let mut end = part.len().min(440 * 1024);
                while !part.is_char_boundary(end) { end -= 1; }
                short.push_str(&part[..end]);
                if end < part.len() { short.push_str("\n[снимок сокращён]\n"); }
            }
            raw = short;
        } else {
            entry.take(2 * 1024 * 1024).read_to_string(&mut raw).ok()?;
        }
        let mut text = String::new();
        for line in raw.lines() {
            if dest == "hs_err.log" && line.contains("Environment Variables:") {
                break;
            }
            if omit.is_match(line) {
                continue;
            }
            let mut line = line.replace('\0', "");
            for value in personal.iter().filter(|s| !s.is_empty()) {
                line = line.replace(value, "[скрыто]");
            }
            text.push_str(&private.replace_all(&line, "[скрыто]"));
            text.push('\n');
        }
        if text.len() > 1024 * 1024 {
            return None;
        }
        files[dest] = json!(text);
    }
    if files.as_object()?.is_empty()
        || serde_json::to_vec(&files).ok()?.len() > 4 * 1024 * 1024 - 32768
    {
        return None;
    }
    Some(files)
}

pub(crate) fn endpoint() -> Result<String, String> {
    let dst = std::env::var("ABI_DIAGNOSTICS_URL")
        .unwrap_or_else(|_| "https://abiclub.of.by/api/diagnostics".into());
    match dst.trim_end_matches('/') {
        "https://abiclub.of.by/api/diagnostics" | "http://127.0.0.1:3838/api/diagnostics" => {
            Ok(format!("{}/reports", dst.trim_end_matches('/')))
        }
        _ => Err("Недопустимый адрес службы диагностики".into()),
    }
}

// Recognise a fixed vocabulary locally. Never transmit snippets or the command line.
fn signals(text: &str) -> Vec<&'static str> {
    let text = text.to_ascii_lowercase();
    [
        ("invalid session", "invalid-session"),
        ("native memory allocation", "native-memory"),
        ("missing mandatory dependencies", "missing-dependency"),
        ("duplicate mod", "duplicate-mod"),
        ("unsupportedclassversionerror", "incompatible-java"),
        ("java heap space", "heap-space"),
        ("zipexception", "invalid-archive"),
        ("mixin", "mixin"),
        ("glfw error", "glfw"),
        ("connection refused", "cannot-connect"),
        ("no space left", "disk-full"),
        ("stackoverflowerror", "stack-overflow"),
        ("noclassdeffounderror", "missing-class"),
        ("outofmemoryerror", "not-enough-memory"),
        ("accessdeniedexception", "access-denied"),
    ]
    .into_iter()
    .filter_map(|(pattern, code)| text.contains(pattern).then_some(code))
    .collect()
}

fn jar_names(paths: &[String]) -> Vec<&str> {
    paths
        .iter()
        .filter_map(|p| p.strip_prefix("mods/"))
        .filter(|p| {
            p.len() <= 129
                && p.len() > 4
                && p.to_ascii_lowercase().ends_with(".jar")
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_+().-".contains(&b))
        })
        .take(20)
        .collect()
}

pub(crate) fn context(notice: Option<&ModChange>, text: &str) -> Value {
    json!({
        "signals": signals(text),
        "added": notice.map(|h|jar_names(&h.added)).unwrap_or_default(),
        "updated": notice.map(|h|jar_names(&h.updated)).unwrap_or_default(),
        "removed": notice.map(|h|jar_names(&h.removed)).unwrap_or_default()
    })
}

#[tauri::command]
pub(crate) async fn crash_feedback(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
    occurred_at: String,
    confirmation: Option<Value>,
) -> Result<Value, String> {
    if window.label() != "main" {
        return Err("Доступ запрещён".into());
    }
    let report = state
        .service
        .get_last_crash_report(&pack_key)
        .filter(|r| r.occurred_at == occurred_at)
        .ok_or("Для отправки доступен только последний сбой текущего сеанса.")?;
    let instance = state
        .service
        .instance_dir_for_pack(&pack_key)
        .await
        .map_err(|_| "Не удалось открыть папку сборки")?;
    let m = crate::pack_updater::read_local_manifest(&instance)
        .await
        .ok_or("Не найден манифест установленной сборки")?;
    let history = crate::pack_updater::mod_history(&instance).await;
    let latest = history.first().filter(|h| h.version == m.version);
    let summary = json!({
        "pack": m.pack_id, "version": m.version,
        "launcher": env!("CARGO_PKG_VERSION"), "exit": report.exit_code,
        "category": report.diagnosis_category,
        "added": latest.map_or(0, |h| h.added.len()),
        "updated": latest.map_or(0, |h| h.updated.len()),
        "removed": latest.map_or(0, |h| h.removed.len())
    });
    let mut archive = context(latest, &report.excerpt);
    archive["minecraft"] = json!(m.minecraft);
    archive["loader"] = json!(match m.loader {
        Loader::Vanilla => "vanilla",
        Loader::Forge { .. } => "forge",
        Loader::Neoforge { .. } => "neoforge",
        Loader::Fabric { .. } => "fabric",
    });
    archive["platform"] = json!(std::env::consts::OS);
    let url = endpoint()?;
    let mut preview = json!({"summary":summary,"archive":archive,"url":url});
    let session = state.service.get_auth_session().await;
    if let Some(name) = session.as_ref().and_then(|s| player_name(&s.username)) {
        preview["nickname"] = json!(name);
    }
    let Some(c) = confirmation else {
        let mut personal = Vec::new();
        if let Some(session) = session {
            personal.extend([
                session.access_token,
                session.client_token,
                session.uuid,
                session.username,
            ]);
        }
        let safe_dirs = ["logs", "crash-reports", "mods"].iter().all(|dir| {
            std::fs::symlink_metadata(instance.join(dir))
                .map(|m| m.is_dir() && !m.is_symlink())
                .unwrap_or_else(|e| e.kind() == std::io::ErrorKind::NotFound)
        });
        if safe_dirs {
            if let Ok((_, bytes)) = state.service.export_crash_bundle_zip(&pack_key).await {
                if let Ok(Some(files)) =
                    tokio::task::spawn_blocking(move || share_files(bytes, personal)).await
                {
                    preview["files"] = files;
                }
            }
        }
        let created = std::time::Instant::now();
        *SNAPSHOT.lock().map_err(|_| "Ошибка подготовки")? = Some(Snapshot {
            key: pack_key,
            when: occurred_at,
            preview: preview.clone(),
            created,
        });
        tokio::spawn(async move {
            tokio::time::sleep(std::time::Duration::from_secs(600)).await;
            if let Ok(mut cache) = SNAPSHOT.lock() {
                if cache.as_ref().is_some_and(|s| s.created == created) {
                    *cache = None;
                }
            }
        });
        return Ok(preview);
    };
    let files = {
        let cache = SNAPSHOT.lock().map_err(|_| "Ошибка подготовки")?;
        let snap = cache
            .as_ref()
            .filter(|s| {
                s.key == pack_key && s.when == occurred_at && s.created.elapsed().as_secs() < 600
            })
            .ok_or("Откройте окно отправки заново для обновления данных.")?;
        if snap.preview != c["preview"] {
            return Err("Проверьте данные заново.".into());
        }
        snap.preview["files"].clone()
    };
    if files.is_object() {
        preview["files"] = files.clone();
    }
    if c["consent"] != true || c["preview"] != preview {
        return Err(
            "Данные изменились. Откройте предпросмотр заново и подтвердите отправку.".into(),
        );
    }
    let id = c["id"]
        .as_str()
        .filter(|s| s.len() == 36)
        .ok_or("Некорректный номер отчёта")?;
    let attach = c["archiveConsent"] == true;
    let mut body = json!({"id":id,"consent":true,"archiveConsent":attach,"summary":summary,
        "archive": if attach { archive } else {Value::Null}});
    attach_name(&mut body, &preview, c["nicknameConsent"] == true);
    if c["logConsent"] == true {
        if !attach || !files.is_object() {
            return Err("Обновите список журналов.".into());
        }
        body["files"] = files;
        body["logConsent"] = json!(true);
    }
    post_report(url, body, id).await
}

pub(crate) async fn post_report(url: String, body: Value, id: &str) -> Result<Value, String> {
    let mut builder = reqwest::Client::builder();
    if url.starts_with("http://127.0.0.1:3838/") {
        builder = builder.no_proxy();
    }
    let client = builder
        .timeout(std::time::Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "Ошибка сети")?;
    let response = client
        .post(url)
        .json(&body)
        .send()
        .await
        .map_err(|_| "Нет ответа от службы диагностики. Можно повторить запрос.")?;
    match response.status().as_u16() {
        201 => {
            let bytes =
                crate::http::read_limited(response, 4096, &crate::error::CancelToken::new())
                    .await
                    .map_err(|_| "Нет подтверждения приёма")?;
            let ack: Value =
                serde_json::from_slice(&bytes).map_err(|_| "Не удалось прочитать ответ службы")?;
            if ack["id"] != id {
                return Err("Не совпал номер отчёта".into());
            }
            Ok(json!({"id":id}))
        }
        409 => Err("Такой номер отчёта уже зарегистрирован.".into()),
        413 => {
            Err("Журналы слишком большие. Снимите галочку с журналов и повторите отправку.".into())
        }
        429 => Err("Слишком много запросов. Повторите через минуту.".into()),
        422 => Err("Служба не приняла формат данных этой сборки.".into()),
        _ => Err("Служба диагностики недоступна. Сохраните локальный архив.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn nickname_is_optional_and_never_uses_email_or_id() {
        let mut body=json!({"summary":{}});
        for name in ["ab","test@example.org","Some User","12345678901234567",""] {
            attach_name(&mut body,&json!({"nickname":name}),true);
        }
        let preview=json!({"nickname":"Demo_123"});
        attach_name(&mut body,&preview,false);
        assert_eq!(body,json!({"summary":{}}));
        attach_name(&mut body,&preview,true);
        assert_eq!(body,json!({"summary":{"nickname":"Demo_123"},"nicknameConsent":true}));
    }
    #[test]
    fn both_hang_samples_survive_the_server_limit_and_are_filtered() {
        use std::io::{Cursor,Write};
        let mut zip=zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("java-threads.txt",zip::write::SimpleFileOptions::default()).unwrap();
        for sample in ["first","second"] {
            writeln!(zip,"Снимок потоков Java · {sample}\nFull thread dump\nPlayerDemo\n[CHAT] private\n{}", "at game.run()\n".repeat(45000)).unwrap();
        }
        let files=share_files(zip.finish().unwrap().into_inner(),vec!["PlayerDemo".into()]).unwrap();
        let text=files["java-threads.txt"].as_str().unwrap();
        assert!(text.contains("first") && text.contains("second"));
        assert!(!text.contains("PlayerDemo") && !text.contains("private"));
        assert!(text.len()<=1024*1024);
    }
    #[test]
    fn shared_logs_are_filtered_and_names_are_limited() {
        use std::io::{Cursor,Write};
        let mut zip=zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name,body) in [
            ("logs/latest.log","PlayerDemo [ERROR] mixin failed\n[CHAT] private text\nAuthorization: example\nC:\\Users\\PrivateUser\\game\nhttps://example.test/demo"),
            ("hs_err_pid1234.log","native error\nEnvironment Variables:\nprivate env"),
            ("summary.json","{}"),
            ("other.txt","ignored"),
        ] {
            zip.start_file(name,zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(body.as_bytes()).unwrap();
        }
        let files=share_files(zip.finish().unwrap().into_inner(),vec!["PlayerDemo".into()]).unwrap();
        assert_eq!(files.as_object().unwrap().len(),3);
        assert!(files["environment.json"].is_string());
        assert!(files["logs/latest.log"].as_str().unwrap().contains("mixin failed"));
        for hidden in ["PlayerDemo","private text","Authorization","PrivateUser","example.test","private env","ignored"] {
            assert!(!files.to_string().contains(hidden));
        }
    }
    #[test]
    fn only_diagnostic_markers_and_simple_jar_names_are_included() {
        let recent = ModChange {
            version: "1".into(),
            date: "2026".into(),
            added: vec![
                "mods/addon-1.jar".into(),
                "mods/../other.jar".into(),
                "config/game.toml".into(),
            ],
            updated: vec![],
            removed: vec![],
        };
        let details = context(
            Some(&recent),
            "Player joined from 127.0.0.1. Java heap space. C:\\Users\\User",
        );
        assert_eq!(
            details,
            json!({"added":["addon-1.jar"],"updated":[],"removed":[],"signals":["heap-space"]})
        );
    }
}
