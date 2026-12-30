use crate::error::AppResult;
use std::path::{Path, PathBuf};

pub async fn directory(root: &Path) -> AppResult<PathBuf> {
    let dir = root.join("hang-reports");
    crate::fsutil::assert_real_inside(root, &dir.join("entry")).await?;
    crate::fsutil::ensure_dir(&dir).await?;
    Ok(dir)
}

#[cfg(any(windows, test))]
#[derive(Default)]
struct Detector {
    missed: u8,
    responsive: u8,
    armed: bool,
}

#[cfg(any(windows, test))]
impl Detector {
    // None means no visible game window. Only rearm after sustained recovery.
    fn sample(&mut self, hung: Option<bool>) -> bool {
        if hung != Some(true) {
            self.missed = 0;
        }
        if hung == Some(false) {
            self.responsive = self.responsive.saturating_add(1);
            if self.responsive >= 3 {
                self.armed = true;
            }
        } else {
            self.responsive = 0;
        }
        if self.armed && hung == Some(true) {
            self.missed += 1;
            if self.missed >= 7 {
                *self = Self::default();
                return true;
            }
        }
        false
    }
}

#[cfg(windows)]
fn window_hung(pid: u32) -> Option<bool> {
    use windows_sys::Win32::{
        Foundation::{BOOL, HWND, LPARAM},
        UI::WindowsAndMessaging::*,
    };
    struct Probe {
        pid: u32,
        result: Option<bool>,
    }
    unsafe extern "system" fn inspect(window: HWND, data: LPARAM) -> BOOL {
        // EnumWindows calls synchronously, with the pointer supplied below.
        unsafe {
            let probe = &mut *(data as *mut Probe);
            let mut owner = 0;
            GetWindowThreadProcessId(window, &mut owner);
            if owner == probe.pid
                && IsWindowVisible(window) != 0
                && GetWindow(window, GW_OWNER).is_null()
            {
                let hung = IsHungAppWindow(window) != 0;
                probe.result = Some(hung);
                if hung {
                    return 0;
                }
            }
        }
        1
    }
    let mut probe = Probe { pid, result: None };
    unsafe {
        EnumWindows(Some(inspect), &mut probe as *mut Probe as LPARAM);
    }
    probe.result
}

#[cfg(any(windows, test))]
async fn save(root: &Path, bytes: &[u8]) -> AppResult<()> {
    use tokio::{fs, io::AsyncWriteExt};
    let dir = directory(root).await?;
    let name = format!("auto-{}.zip", chrono::Utc::now().format("%Y%m%d%H%M%S%9f"));
    let path = dir.join(name);
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .await?;
    if let Err(e) = async {
        file.write_all(bytes).await?;
        file.flush().await
    }
    .await
    {
        drop(file);
        let _ = fs::remove_file(path).await;
        return Err(e.into());
    }
    drop(file);
    // Rotate only our timestamped files, never manual exports.
    let mut archives = Vec::new();
    let mut entries = fs::read_dir(dir).await?;
    while let Some(entry) = entries.next_entry().await? {
        let name = entry.file_name();
        let Some(stamp) = name
            .to_str()
            .and_then(|n| n.strip_prefix("auto-"))
            .and_then(|n| n.strip_suffix(".zip"))
        else {
            continue;
        };
        if stamp.len() == 23
            && stamp.bytes().all(|c| c.is_ascii_digit())
            && entry.file_type().await?.is_file()
        {
            archives.push(entry.path());
        }
    }
    archives.sort_unstable();
    for old in archives.into_iter().rev().skip(5) {
        let _ = fs::remove_file(old).await;
    }
    Ok(())
}

#[cfg(windows)]
pub async fn watch(
    service: crate::launcher_service::LauncherService,
    key: String,
    jvm: std::sync::Arc<crate::live_jvm::LiveJvm>,
    owner: String,
) {
    use tokio::time::{sleep, Duration};
    let mut detector = Detector::default();
    let mut attempts = 0;
    while attempts < 3 {
        sleep(Duration::from_secs(5)).await;
        let Some(pid) = jvm.active_pid() else { return };
        let status = tokio::task::spawn_blocking(move || window_hung(pid))
            .await
            .unwrap_or_default();
        if !detector.sample(status) {
            continue;
        }
        attempts += 1;
        service.log().info(
            "hang",
            "Окно Minecraft не отвечает. Снимаем дамп потоков Java.",
        );
        let consent = crate::hang_share::permitted(&service, &owner).await;
        let result: AppResult<Vec<u8>> = async {
            let mut dump = jvm.dump().await?;
            sleep(Duration::from_secs(5)).await;
            if let Ok(second) = jvm.dump().await {
                dump.push_str("\n\n");
                dump.push_str(&second);
            }
            let (_, bytes) = service.build_game_zip(&key, Some(dump)).await?;
            save(service.user_data_dir(), &bytes).await?;
            Ok(bytes)
        }
        .await;
        match result {
            Ok(bytes) if consent => {
                match crate::hang_share::send(&service, &key, &owner, bytes).await {
                    Ok(()) => service.log().info(
                        "hang-result",
                        "Архив зависания сохранён и отправлен администраторам AbiClub.",
                    ),
                    Err(_) => service.log().warn(
                        "hang-result",
                        "Архив зависания сохранён локально. Отправка не подтверждена.",
                    ),
                }
            }
            Ok(_) => service.log().info(
                "hang-result",
                "Архив сохранён на компьютере. Откройте «Архивы зависаний» в консоли лаунчера.",
            ),
            Err(e) => service.log().warn(
                "hang-result",
                format!(
                    "Не удалось сохранить архив зависания. {}",
                    e.to_user_error().message
                ),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignores_startup_short_stalls_and_duplicate_alerts() {
        let mut d = Detector::default();
        for _ in 0..15 {
            assert!(!d.sample(Some(true)));
        }
        for _ in 0..2 {
            for _ in 0..3 {
                assert!(!d.sample(Some(false)));
            }
            for _ in 0..6 {
                assert!(!d.sample(Some(true)));
            }
            assert!(!d.sample(None));
            for _ in 0..6 {
                assert!(!d.sample(Some(true)));
            }
            assert!(d.sample(Some(true)));
            for _ in 0..12 {
                assert!(!d.sample(Some(true)));
            }
        }
    }
    #[cfg(windows)]
    #[test]
    #[ignore = "requires a Windows desktop; run in isolation"]
    fn detect_stalled_test_window() {
        use std::{ptr::null_mut, time::Duration};
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let class: Vec<_> = "STATIC\0".encode_utf16().collect();
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP | WS_VISIBLE,
                -30000,
                -30000,
                10,
                10,
                null_mut(),
                null_mut(),
                null_mut(),
                std::ptr::null(),
            );
            assert!(!hwnd.is_null());
            let pump = || {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                    DispatchMessageW(&msg);
                }
            };
            pump();
            let pid = std::process::id();
            assert_eq!(window_hung(pid), Some(false));
            // Query from a separate thread as in the actual launcher.
            let stalled = std::thread::spawn(move || {
                for _ in 0..15 {
                    std::thread::sleep(Duration::from_secs(1));
                    if window_hung(pid) == Some(true) {
                        return true;
                    }
                }
                false
            })
            .join()
            .unwrap();
            pump();
            DestroyWindow(hwnd);
            assert!(stalled);
        }
    }

    #[tokio::test]
    async fn rotation_preserves_manual_exports() {
        let root = std::env::temp_dir().join(format!(
            "abi-hangs-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        tokio::fs::create_dir(&root).await.unwrap();
        let dir = directory(&root).await.unwrap();
        let manual = dir.join("manual.zip");
        tokio::fs::write(&manual, b"manual").await.unwrap();
        for i in 0..6 {
            tokio::fs::write(dir.join(format!("auto-{i:023}.zip")), b"old")
                .await
                .unwrap();
        }
        save(&root, b"new").await.unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 6);
        assert!(manual.exists());
        assert!(!dir.join(format!("auto-{:023}.zip", 1)).exists());
        tokio::fs::remove_dir_all(root).await.unwrap();
    }
}
