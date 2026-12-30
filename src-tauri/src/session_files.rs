use crate::{crash_bundle::redact_bundle_text, log::AppLogger, types::CrashFileReportView};
use std::{collections::HashSet, ffi::OsString, path::Path, time::SystemTime};
use tokio::fs;

pub struct SessionFiles {
    existing: Option<HashSet<OsString>>,
    start: SystemTime,
}

async fn names(dir: &Path) -> Option<HashSet<OsString>> {
    let mut list = HashSet::new();
    let mut entries = match fs::read_dir(dir).await {
        Ok(rd) => rd,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(list),
        Err(_) => return None,
    };
    while let Some(entry) = entries.next_entry().await.ok()? {
        list.insert(entry.file_name());
    }
    Some(list)
}

impl SessionFiles {
    pub async fn begin(root: &Path) -> Self {
        let existing = names(&root.join("crash-reports")).await;
        Self {
            existing,
            start: SystemTime::now(),
        }
    }

    pub async fn report(
        &self,
        root: &Path,
        end: SystemTime,
        log: &AppLogger,
    ) -> Option<CrashFileReportView> {
        let existing = self.existing.as_ref()?;
        let dir = root.join("crash-reports");
        if !fs::symlink_metadata(&dir).await.ok()?.is_dir() {
            return None;
        }
        let mut rd = fs::read_dir(&dir).await.ok()?;
        let mut best = None;
        while let Some(entry) = rd.next_entry().await.ok()? {
            let name = entry.file_name();
            if existing.contains(&name) {
                continue;
            }
            let Some(name) = name.to_str() else { continue };
            if !name.starts_with("crash-")
                || !name.ends_with(".txt")
                || name.ends_with("-server.txt")
            {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(entry.path()).await else {
                continue;
            };
            if !meta.is_file() || meta.len() == 0 {
                continue;
            }
            let Ok(modified) = meta.modified() else {
                continue;
            };
            let created = meta.created().unwrap_or(modified);
            if created < self.start || created > end || modified < self.start || modified > end {
                continue;
            }
            best = best.max(Some((created, modified, name.to_owned())));
        }
        let (_, modified, file_name) = best?;
        let (bytes, cut) =
            crate::fsutil::read_window(&dir.join(&file_name), 256 * 1024, false).await?;
        let mut content = redact_bundle_text(log, &String::from_utf8_lossy(&bytes));
        if cut {
            content.push_str("\n… (отчёт сокращён до 256 КБ)");
        }
        Some(CrashFileReportView {
            file_name,
            modified_at: chrono::DateTime::<chrono::Utc>::from(modified).to_rfc3339(),
            content,
        })
    }

    pub async fn fatal_log(
        &self,
        root: &Path,
        pid: u32,
        end: SystemTime,
        log: &AppLogger,
    ) -> Option<(String, String)> {
        let name = format!("hs_err_pid{pid}.log");
        let path = root.join(&name);
        let meta = fs::symlink_metadata(&path).await.ok()?;
        let modified = meta.modified().ok()?;
        let created = meta.created().unwrap_or(modified);
        if !meta.is_file()
            || created < self.start
            || created > end
            || modified < self.start
            || modified > end
        {
            return None;
        }
        let (bytes, cut) = crate::fsutil::read_window(&path, 256 * 1024, true).await?;
        let prefix = if cut {
            "… (последние 256 КБ)\n"
        } else {
            ""
        };
        Some((
            name,
            format!(
                "{prefix}{}",
                redact_bundle_text(log, &String::from_utf8_lossy(&bytes))
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn only_new_client_reports_in_the_session_window() {
        let root = std::env::temp_dir().join(format!("abi-session-{}", std::process::id()));
        let dir = root.join("crash-reports");
        fs::create_dir_all(&dir).await.unwrap();
        let log = AppLogger::new();
        let old = dir.join("crash-old.txt");
        fs::write(&old, "old").await.unwrap();
        let s = SessionFiles::begin(&root).await;
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        fs::write(&old, "modified").await.unwrap();
        fs::write(dir.join("notes.txt"), "wrong").await.unwrap();
        fs::write(dir.join("crash-a-server.txt"), "wrong")
            .await
            .unwrap();
        assert!(s.report(&root, SystemTime::now(), &log).await.is_none());
        let target = dir.join("crash-b-client.txt");
        fs::write(&target, "fresh").await.unwrap();
        let end = SystemTime::now();
        tokio::time::sleep(std::time::Duration::from_millis(40)).await;
        fs::write(dir.join("crash-later.txt"), "next launch")
            .await
            .unwrap();
        let report = s.report(&root, end, &log).await.unwrap();
        assert_eq!(report.content, "fresh");
        let next = SessionFiles::begin(&root).await;
        assert!(next.report(&root, SystemTime::now(), &log).await.is_none());
        fs::remove_dir_all(root).await.unwrap();
    }
}
