//! All inputs are staged on the same volume. The journal is made durable
//! before the first replacement. A new writer repairs an interrupted restore.
use crate::error::{AppResult, CancelToken, ErrorCode, LauncherError};
use crate::fsutil::{
    assert_free_space, assert_real_inside, ensure_dir, rename_with_retry, safe_join,
    write_json_atomic,
};
use crate::http::{hash_file, ChecksumAlgo};
use crate::paths::{check_relative_path, LAUNCHER_META_DIR};
use serde::{Deserialize, Serialize};
use std::path::Path;
use tokio::fs;

#[derive(Serialize, Deserialize)]
struct Journal {
    safety: String,
    files: Vec<Entry>,
}
#[derive(Serialize, Deserialize)]
struct Entry {
    path: String,
    before: Option<String>,
    after: String,
}

fn invalid() -> LauncherError {
    LauncherError::new(ErrorCode::Filesystem,"Восстановление приостановлено",
        "Файлы изменились или недоступны. Сохранены журнал и страховочная копия. Проверьте папку сборки и свободное место.")
}

async fn digest(path: &Path) -> AppResult<Option<String>> {
    match fs::symlink_metadata(path).await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
        Ok(meta) if meta.is_file() => Ok(Some(
            hash_file(path, ChecksumAlgo::Sha256, &CancelToken::new()).await?,
        )),
        _ => Err(invalid()),
    }
}

async fn checked_copy(root: &Path, src: &Path, dst: &Path) -> AppResult<String> {
    assert_real_inside(root, dst).await?;
    if let Some(parent) = dst.parent() {
        ensure_dir(parent).await?;
    }
    let expected = digest(src).await?.ok_or_else(invalid)?;
    let mut input = fs::File::open(src).await?;
    let mut out = fs::File::create_new(dst).await?;
    tokio::io::copy(&mut input, &mut out).await?;
    out.sync_all().await?;
    drop(out);
    if digest(dst).await?.as_ref() != Some(&expected) {
        return Err(invalid());
    }
    Ok(expected)
}

async fn finish(work: &Path) -> AppResult<()> {
    fs::remove_file(work.join("journal.json")).await?;
    let _ = fs::remove_dir_all(work).await;
    Ok(())
}

pub async fn recover(root: &Path) -> AppResult<()> {
    let work = root.join(LAUNCHER_META_DIR).join("restore-pending");
    let path = work.join("journal.json");
    if !fs::try_exists(&path).await? {
        return Ok(());
    }
    assert_real_inside(root, &path).await?;
    let journal: Journal =
        serde_json::from_slice(&fs::read(&path).await?).map_err(|_| invalid())?;
    if !journal.safety.starts_with("pre-restore-")
        || journal.safety.contains('/')
        || check_relative_path(&journal.safety).is_some()
    {
        return Err(invalid());
    }
    let safety = root
        .join(LAUNCHER_META_DIR)
        .join("backups")
        .join(&journal.safety);
    for (index, entry) in journal.files.iter().enumerate().rev() {
        let target = safe_join(root, &entry.path)?;
        assert_real_inside(root, &target).await?;
        // The stage file disappears only when the rename succeeded.
        if fs::try_exists(work.join(index.to_string())).await? {
            continue;
        }
        let actual = digest(&target).await?;
        if actual == entry.before {
            continue;
        }
        if actual.as_ref() != Some(&entry.after) {
            return Err(invalid());
        }
        if let Some(expected) = &entry.before {
            let source = safe_join(&safety, &entry.path)?;
            assert_real_inside(root, &source).await?;
            let rollback = work.join(format!("rollback-{index}"));
            if fs::try_exists(&rollback).await? {
                fs::remove_file(&rollback).await?;
            }
            if checked_copy(root, &source, &rollback).await? != *expected {
                return Err(invalid());
            }
            rename_with_retry(&rollback, &target).await?;
        } else {
            fs::remove_file(&target).await?;
        }
    }
    finish(&work).await
}

#[cfg(test)]
tokio::task_local! { static FAIL_AT: usize; }

pub async fn restore(
    root: &Path,
    backup: &Path,
    files: &[String],
    cancel: &CancelToken,
) -> AppResult<Option<String>> {
    let meta = root.join(LAUNCHER_META_DIR);
    let work = meta.join("restore-pending");
    assert_real_inside(root, &work.join("journal.json")).await?;
    recover(root).await?;
    if fs::try_exists(&work).await? {
        // No journal means a previous staging attempt never touched live files.
        // Preserve incomplete input for diagnostics instead of deleting it.
        fs::rename(
            &work,
            meta.join(format!(
                "incomplete-{}",
                chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
            )),
        )
        .await?;
    }
    let mut required = 0u64;
    let mut largest = 0u64;
    for rel in files {
        cancel.check()?;
        let src = safe_join(backup, rel)?;
        let dst = safe_join(root, rel)?;
        assert_real_inside(root, &src).await?;
        assert_real_inside(root, &dst).await?;
        required = required.saturating_add(fs::metadata(&src).await?.len());
        if fs::try_exists(&dst).await? {
            let n = fs::metadata(&dst).await?.len();
            largest = largest.max(n);
            required = required.saturating_add(n);
        }
    }
    assert_free_space(root, required.saturating_add(largest)).await?;
    fs::create_dir(&work).await?;
    let name = format!(
        "pre-restore-{}-{}",
        chrono::Utc::now().format("%Y%m%d-%H%M%S-%f"),
        std::process::id()
    );
    let safety = meta.join("backups").join(&name);
    let mut journal = Journal {
        safety: name.clone(),
        files: vec![],
    };
    let mut created = false;
    let staged: AppResult<()> = async {
        for (index, rel) in files.iter().enumerate() {
            cancel.check()?;
            let dst = safe_join(root, rel)?;
            let before = if fs::try_exists(&dst).await? {
                if !created {
                    fs::create_dir(&safety).await?;
                    created = true;
                }
                Some(checked_copy(root, &dst, &safe_join(&safety, rel)?).await?)
            } else {
                None
            };
            let after = checked_copy(
                root,
                &safe_join(backup, rel)?,
                &work.join(index.to_string()),
            )
            .await?;
            journal.files.push(Entry {
                path: rel.clone(),
                before,
                after,
            });
        }
        cancel.check()?;
        write_json_atomic(&work.join("journal.json"), &journal).await
    }
    .await;
    if let Err(err) = staged {
        let _ = fs::remove_dir_all(&work).await;
        return Err(err);
    }
    let commit: AppResult<()> = async {
        for (index, entry) in journal.files.iter().enumerate() {
            cancel.check()?;
            #[cfg(test)]
            if FAIL_AT.try_with(|i| *i == index).unwrap_or(false) {
                return Err(invalid());
            }
            let dst = safe_join(root, &entry.path)?;
            assert_real_inside(root, &dst).await?;
            if digest(&dst).await? != entry.before {
                return Err(invalid());
            }
            if let Some(parent) = dst.parent() {
                ensure_dir(parent).await?;
            }
            rename_with_retry(&work.join(index.to_string()), &dst).await?;
        }
        finish(&work).await
    }
    .await;
    if let Err(err) = commit {
        recover(root).await?;
        return Err(err);
    }
    Ok(created.then_some(name))
}

#[cfg(test)]
#[tokio::test]
async fn rollback_on_mid_commit_failure_and_unique_snapshots() {
    let root = std::env::temp_dir().join(format!(
        "plus-restore-{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    let backup = root.join(".abilauncher/backups/sample");
    fs::create_dir_all(&backup).await.unwrap();
    let files = vec![
        "created.txt".to_string(),
        "existing.txt".into(),
        "third.txt".into(),
    ];
    for name in &files {
        fs::write(backup.join(name), b"new").await.unwrap();
    }
    fs::write(root.join("existing.txt"), b"original")
        .await
        .unwrap();
    let cancel = CancelToken::new();
    for fail in [1, 2] {
        let result = FAIL_AT
            .scope(fail, restore(&root, &backup, &files, &cancel))
            .await;
        assert!(result.is_err());
        assert!(!root.join("created.txt").exists());
        assert_eq!(
            fs::read(root.join("existing.txt")).await.unwrap(),
            b"original"
        );
        assert!(!root.join("third.txt").exists());
        assert!(!root.join(".abilauncher/restore-pending").exists());
    }
    let a = restore(&root, &backup, &files, &cancel)
        .await
        .unwrap()
        .unwrap();
    let b = restore(&root, &backup, &files, &cancel)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(a, b);
    assert_eq!(
        fs::read(backup.parent().unwrap().join(a).join("existing.txt"))
            .await
            .unwrap(),
        b"original"
    );
    fs::remove_dir_all(root).await.unwrap();
}
