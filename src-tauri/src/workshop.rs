//! Only fixed Modrinth endpoints are allowed. The UI confirms file hashes, not URLs.
use crate::{
    error::{AppResult, CancelToken, ErrorCode, LauncherError},
    fsutil::assert_real_inside,
    launcher_service::LauncherService,
    pack_updater::read_local_manifest,
    types::Loader,
};
use reqwest::{Client, RequestBuilder};
use serde_json::{json, Value};
use sha2::{Digest, Sha512};
use std::{
    collections::{HashMap, VecDeque},
    path::Path,
    time::Duration,
};

const API: &str = "https://api.modrinth.com/v2";
const LIMIT: u64 = 128 * 1024 * 1024;
fn err(s: impl Into<String>) -> LauncherError {
    LauncherError::new(ErrorCode::Conflict, "Modrinth", s)
}
fn id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}
fn field<'a>(v: &'a Value, k: &str) -> AppResult<&'a str> {
    v[k].as_str()
        .filter(|s| id(s))
        .ok_or_else(|| err("Некорректный идентификатор проекта"))
}
async fn load(r: RequestBuilder, max: usize, token: &CancelToken) -> AppResult<Vec<u8>> {
    token.check()?;
    let res = r
        .send()
        .await
        .map_err(|_| err("Нет соединения с Modrinth"))?;
    if !res.status().is_success() {
        return Err(err(format!("Modrinth вернул HTTP {}", res.status())));
    }
    crate::http::read_limited(res, max, token).await
}
async fn api(r: RequestBuilder, token: &CancelToken) -> AppResult<Value> {
    serde_json::from_slice(&load(r, 16 * 1024 * 1024, token).await?)
        .map_err(|_| err("Не удалось прочитать ответ Modrinth"))
}
fn jar(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".jar")
        && !name.contains('/')
        && crate::paths::check_relative_path(name).is_none()
}
async fn hash_files(dir: &Path, names: Vec<String>) -> AppResult<HashMap<String, String>> {
    let root = dir.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut files = HashMap::new();
        for name in names {
            if !jar(&name) {
                continue;
            }
            let path = root.join(&name);
            let meta = std::fs::symlink_metadata(&path)?;
            if !meta.is_file() || meta.len() > LIMIT {
                continue;
            }
            let mut sha = Sha512::new();
            let mut source = std::fs::File::open(path)?;
            let mut buf = [0; 65536];
            loop {
                let n = std::io::Read::read(&mut source, &mut buf)?;
                if n == 0 {
                    break;
                }
                sha.update(&buf[..n]);
            }
            files.insert(hex::encode(sha.finalize()), name);
        }
        Ok(files)
    })
    .await
    .map_err(|_| err("Не удалось сверить моды"))?
}

pub async fn run(s: &LauncherService, key: &str, action: &str, data: Value) -> AppResult<Value> {
    let (token, _guard) = s.acquire_op(key)?;
    let _lock = s.lock_library(key, false).await?;
    let root = s.instance_dir_for_pack(key).await?;
    let dir = root.join("mods");
    assert_real_inside(&root, &dir.join("file")).await?;
    let m = read_local_manifest(&root)
        .await
        .ok_or_else(|| err("Сначала установите сборку"))?;
    let loader = match m.loader {
        Loader::Fabric { .. } => "fabric",
        Loader::Forge { .. } => "forge",
        Loader::Neoforge { .. } => "neoforge",
        _ => return Err(err("В этой сборке нет загрузчика модов")),
    };
    let client = Client::builder()
        .user_agent(concat!(
            "AbiBok89/AbiLauncher/",
            env!("CARGO_PKG_VERSION"),
            " (https://github.com/AbiBok89/Abi_Launcher)"
        ))
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(90))
        .build()
        .map_err(|_| err("Ошибка клиента"))?;
    if action == "search" {
        let q = data.as_str().unwrap_or("").trim();
        if q.is_empty() || q.len() > 150 {
            return Err(err("Введите название мода"));
        }
        let facets = json!([
            ["project_type:mod"],
            [format!("versions:{}", m.minecraft)],
            [format!("categories:{loader}")],
            ["client_side!=unsupported"]
        ])
        .to_string();
        let reply = api(
            client.get(format!("{API}/search")).query(&[
                ("query", q),
                ("limit", "12"),
                ("facets", &facets),
            ]),
            &token,
        )
        .await?;
        return Ok(reply["hits"].clone());
    }
    if crate::pack_updater::read_pack_state(&root).await.is_none() {
        return Err(err("Сначала проверьте файлы сборки"));
    }
    let mut managed = LauncherService::managed_paths_set(&root).await;
    managed.extend(m.files.iter().map(|f| f.path.to_ascii_lowercase()));
    let mut names = vec![];
    if dir.exists() {
        let mut rd = tokio::fs::read_dir(&dir).await?;
        while let Some(e) = rd.next_entry().await? {
            let name = e.file_name().to_string_lossy().to_string();
            if e.file_type().await?.is_file() && jar(&name) {
                names.push(name)
            }
        }
    }
    let hashes = hash_files(&dir, names).await?;
    let loaders = json!([loader]);
    let versions = json!([m.minecraft]);
    let mut installed = HashMap::new();
    if !hashes.is_empty() {
        let list: Vec<_> = hashes.keys().collect();
        let mut map = serde_json::Map::new();
        for batch in list.chunks(250) {
            let result = api(
                client
                    .post(format!("{API}/version_files"))
                    .json(&json!({"hashes":batch,"algorithm":"sha512"})),
                &token,
            )
            .await?;
            map.extend(
                result
                    .as_object()
                    .ok_or_else(|| err("Неверный ответ Modrinth"))?
                    .clone(),
            );
        }
        let map = Value::Object(map);
        for (hash, name) in &hashes {
            if let Some(pid) = map[hash]["project_id"].as_str() {
                installed.insert(
                    pid.to_string(),
                    (name.clone(), map[hash]["id"].clone(), hash),
                );
            }
        }
        if action == "updates" {
            installed.retain(|_, (name, _, _)| {
                !managed.contains(&format!("mods/{}", name.to_ascii_lowercase()))
            });
            if installed.is_empty() {
                return Ok(json!([]));
            }
            let list = installed.values().map(|(_, _, h)| *h).collect::<Vec<_>>();
            let latest=api(client.post(format!("{API}/version_files/update")).json(&json!({"hashes":list,"algorithm":"sha512","loaders":loaders,"game_versions":versions})),&token).await?;
            let rows=installed.iter().filter_map(|(pid,(name,id,hash))|{
                let v=&latest[*hash];if v["id"].is_null()||v["id"]==*id{return None}
                Some(json!({"project_id":pid,"title":name,"version":v["id"],"description":v["version_number"]}))
            }).collect::<Vec<_>>();
            return Ok(json!(rows));
        }
    }
    if action == "updates" {
        return Ok(json!([]));
    }
    if !matches!(action, "plan" | "install") {
        return Err(err("Неизвестная операция"));
    }
    let first = field(&data, "project")?.to_owned();
    let mut queue = VecDeque::from([(first.clone(), data["version"].as_str().map(str::to_owned))]);
    let mut resolved = HashMap::<String, String>::new();
    let mut urls = vec![];
    let mut plan = vec![];
    let mut total = 0;
    while let Some((project, pin)) = queue.pop_front() {
        if let Some(chosen) = resolved.get(&project) {
            if pin.as_ref().is_some_and(|p| p != chosen) {
                return Err(err("Требуются разные версии одной зависимости"));
            }
            continue;
        }
        if resolved.len() >= 24 {
            return Err(err("Слишком много зависимостей"));
        }
        if installed.get(&project).is_some_and(|(name, _, _)| {
            managed.contains(&format!("mods/{}", name.to_ascii_lowercase()))
        }) {
            if project == first
                || pin
                    .as_ref()
                    .is_some_and(|required| installed[&project].1 != *required)
            {
                return Err(err(
                    "Этим модом управляет автор сборки. Обновите сборку целиком.",
                ));
            }
            continue;
        }
        if project != first
            && installed
                .get(&project)
                .is_some_and(|(_, v, _)| pin.as_ref().is_none_or(|p| p == v))
        {
            continue;
        }
        let v = if let Some(version) = pin {
            if !id(&version) {
                return Err(err("Неправильная версия"));
            }
            api(client.get(format!("{API}/version/{version}")), &token).await?
        } else {
            let list = api(
                client
                    .get(format!("{API}/project/{project}/version"))
                    .query(&[
                        ("loaders", loaders.to_string()),
                        ("game_versions", versions.to_string()),
                    ]),
                &token,
            )
            .await?;
            list.as_array()
                .and_then(|a| a.iter().find(|r| r["version_type"] == "release"))
                .cloned()
                .ok_or_else(|| {
                    err(format!(
                        "У проекта {project} нет стабильного выпуска для этой сборки"
                    ))
                })?
        };
        if v["project_id"] != project
            || !v["game_versions"]
                .as_array()
                .is_some_and(|a| a.contains(&versions[0]))
            || !v["loaders"]
                .as_array()
                .is_some_and(|a| a.contains(&loaders[0]))
        {
            return Err(err("Несовместимая версия мода"));
        }
        resolved.insert(project.clone(), field(&v, "id")?.to_string());
        let Some(files) = v["files"].as_array() else {
            return Err(err("Нет доступных файлов"));
        };
        let file = files
            .iter()
            .find(|f| f["primary"] == true)
            .or(files.first())
            .ok_or_else(|| err("Нет JAR"))?;
        let name = file["filename"]
            .as_str()
            .filter(|n| jar(n))
            .ok_or_else(|| err("Нужен корректный файл .jar"))?;
        let sha = file["hashes"]["sha512"]
            .as_str()
            .filter(|h| h.len() == 128 && h.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or_else(|| err("Нет SHA-512"))?;
        if hashes.contains_key(sha) {
            continue;
        }
        let url = file["url"]
            .as_str()
            .filter(|url| {
                url.starts_with(&format!(
                    "https://cdn.modrinth.com/data/{project}/versions/"
                ))
            })
            .ok_or_else(|| err("Посторонняя ссылка"))?;
        let size = file["size"]
            .as_u64()
            .filter(|v| *v > 0 && *v <= LIMIT)
            .ok_or_else(|| err("Файл больше 128 МБ"))?;
        total += size;
        if total > LIMIT * 3 {
            return Err(err("За один раз можно установить до 384 МБ"));
        }
        if managed.contains(&format!("mods/{}", name.to_ascii_lowercase()))
            || dir.join(name).exists()
            || dir.join(format!("{name}.disabled")).exists()
        {
            return Err(err(format!(
                "{name} уже есть в сборке. Проверьте раздел модов."
            )));
        }
        if let Some(deps) = v["dependencies"].as_array() {
            for dep in deps {
                if dep["dependency_type"] == "required" {
                    queue.push_back((
                        field(dep, "project_id")?.to_string(),
                        dep["version_id"].as_str().map(str::to_string),
                    ))
                }
                if dep["dependency_type"] == "incompatible"
                    && dep["project_id"]
                        .as_str()
                        .is_some_and(|id| installed.contains_key(id))
                {
                    return Err(err("Найден несовместимый пользовательский мод"));
                }
            }
        }
        let old = installed.get(&project).map(|(name, _, _)| name);
        plan.push(
            json!({"name":name,"sha":sha,"size":size,"old":old,"version":v["version_number"]}),
        );
        urls.push(url.to_string());
    }
    if action == "plan" {
        return Ok(json!(plan));
    }
    if data["plan"] != json!(plan) || plan.is_empty() {
        return Err(err("Список файлов изменился. Повторите проверку."));
    }
    let mut binaries = vec![];
    for (url, row) in urls.iter().zip(&plan) {
        let bytes = load(client.get(url), LIMIT as usize, &token).await?;
        if bytes.len() as u64 != row["size"].as_u64().unwrap()
            || hex::encode(Sha512::digest(&bytes)) != row["sha"]
            || zip::ZipArchive::new(std::io::Cursor::new(&bytes)).is_err()
        {
            return Err(err("Содержимое мода не совпало с данными Modrinth"));
        }
        binaries.push(bytes);
    }
    tokio::fs::create_dir_all(&dir).await?;
    let mut written: Vec<std::path::PathBuf> = Vec::new();
    let mut disabled: Vec<(std::path::PathBuf, std::path::PathBuf)> = Vec::new();
    let result: AppResult<()> = async {
        use tokio::io::AsyncWriteExt;
        for (row, bytes) in plan.iter().zip(&binaries) {
            let path = dir.join(row["name"].as_str().unwrap());
            let mut out = tokio::fs::File::create_new(&path).await?;
            written.push(path);
            out.write_all(bytes).await?;
            out.sync_all().await?;
        }
        for name in plan.iter().filter_map(|r| r["old"].as_str()) {
            let from = dir.join(name);
            let to = dir.join(format!("{name}.disabled"));
            if to.try_exists()? {
                return Err(err(
                    "Старая версия уже сохранена. Проверьте отключённые моды.",
                ));
            }
            tokio::fs::rename(&from, &to).await?;
            disabled.push((from, to));
        }
        Ok(())
    }
    .await;
    if let Err(e) = result {
        for (from, to) in disabled {
            let _ = tokio::fs::rename(to, from).await;
        }
        for path in written {
            let _ = tokio::fs::remove_file(path).await;
        }
        return Err(e);
    }
    Ok(json!(plan.len()))
}
