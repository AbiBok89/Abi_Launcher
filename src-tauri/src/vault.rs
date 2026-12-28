use crate::{
    error::{AppResult, ErrorCode, LauncherError},
    fsutil::{assert_real_inside, read_json_file, write_json_atomic},
    launcher_service::LauncherService,
    library,
    pack_updater::read_local_manifest,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

fn err(s: impl Into<String>) -> LauncherError {
    LauncherError::new(ErrorCode::Filesystem, "Хранилище", s)
}
fn regular(m: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !m.is_symlink() && (m.is_dir() || m.is_file())
}

fn walk(
    path: &Path,
    strict: bool,
    visit: &mut impl FnMut(&Path, &fs::Metadata) -> AppResult<()>,
) -> AppResult<()> {
    let mut stack = vec![path.to_owned()];
    while let Some(p) = stack.pop() {
        let meta = fs::symlink_metadata(&p)?;
        if !regular(&meta) || !library::safe_path(&p) {
            if strict {
                return Err(err(format!(
                    "Пропущена ссылка или защищённая папка {}. Перенос остановлен.",
                    p.display()
                )));
            }
            continue;
        }
        visit(&p, &meta)?;
        if meta.is_dir() {
            for child in fs::read_dir(p)? {
                stack.push(child?.path());
            }
        }
    }
    Ok(())
}

fn scan(root: &Path) -> AppResult<(Value, Vec<PathBuf>)> {
    let mut counts = BTreeMap::<String, u64>::new();
    let mut total = 0;
    let mut clean = vec![];
    let mut recoverable = 0;
    let mut shots = vec![];
    walk(root, false, &mut |path, meta| {
        if meta.is_dir() {
            return Ok(());
        }
        let rel = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let kind = match rel.split('/').next().unwrap_or("") {
            "saves" => "Миры",
            "mods" => "Моды",
            "logs" | "crash-reports" => "Журналы",
            "screenshots" => "Снимки",
            "resourcepacks" | "shaderpacks" => "Графика",
            ".abilauncher" if rel.starts_with(".abilauncher/backups/") => "Резервные копии",
            ".abilauncher" if rel.starts_with(".abilauncher/staging/") => "Кеш загрузок",
            _ => "Остальные файлы",
        };
        *counts.entry(kind.into()).or_default() += meta.len();
        total += meta.len();
        if kind == "Кеш загрузок"
            && meta
                .modified()
                .ok()
                .and_then(|d| d.elapsed().ok())
                .is_some_and(|age| age > Duration::from_secs(30 * 86400))
        {
            recoverable += meta.len();
            clean.push(path.to_owned());
        }
        if kind == "Снимки"
            && rel.ends_with(".png")
            && rel.matches('/').count() == 1
            && meta.len() <= 10 * 1024 * 1024
        {
            shots.push(rel[12..].to_string())
        }
        Ok(())
    })?;
    shots.sort();
    shots.reverse();
    Ok((
        json!({"counts":counts,"total":total,"recoverable":recoverable,"shots":shots}),
        clean,
    ))
}

fn hash(path: &Path) -> AppResult<Vec<u8>> {
    let mut file = fs::File::open(path)?;
    let mut buf = [0; 65536];
    let mut sum = Sha256::new();
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        sum.update(&buf[..n]);
    }
    Ok(sum.finalize().to_vec())
}

fn copy_checked(src: &Path, dst: &Path) -> AppResult<u64> {
    fs::create_dir(dst)?;
    let mut total = 0;
    walk(src, true, &mut |path, meta| {
        if path == src {
            return Ok(());
        }
        let to = dst.join(path.strip_prefix(src).unwrap());
        if meta.is_dir() {
            fs::create_dir(to)?
        } else {
            let mut out = fs::File::create_new(&to)?;
            let n = std::io::copy(&mut fs::File::open(path)?, &mut out)?;
            out.sync_all()?;
            drop(out);
            if n != meta.len() || hash(path)? != hash(&to)? {
                return Err(err(
                    "Контрольная сумма не совпала. Исходная папка сохранена.",
                ));
            }
            total += n;
        }
        Ok(())
    })?;
    Ok(total)
}

fn copy_library(src: &Path, dst: &Path) -> AppResult<Value> {
    if !library::safe_path(dst)
        || !library::safe_path(&dst.canonicalize()?)
        || dst.canonicalize()?.starts_with(src.canonicalize()?)
        || fs::read_dir(dst)?.next().is_some()
    {
        return Err(err(
            "Выберите отдельную пустую папку вне текущей библиотеки",
        ));
    }
    let mut locks = vec![library::acquire(src, "library-copy", true)?];
    for dir in fs::read_dir(src.join("instances"))? {
        let d = dir?;
        if d.file_type()?.is_dir() {
            locks.push(library::acquire(
                src,
                &d.file_name().to_string_lossy(),
                false,
            )?)
        }
    }
    let mut need = 0_u64;
    for name in ["instances", "shared", "runtimes"] {
        let base = src.join(name);
        if base.try_exists()? {
            walk(&base, true, &mut |_, meta| {
                if meta.is_file() {
                    need = need.saturating_add(meta.len())
                }
                Ok(())
            })?;
        }
    }
    if crate::fsutil::free_disk_bytes(dst)
        .is_some_and(|n| n < need.saturating_add(64 * 1024 * 1024))
    {
        return Err(err(format!(
            "Недостаточно места. Библиотека занимает {} МБ, нужен запас ещё 64 МБ.",
            need / 1024 / 1024
        )));
    }
    let mut total = 0;
    for name in ["instances", "shared", "runtimes"] {
        let base = src.join(name);
        if base.try_exists()? {
            total += copy_checked(&base, &dst.join(name))?;
        }
    }
    Ok(json!(total))
}
fn mods(root: &Path) -> AppResult<BTreeMap<String, (u64, u64)>> {
    let mut result = BTreeMap::new();
    let dir = root.join("mods");
    if !dir.is_dir() || !regular(&dir.symlink_metadata()?) {
        return Ok(result);
    }
    for entry in fs::read_dir(dir)? {
        let e = entry?;
        let file = e.file_name().to_string_lossy().to_string();
        let m = e.path().symlink_metadata()?;
        if m.is_file() && regular(&m) && file.to_lowercase().ends_with(".jar") {
            let stamp = m
                .modified()?
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            result.insert(file, (m.len(), stamp));
        }
    }
    Ok(result)
}
pub async fn mark_success(root: PathBuf) -> AppResult<()> {
    let path = root.join(".abilauncher/last-success-mods.json");
    assert_real_inside(&root, &path).await?;
    write_json_atomic(&path, &mods(&root)?).await
}
pub async fn changes(root: &Path) -> AppResult<Value> {
    let path = root.join(".abilauncher/last-success-mods.json");
    assert_real_inside(root, &path).await?;
    let Some(before) = read_json_file::<BTreeMap<String, (u64, u64)>>(&path).await? else {
        return Ok(Value::Null);
    };
    let now = mods(root)?;
    let changed: Vec<_> = now
        .keys()
        .filter(|k| before.get(*k) != now.get(*k))
        .collect();
    let gone: Vec<_> = before.keys().filter(|k| !now.contains_key(*k)).collect();
    Ok(json!({"changed":changed,"gone":gone}))
}
pub async fn run(s: &LauncherService, key: &str, action: &str, data: Value) -> AppResult<Value> {
    if action == "copy" {
        if s.has_active_ops_or_games() {
            return Err(err("Закройте игру и дождитесь завершения загрузок"));
        }
        let src = s.library_root(false).await?;
        let dst = PathBuf::from(data.as_str().unwrap_or_default());
        let (_token, _op) = s.acquire_op("library-copy")?;
        return tokio::task::spawn_blocking(move || copy_library(&src, &dst))
            .await
            .map_err(|_| err("Не удалось скопировать папку"))?;
    }
    let root = s.instance_dir_for_pack(key).await?;
    let src = s.library_root(false).await?;
    if !root.is_dir() || root.canonicalize()? != src.canonicalize()?.join("instances").join(key) {
        return Err(err("Папка сборки недоступна"));
    }
    if action == "changes" {
        return changes(&root).await;
    }
    if action == "preview" {
        let (_, zip) = s.export_crash_bundle_zip(key).await?;
        let mut reader = zip::ZipArchive::new(std::io::Cursor::new(zip))
            .map_err(|_| err("Ошибка чтения архива"))?;
        let mut files = vec![];
        for i in 0..reader.len() {
            let row = reader
                .by_index(i)
                .map_err(|_| err("Ошибка чтения архива"))?;
            let name = row
                .name()
                .map_err(crate::archive::zip_name_error)?
                .into_owned();
            let size = row.size();
            let mut bytes = Vec::new();
            row.take(2 * 1024 * 1024).read_to_end(&mut bytes)?;
            let snippet = String::from_utf8_lossy(&bytes);
            files.push(json!({"name":name,"size":size,"text":snippet}))
        }
        return Ok(json!(files));
    }
    if action == "shot" {
        let name = data.as_str().unwrap_or("");
        if crate::paths::check_relative_path(name).is_some()
            || name.contains('/')
            || !name.ends_with(".png")
        {
            return Err(err("Не удалось открыть снимок"));
        }
        let path = root.join("screenshots").join(name);
        assert_real_inside(&root, &path).await?;
        let meta = path.symlink_metadata()?;
        if !meta.is_file() || !regular(&meta) || meta.len() > 10 * 1024 * 1024 {
            return Err(err("Снимок недоступен"));
        }
        let bytes = tokio::fs::read(path).await?;
        if bytes.len() < 24
            || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
            || [16, 20]
                .iter()
                .any(|&i| u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap()) > 8192)
        {
            return Err(err("Неподдерживаемое изображение"));
        }
        return Ok(json!(format!(
            "data:image/png;base64,{}",
            STANDARD.encode(bytes)
        )));
    }
    if !matches!(action, "scan" | "clean") {
        return Err(err("Неизвестная операция"));
    }
    let (_token, _op) = s.acquire_op(key)?;
    let _locks = s.lock_library(key, false).await?;
    let limit = data.as_u64().unwrap_or_default();
    let clean = action == "clean";
    let mut info = tokio::task::spawn_blocking(move || {
        let (info, paths) = scan(&root)?;
        if clean {
            if info["recoverable"].as_u64() != Some(limit) {
                return Err(err("Содержимое кеша изменилось. Повторите оценку."));
            }
            for p in paths {
                if p.canonicalize()? != root.canonicalize()?.join(p.strip_prefix(&root).unwrap()) {
                    return Err(err("Ссылка в кеше"));
                }
                fs::remove_file(p)?;
            }
            return Ok(scan(&root)?.0);
        }
        Ok(info)
    })
    .await
    .map_err(|_| err("Ошибка проверки хранилища"))??;
    let mut used = HashSet::new();
    let mut known = true;
    for entry in fs::read_dir(src.join("instances"))? {
        let e = entry?;
        if !e.file_type()?.is_dir() {
            continue;
        }
        if let Some(manifest) = read_local_manifest(&e.path()).await {
            used.insert(crate::java_manager::required_java_major(
                &manifest.minecraft,
                manifest.java.map(|j| j.major),
                None,
            ));
        } else {
            known = false;
        }
    }
    info["available"] = json!(crate::fsutil::free_disk_bytes(&src));
    info["java"] = if known { json!(used) } else { Value::Null };
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn verify_copy_and_protect_existing() {
        let parent = std::env::temp_dir().join(format!(
            "abi-vault-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        let src = parent.join("миры");
        let dst = parent.join("copy");
        fs::create_dir_all(src.join("saves")).unwrap();
        fs::write(src.join("saves/file"), b"abc").unwrap();
        assert_eq!(copy_checked(&src, &dst).unwrap(), 3);
        assert!(copy_checked(&src, &dst).is_err());
        assert_eq!(scan(&dst).unwrap().0["counts"]["Миры"], 3);
        assert_eq!(fs::read(dst.join("saves/file")).unwrap(), b"abc");
        fs::remove_dir_all(parent).unwrap();
    }
}
