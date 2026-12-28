use crate::error::{AppResult, CancelToken, ErrorCode, LauncherError};
use crate::fsutil::{assert_free_space, assert_real_inside, ensure_dir, safe_join};
use crate::paths::LAUNCHER_META_DIR;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

const ISOLATED: &str = "safe-mode-mods";
fn error(msg: &str) -> LauncherError {
    LauncherError::new(ErrorCode::Filesystem, "Не удалось подготовить сборку", msg)
}
fn plain_dir(p: &Path) -> AppResult<bool> {
    let m = match fs::symlink_metadata(p) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return Err(error("Папка является точкой перенаправления."));
        }
    }
    if !m.is_dir() {
        return Err(error("Ожидалась обычная папка без ссылок."));
    }
    Ok(true)
}
fn move_unique(from: &Path, to: &Path) -> AppResult<()> {
    match fs::symlink_metadata(to) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        _ => {
            return Err(error(
                "Файл с таким именем уже существует. Проверьте папку mods.",
            ))
        }
    }
    fs::rename(from, to)?;
    Ok(())
}
pub struct SafeMods(Vec<(PathBuf, PathBuf)>);
impl Drop for SafeMods {
    fn drop(&mut self) {
        for (off, on) in self.0.iter().rev() {
            if on.parent().is_some_and(|p| plain_dir(p).unwrap_or(false))
                && off.parent().is_some_and(|p| plain_dir(p).unwrap_or(false))
                && fs::symlink_metadata(off).is_ok_and(|m| m.is_file())
            {
                let _ = move_unique(off, on);
            }
        }
    }
}
pub fn recover(root: &Path) -> AppResult<()> {
    let dir = root.join("mods");
    let meta = root.join(LAUNCHER_META_DIR);
    let isolated = meta.join(ISOLATED);
    if !plain_dir(&meta)? || !plain_dir(&isolated)? {
        return Ok(());
    }
    if !plain_dir(&dir)? {
        fs::create_dir(&dir)?
    }
    for item in fs::read_dir(&isolated)? {
        let item = item?;
        let name = item.file_name();
        if !name
            .to_string_lossy()
            .to_ascii_lowercase()
            .ends_with(".jar")
            || !item.file_type()?.is_file()
        {
            return Err(error("Проверьте содержимое временной папки модов."));
        }
        move_unique(&item.path(), &dir.join(name))?;
    }
    fs::remove_dir(&isolated)?;
    Ok(())
}
pub fn disable(root: &Path, managed: &HashSet<String>) -> AppResult<SafeMods> {
    let mut guard = SafeMods(vec![]);
    let dir = root.join("mods");
    if !plain_dir(&dir)? {
        return Ok(guard);
    }
    let meta = root.join(LAUNCHER_META_DIR);
    if !plain_dir(&meta)? {
        fs::create_dir(&meta)?
    }
    let isolated = meta.join(ISOLATED);
    if !plain_dir(&isolated)? {
        fs::create_dir(&isolated)?
    }
    for item in fs::read_dir(&dir)? {
        let item = item?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| error("Некорректное имя мода"))?;
        let key = format!("mods/{name}").to_ascii_lowercase();
        if !key.ends_with(".jar") || managed.contains(&key) {
            continue;
        }
        if !item.file_type()?.is_file() {
            return Err(error("Обнаружена ссылка вместо мода."));
        }
        let off = isolated.join(name);
        move_unique(&item.path(), &off)?;
        guard.0.push((off, item.path()));
    }
    Ok(guard)
}

pub async fn snapshot(root: &Path, cancel: &CancelToken) -> AppResult<()> {
    let mut pending = vec![
        root.join("config"),
        root.join("saves"),
        root.join("options.txt"),
        root.join("servers.dat"),
    ];
    let mut files = Vec::new();
    let mut required = 0u64;
    while let Some(p) = pending.pop() {
        cancel.check()?;
        let m = match tokio::fs::symlink_metadata(&p).await {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && p.parent() == Some(root) => {
                continue
            }
            Err(e) => return Err(e.into()),
        };
        if m.is_symlink() {
            return Err(error("В папке копирования обнаружена ссылка."));
        }
        if m.is_dir() {
            plain_dir(&p)?;
            let mut rd = tokio::fs::read_dir(&p).await?;
            while let Some(entry) = rd.next_entry().await? {
                pending.push(entry.path())
            }
        } else if m.is_file() {
            if p.file_name().is_some_and(|n| n == "session.lock") {
                continue;
            }
            let rel = p
                .strip_prefix(root)
                .unwrap()
                .to_str()
                .ok_or_else(|| error("Недопустимое имя файла"))?
                .replace('\\', "/");
            safe_join(root, &rel)?;
            required = required.saturating_add(m.len());
            files.push((rel, m.len()));
        }
    }
    if files.is_empty() {
        return Err(error("Нет настроек или миров для копирования."));
    }
    assert_free_space(root, required).await?;
    let meta = root.join(LAUNCHER_META_DIR);
    let backups = meta.join("backups");
    assert_real_inside(root, &backups.join("check")).await?;
    ensure_dir(&backups).await?;
    let id = chrono::Utc::now().format("%Y%m%d-%H%M%S-%f").to_string();
    let temp = meta.join(format!("snapshot-{id}"));
    tokio::fs::create_dir(&temp).await?;
    let result: AppResult<()> = async {
        for (rel, size) in files {
            cancel.check()?;
            let src = safe_join(root, &rel)?;
            assert_real_inside(root, &src).await?;
            let dst = safe_join(&temp, &rel)?;
            ensure_dir(dst.parent().unwrap()).await?;
            if !tokio::fs::symlink_metadata(&src).await?.is_file()
                || tokio::fs::copy(src, dst).await? != size
            {
                return Err(error("Файл изменился во время копирования."));
            }
        }
        tokio::fs::rename(&temp, backups.join(format!("manual-{id}"))).await?;
        Ok(())
    }
    .await;
    if result.is_err() {
        let _ = tokio::fs::remove_dir_all(&temp).await;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "abi recovery миры-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir_all(dir.join("mods")).unwrap();
        dir
    }
    #[test]
    fn only_extra_mods_are_hidden_and_collisions_preserve_both() {
        let dir = fixture();
        for f in ["core.jar", "extra.jar", "other.jar.disabled"] {
            fs::write(dir.join("mods").join(f), b"old").unwrap()
        }
        let managed = HashSet::from(["mods/core.jar".into()]);
        let guard = disable(&dir, &managed).unwrap();
        assert!(
            dir.join("mods/core.jar").is_file() && dir.join("mods/other.jar.disabled").is_file()
        );
        assert!(!dir.join("mods/extra.jar").exists());
        drop(guard);
        assert!(dir.join("mods/extra.jar").is_file());
        let guard = disable(&dir, &managed).unwrap();
        fs::write(dir.join("mods/extra.jar"), b"new").unwrap();
        drop(guard);
        assert!(recover(&dir).is_err());
        assert_eq!(fs::read(dir.join("mods/extra.jar")).unwrap(), b"new");
        fs::remove_file(dir.join("mods/extra.jar")).unwrap();
        recover(&dir).unwrap();
        assert_eq!(fs::read(dir.join("mods/extra.jar")).unwrap(), b"old");
        fs::remove_dir_all(dir).unwrap()
    }
    #[tokio::test]
    async fn manual_copy_restores_world_and_options() {
        let dir = fixture();
        fs::create_dir_all(dir.join("saves/Мой мир")).unwrap();
        let paths = vec![
            "saves/Мой мир/level.dat".to_owned(),
            "options.txt".to_owned(),
        ];
        for p in &paths {
            fs::write(dir.join(p), b"initial").unwrap()
        }
        fs::write(dir.join("saves/Мой мир/session.lock"), b"locked").unwrap();
        let cancel = CancelToken::new();
        snapshot(&dir, &cancel).await.unwrap();
        let backup = fs::read_dir(dir.join(".abilauncher/backups"))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        assert!(!backup.join("saves/Мой мир/session.lock").exists());
        for p in &paths {
            fs::write(dir.join(p), b"changed").unwrap()
        }
        crate::restore::restore(&dir, &backup, &paths, &cancel)
            .await
            .unwrap();
        for p in paths {
            assert_eq!(fs::read(dir.join(p)).unwrap(), b"initial")
        }
        fs::remove_dir_all(dir).unwrap()
    }
}
