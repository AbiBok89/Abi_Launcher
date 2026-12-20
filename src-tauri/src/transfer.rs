//! Shared by all download workers of one install. Rate is in KiB/s, 0 = unlimited.
use crate::error::{AppResult, CancelToken, LauncherError};
use std::time::Duration;
use tokio::sync::{watch, Mutex};

pub struct Transfer {
    paused: watch::Sender<bool>,
    // The single runtime lease serializes pack jobs. This mutex also serializes
    // their concurrent HTTP writers against a common bandwidth budget.
    budget: Mutex<()>,
}
impl Default for Transfer {
    fn default() -> Self {
        Self {
            paused: watch::channel(false).0,
            budget: Mutex::new(()),
        }
    }
}

static SPEED: std::sync::LazyLock<watch::Sender<u32>> =
    std::sync::LazyLock::new(|| watch::channel(0).0);
pub fn set_speed(kib: u32) {
    SPEED.send_replace(kib.min(1024 * 1024));
}

impl CancelToken {
    pub fn pause(&self, paused: bool) {
        self.transfer.paused.send_replace(paused);
    }

    pub async fn permit(&self, bytes: usize) -> AppResult<()> {
        self.check()?;
        if !*self.transfer.paused.borrow() && *SPEED.borrow() == 0 {
            return Ok(());
        }
        let mut pause = self.transfer.paused.subscribe();
        let mut speed = SPEED.subscribe();
        let _guard = tokio::select! {
            g=self.transfer.budget.lock()=>g,
            _=self.cancelled()=>return Err(LauncherError::cancelled()),
        };
        loop {
            self.check()?;
            let paused = *pause.borrow_and_update();
            let rate = *speed.borrow_and_update();
            if !paused && (rate == 0 || bytes == 0) {
                return Ok(());
            }
            let delay = Duration::from_secs_f64(bytes as f64 / (rate.max(1) as f64 * 1024.0));
            tokio::select! {
                _=self.cancelled()=>return Err(LauncherError::cancelled()),
                _=pause.changed()=>{},
                _=speed.changed()=>{},
                _=tokio::time::sleep(delay), if !paused =>return Ok(()),
            }
        }
    }
}

#[cfg(test)]
#[tokio::test]
async fn pause_resume_cancel_and_parallel_download_budget() {
    let token = CancelToken::new();
    token.pause(true);
    let job = token.clone();
    let worker = tokio::spawn(async move { job.permit(128).await });
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(!worker.is_finished());
    token.pause(false);
    worker.await.unwrap().unwrap();
    set_speed(128);
    let begin = std::time::Instant::now();
    let (a, b) = tokio::join!(token.permit(8192), token.permit(8192));
    set_speed(0);
    a.unwrap();
    b.unwrap();
    assert!(begin.elapsed() >= Duration::from_millis(120));
    token.pause(true);
    let job = token.clone();
    let worker = tokio::spawn(async move { job.permit(128).await });
    tokio::task::yield_now().await;
    token.abort();
    assert!(tokio::time::timeout(Duration::from_secs(1), worker)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err()
        .is_cancelled());
}
