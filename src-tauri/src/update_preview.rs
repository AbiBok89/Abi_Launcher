use crate::error::{AppResult, CancelToken, ErrorCode, LauncherError};
use crate::fsutil::{assert_real_inside, safe_join};
use crate::pack_updater::read_pack_state;
use crate::types::{ManifestFile, ManifestJson};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Mutex, OnceLock,
};
use tokio::sync::oneshot;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub id: u32,
    pub name: String,
    pub from: String,
    pub to: String,
    pub created_at: Option<String>,
    pub download: u64,
    pub required: u64,
    pub added: Vec<String>,
    pub replaced: Vec<String>,
    pub removed: Vec<String>,
    pub backups: Vec<String>,
    pub kept: Vec<String>,
    pub required_configs: Vec<String>,
    pub extra_mods: usize,
}

type Emitter = Box<dyn Fn(Option<Preview>) -> bool + Send + Sync>;

// One runtime writer per library. Each response is bound to a single preview.
#[derive(Default)]
pub struct Gate {
    emit: OnceLock<Emitter>,
    next: AtomicU32,
    pending: Mutex<Option<(u32, oneshot::Sender<bool>)>>,
}

impl Gate {
    pub fn connect(&self, f: impl Fn(Option<Preview>) -> bool + Send + Sync + 'static) {
        let _ = self.emit.set(Box::new(f));
    }

    pub fn respond(&self, id: u32, approved: bool) -> bool {
        let mut slot = self.pending.lock().unwrap();
        if slot.as_ref().is_some_and(|(current, _)| *current == id) {
            return slot.take().unwrap().1.send(approved).is_ok();
        }
        false
    }

    pub async fn ask(&self, mut preview: Preview, cancel: &CancelToken) -> AppResult<()> {
        cancel.check()?;
        let emit = self.emit.get().ok_or_else(LauncherError::cancelled)?;
        let (tx, rx) = oneshot::channel();
        let id = self.next.fetch_add(1, Ordering::Relaxed) + 1;
        preview.id = id;
        {
            let mut slot = self.pending.lock().unwrap();
            if slot.is_some() {
                return Err(LauncherError::new(
                    ErrorCode::Busy,
                    "Ожидается решение",
                    "Сначала закройте окно обновления.",
                ));
            }
            *slot = Some((id, tx));
        }
        struct Pending<'a>(&'a Gate, u32, &'a Emitter);
        impl Drop for Pending<'_> {
            fn drop(&mut self) {
                self.0.respond(self.1, false);
                (self.2)(None);
            }
        }
        let _pending = Pending(self, id, emit);
        let approved = if emit(Some(preview)) {
            tokio::select! {
                result=rx => result.unwrap_or(false),
                _=cancel.cancelled()=>false,
                _=tokio::time::sleep(std::time::Duration::from_secs(600))=>false,
            }
        } else {
            false
        };
        cancel.check()?;
        if approved {
            Ok(())
        } else {
            Err(LauncherError::cancelled())
        }
    }
}

pub struct Request<'a> {
    pub gate: &'a Gate,
    pub name: &'a str,
    pub profile: &'a Path,
    pub root: &'a Path,
}

// The manifest and selected plan stay in memory while the dialog is open.
// Recheck the installed version and affected local paths before committing.
pub struct Snapshot {
    version: String,
    targets: Vec<(PathBuf, Option<(u64, std::time::SystemTime)>)>,
}

async fn stamp(path: &Path) -> AppResult<Option<(u64, std::time::SystemTime)>> {
    match tokio::fs::symlink_metadata(path).await {
        Ok(meta) if meta.is_file() => Ok(Some((meta.len(), meta.modified()?))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
        _ => Err(changed()),
    }
}
fn changed() -> LauncherError {
    LauncherError::new(
        ErrorCode::Filesystem,
        "Сборка изменилась",
        "Файлы изменились после проверки. Повторите проверку и просмотрите новый список.",
    )
}
impl Snapshot {
    pub async fn verify(&self, instance: &Path) -> AppResult<()> {
        if read_pack_state(instance)
            .await
            .is_none_or(|s| s.version != self.version)
        {
            return Err(changed());
        }
        for (path, before) in &self.targets {
            if stamp(path).await? != *before {
                return Err(changed());
            }
        }
        Ok(())
    }
}

pub struct Changes<'a> {
    pub instance: &'a Path,
    pub manifest: &'a ManifestJson,
    pub files: &'a [ManifestFile],
    pub removed: &'a [String],
    pub backups: &'a [String],
    pub kept: Vec<String>,
    pub download: u64,
    pub required: u64,
}
impl Request<'_> {
    pub async fn confirm(
        &self,
        changes: Changes<'_>,
        cancel: &CancelToken,
    ) -> AppResult<Option<Snapshot>> {
        let Some(state) = read_pack_state(changes.instance).await else {
            return Ok(None);
        };
        let mut preview = Preview {
            id: 0,
            name: self.name.to_owned(),
            from: state.version.clone(),
            to: changes.manifest.version.clone(),
            created_at: changes.manifest.created_at.clone(),
            download: changes.download,
            required: changes.required,
            added: vec![],
            replaced: vec![],
            removed: changes.removed.to_vec(),
            backups: changes.backups.to_vec(),
            kept: changes.kept,
            required_configs: changes.files.iter().filter(|f| f.required && (f.path.starts_with("config/") || f.path.starts_with("defaultconfigs/"))).map(|f|f.path.clone()).collect(),
            extra_mods: 0,
        };
        let mods = changes.instance.join("mods");
        if mods.is_dir() {
            assert_real_inside(changes.instance, &mods.join("file")).await?;
            let managed: std::collections::HashSet<_> = state.managed.keys().map(|k|k.to_ascii_lowercase()).collect();
            let mut list=tokio::fs::read_dir(mods).await?;
            while let Some(entry)=list.next_entry().await? {
                let key=format!("mods/{}",entry.file_name().to_string_lossy()).to_ascii_lowercase();
                if key.ends_with(".jar") && !managed.contains(&key) {preview.extra_mods+=1;}
            }
        }
        let mut snapshot = Snapshot {
            version: state.version,
            targets: Vec::new(),
        };
        for (name, remove) in changes
            .files
            .iter()
            .map(|f| (&f.path, false))
            .chain(changes.removed.iter().map(|p| (p, true)))
        {
            cancel.check()?;
            let path = safe_join(changes.instance, name)?;
            assert_real_inside(changes.instance, &path).await?;
            let before = stamp(&path).await?;
            if !remove {
                if before.is_some() {
                    preview.replaced.push(name.clone());
                } else {
                    preview.added.push(name.clone());
                }
            }
            snapshot.targets.push((path, before));
        }
        for list in [
            &mut preview.added,
            &mut preview.replaced,
            &mut preview.removed,
            &mut preview.backups,
            &mut preview.kept,
        ] {
            list.sort();
        }
        self.gate.ask(preview, cancel).await?;
        crate::library::check_root(self.profile, self.root, true)?;
        snapshot.verify(changes.instance).await?;
        Ok(Some(snapshot))
    }
}
