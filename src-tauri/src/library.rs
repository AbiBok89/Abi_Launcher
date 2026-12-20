//! Cross-process coordination for the shared game directory. Lock files stay
//! in place: removing a locked file would let a second process lock a new inode.
use crate::error::{AppResult, ErrorCode, LauncherError};
use crate::paths::check_relative_path;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::path::{Component, Path, PathBuf};

fn unavailable(root: &Path) -> LauncherError {
    LauncherError::new(
        ErrorCode::Filesystem,
        "Папка игр недоступна",
        format!("Проверьте диск и права доступа к «{}». Подключите диск или выберите другую папку в настройках.", root.display()),
    )
}

pub fn safe_path(path: &Path) -> bool {
    path.is_absolute()
        && path.parent().is_some()
        && !path.components().any(|c| {
            matches!(c, Component::ParentDir) || c.as_os_str().eq_ignore_ascii_case("ForUSB")
        })
}

/// A missing stable profile is normal on first use. Malformed settings or a
/// disconnected custom drive must never be treated as a fresh installation.
pub fn configured_root(profile: &Path) -> AppResult<(PathBuf, bool)> {
    #[derive(serde::Deserialize)]
    struct GamePath {
        #[serde(rename = "installDir")]
        path: String,
    }
    let stable = profile;
    let source = stable.join("settings.json");
    let bytes = match fs::read(&source) {
        Ok(data) => data,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok((stable.join("gamedata"), true))
        }
        Err(_) => return Err(unavailable(&source)),
    };
    let root = serde_json::from_slice::<GamePath>(&bytes).ok()
        .map(|config| PathBuf::from(config.path.trim()))
        .filter(|root| safe_path(root))
        .ok_or_else(|| LauncherError::new(ErrorCode::Filesystem, "Проверьте настройки AbiLauncher",
            "Не удалось прочитать путь к играм. Проверьте installDir в файле settings.json."))?;
    let is_default = root == profile.join("gamedata");
    Ok((root, is_default))
}

pub fn check_root(profile: &Path, expected: &Path, writing: bool) -> AppResult<PathBuf> {
    let (root, first_use) = configured_root(profile)?;
    if root != expected {
        return Err(LauncherError::new(
            ErrorCode::Filesystem,
            "Папка игр изменилась",
            format!(
                "В настройках указана папка «{}». Перезапустите AbiLauncher.",
                root.display()
            ),
        ));
    }
    if first_use && !root.try_exists()? {
        if !writing {
            return Ok(root);
        }
        fs::create_dir_all(&root)?;
    }
    let real = fs::canonicalize(&root).map_err(|_| unavailable(&root))?;
    if !safe_path(&real) || fs::read_dir(&root).is_err() {
        return Err(unavailable(&root));
    }
    Ok(root)
}

fn lock_file(dir: &Path, name: &str, message: &str) -> AppResult<File> {
    let path = dir.join(name);
    if path.is_symlink() {
        return Err(unavailable(dir));
    }
    let file = File::options()
        .write(true)
        .read(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    file.try_lock().map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => LauncherError::new(ErrorCode::Busy, message,
            "Дождитесь завершения операции или закройте игру в другом окне AbiLauncher и повторите попытку."),
        std::fs::TryLockError::Error(err) => LauncherError::from(err),
    })?;
    Ok(file)
}

pub fn acquire(root: &Path, key: &str, runtime: bool) -> AppResult<(File, Option<File>)> {
    if check_relative_path(key).is_some() || key.contains('/') {
        return Err(LauncherError::new(
            ErrorCode::ManifestInvalid,
            "Некорректный идентификатор сборки",
            key,
        ));
    }
    let dir = root.join(".abilauncher-plus-locks");
    match fs::create_dir(&dir) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            return Err(unavailable(root))
        }
        Err(e) => return Err(e.into()),
    }
    let canonical = fs::canonicalize(root)?;
    if fs::canonicalize(&dir)? != canonical.join(".abilauncher-plus-locks") {
        return Err(unavailable(&dir));
    }
    for part in [
        root.join("instances"),
        root.join("instances").join(key),
        root.join("shared"),
        root.join("runtimes"),
    ] {
        if part.try_exists()? && !fs::canonicalize(&part)?.starts_with(&canonical) {
            return Err(unavailable(&part));
        }
    }
    let name = format!("{:x}.lock", Sha256::digest(crate::paths::path_key(key).as_bytes()));
    let pack = lock_file(&dir, &name, "Сборка занята в другом окне AbiLauncher")?;
    let shared = if runtime {
        Some(lock_file(
            &dir,
            "runtime.lock",
            "AbiLauncher уже подготавливает Java или файлы Minecraft",
        )?)
    } else {
        None
    };
    Ok((pack, shared))
}
