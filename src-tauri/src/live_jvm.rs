use crate::error::{AppResult, ErrorCode, LauncherError};
use std::path::{Path, PathBuf};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::{process::Stdio, time::Duration};
use tokio::{io::AsyncReadExt, process::Command, sync::Mutex};

pub struct LiveJvm {
    pid: u32,
    java: PathBuf,
    active: AtomicBool,
    capture: Mutex<()>,
}

fn error(message: &str) -> LauncherError {
    LauncherError::new(ErrorCode::Java, "Не удалось снять дамп потоков", message)
}

impl LiveJvm {
    pub fn new(pid: u32, java: &str) -> Arc<Self> {
        Arc::new(Self {
            pid,
            java: PathBuf::from(java),
            active: AtomicBool::new(true),
            capture: Mutex::new(()),
        })
    }
    #[cfg(windows)]
    pub fn active_pid(&self) -> Option<u32> {
        self.check().ok().map(|_| self.pid)
    }
    pub fn exited(&self) {
        self.active.store(false, Ordering::Release)
    }
    fn check(&self) -> AppResult<()> {
        if self.pid == 0 || !self.active.load(Ordering::Acquire) {
            return Err(error(
                "Игра уже закрыта. Снимите дамп до завершения Minecraft.",
            ));
        }
        Ok(())
    }
    pub async fn dump(&self) -> AppResult<String> {
        self.check()?;
        let _guard = self
            .capture
            .try_lock()
            .map_err(|_| error("Дамп уже снимается."))?;
        let mut dirs = vec![];
        if let Ok(java) = tokio::fs::canonicalize(&self.java).await {
            if let Some(bin) = java.parent() {
                dirs.push(bin.to_owned());
            }
        }
        // Managed Minecraft runtimes can be JRE-only. Also look in the system JDKs
        // recognized by the launcher (including installations outside PATH).
        let installed =
            tokio::task::spawn_blocking(crate::java_manager::collect_system_java_candidates)
                .await
                .unwrap_or_default();
        for java in installed {
            if let Some(bin) = java.parent() {
                if bin.is_absolute() && !dirs.contains(&bin.to_owned()) {
                    dirs.push(bin.to_owned());
                }
            }
        }
        let mut found = false;
        for tool in ["jcmd", "jstack"] {
            let name = format!("{tool}{}", std::env::consts::EXE_SUFFIX);
            let Some(path) = dirs
                .iter()
                .filter(|d| d.is_absolute())
                .map(|d| d.join(&name))
                .find(|p| p.is_file())
            else {
                continue;
            };
            found = true;
            self.check()?;
            let result = tokio::time::timeout(Duration::from_secs(12), self.run(&path, tool)).await;
            if let Ok(Ok(text)) = result {
                if text.contains("java.lang.Thread.State:") || text.contains("Full thread dump") {
                    return Ok(format!(
                        "Снимок потоков Java · {} · {tool}\n{text}",
                        chrono::Utc::now().to_rfc3339()
                    ));
                }
            }
        }
        self.check()?;
        Err(error(if found {
            "Java не ответила или запретила диагностику. Игра не закрыта. Повторите попытку или сохраните обычные логи."
        } else {
            "Не найден jcmd или jstack. Установите JDK версии игры и добавьте его bin в PATH. Перезапустите лаунчер перед следующей игрой."
        }))
    }

    async fn run(&self, path: &Path, tool: &str) -> std::io::Result<String> {
        let mut cmd = Command::new(path);
        if tool == "jcmd" {
            cmd.arg(self.pid.to_string()).args(["Thread.print", "-l"]);
        } else {
            cmd.arg("-l").arg(self.pid.to_string());
        }
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        let mut child = cmd
            .kill_on_drop(true)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        const LIMIT: u64 = 4 * 1024 * 1024;
        let mut bytes = Vec::new();
        child
            .stdout
            .take()
            .unwrap()
            .take(LIMIT + 1)
            .read_to_end(&mut bytes)
            .await?;
        if bytes.len() as u64 > LIMIT {
            let _ = child.kill().await;
            bytes.truncate(LIMIT as usize);
            bytes.extend_from_slice("\n… (дамп сокращён до 4 МБ)".as_bytes());
        } else if !child.wait().await?.success() {
            return Err(std::io::Error::other("JDK tool failed"));
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn refuses_exited_game() {
        let jvm = LiveJvm::new(123, "java");
        jvm.exited();
        assert!(jvm.dump().await.is_err());
    }
    #[tokio::test]
    #[ignore = "requires local JDK 11+"]
    async fn capture_owned_test_java() {
        let root = std::env::temp_dir().join(format!("Abi JVM тест {}", std::process::id()));
        tokio::fs::create_dir_all(&root).await.unwrap();
        let file = root.join("WaitForDump.java");
        tokio::fs::write(&file,r#"class WaitForDump {public static void main(String[] args) throws Exception {Thread.currentThread().setName("AbiHangTest");System.out.println("ready");Thread.sleep(60000);}}"#).await.unwrap();
        let java = std::env::var("ABI_TEST_JAVA").unwrap_or_else(|_| "java".into());
        let mut child = Command::new(&java)
            .arg(&file)
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let mut buf = [0; 5];
        child
            .stdout
            .take()
            .unwrap()
            .read_exact(&mut buf)
            .await
            .unwrap();
        let jvm = LiveJvm::new(child.id().unwrap(), &java);
        let dump = jvm.dump().await.unwrap();
        assert!(dump.contains("AbiHangTest") && dump.contains("WaitForDump.main"));
        assert!(child.try_wait().unwrap().is_none());
        child.kill().await.unwrap();
        tokio::fs::remove_dir_all(root).await.unwrap();
    }
}
