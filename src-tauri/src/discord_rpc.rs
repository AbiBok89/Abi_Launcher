use crate::log::AppLogger;
use discord_rich_presence::{activity, DiscordIpc, DiscordIpcClient};
use std::sync::mpsc::{self, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Публичный Client ID приложения Discord для AbiLauncher (можно переопределить через ABI_DISCORD_APP_ID).
const DEFAULT_DISCORD_APP_ID: &str = "1316370000000000000";
const RECONNECT_COOLDOWN: Duration = Duration::from_secs(30);

#[derive(Debug, Clone)]
enum PresenceState {
    Idle,
    Playing {
        pack_name: String,
        started_at_unix: i64,
    },
}

enum RpcCommand {
    SetEnabled(bool),
    SetIdle,
    SetPlaying {
        pack_name: String,
        started_at_unix: i64,
    },
}

#[derive(Clone)]
pub struct DiscordRpcHandle {
    tx: Sender<RpcCommand>,
}

impl DiscordRpcHandle {
    pub fn spawn(log: AppLogger, initial_enabled: bool) -> Self {
        let (tx, rx) = mpsc::channel::<RpcCommand>();
        let _ = std::thread::Builder::new()
            .name("abi-discord-rpc".to_string())
            .spawn(move || {
                let app_id = std::env::var("ABI_DISCORD_APP_ID")
                    .ok()
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| DEFAULT_DISCORD_APP_ID.to_string());

                run_worker(app_id, rx, log, initial_enabled);
            });
        Self { tx }
    }

    pub fn set_enabled(&self, enabled: bool) {
        let _ = self.tx.send(RpcCommand::SetEnabled(enabled));
    }

    pub fn set_launcher_idle(&self) {
        let _ = self.tx.send(RpcCommand::SetIdle);
    }

    pub fn set_playing(&self, pack_name: impl Into<String>) {
        let started_at_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let _ = self.tx.send(RpcCommand::SetPlaying {
            pack_name: pack_name.into(),
            started_at_unix,
        });
    }
}

fn apply_presence(
    client_opt: &mut Option<DiscordIpcClient>,
    connected: &mut bool,
    last_connect_attempt: &mut Option<Instant>,
    app_id: &str,
    enabled: bool,
    state: &PresenceState,
) {
    if !enabled {
        if let Some(ref mut client) = client_opt {
            if *connected {
                let _ = client.clear_activity();
                let _ = client.close();
            }
        }
        *connected = false;
        *client_opt = None;
        return;
    }

    if !*connected {
        if let Some(last) = last_connect_attempt {
            if last.elapsed() < RECONNECT_COOLDOWN {
                return;
            }
        }
        *last_connect_attempt = Some(Instant::now());
        if client_opt.is_none() {
            match DiscordIpcClient::new(app_id) {
                Ok(c) => *client_opt = Some(c),
                Err(_) => return,
            }
        }
        if let Some(ref mut client) = client_opt {
            if client.connect().is_err() {
                *connected = false;
                return;
            }
            *connected = true;
        }
    }

    let Some(ref mut client) = client_opt else {
        return;
    };

    let res = match state {
        PresenceState::Idle => {
            let payload = activity::Activity::new().details("В лаунчере AbiLauncher");
            client.set_activity(payload)
        }
        PresenceState::Playing {
            pack_name,
            started_at_unix,
        } => {
            let details_text = format!("Играет в {pack_name}");
            let payload = activity::Activity::new()
                .details(&details_text)
                .timestamps(activity::Timestamps::new().start(*started_at_unix));
            client.set_activity(payload)
        }
    };

    if res.is_err() {
        *connected = false;
        let _ = client.close();
        *client_opt = None;
    }
}

fn run_worker(
    app_id: String,
    rx: mpsc::Receiver<RpcCommand>,
    log: AppLogger,
    initial_enabled: bool,
) {
    let mut enabled = initial_enabled;
    let mut state = PresenceState::Idle;
    let mut client: Option<DiscordIpcClient> = None;
    let mut connected = false;
    let mut last_attempt: Option<Instant> = None;

    if enabled {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            apply_presence(
                &mut client,
                &mut connected,
                &mut last_attempt,
                &app_id,
                enabled,
                &state,
            );
        }));
    }

    while let Ok(cmd) = rx.recv() {
        // Схлопываем накопившиеся команды, чтобы не слать устаревшие статусы.
        let mut latest = cmd;
        while let Ok(next) = rx.try_recv() {
            match (&latest, &next) {
                (RpcCommand::SetEnabled(_), RpcCommand::SetIdle | RpcCommand::SetPlaying { .. }) => {
                    // Сначала применяем смену enabled, потом следующее состояние
                    let en = matches!(latest, RpcCommand::SetEnabled(true));
                    enabled = en;
                    latest = next;
                }
                _ => {
                    latest = next;
                }
            }
        }

        match latest {
            RpcCommand::SetEnabled(e) => enabled = e,
            RpcCommand::SetIdle => state = PresenceState::Idle,
            RpcCommand::SetPlaying {
                pack_name,
                started_at_unix,
            } => {
                state = PresenceState::Playing {
                    pack_name,
                    started_at_unix,
                };
            }
        }

        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            apply_presence(
                &mut client,
                &mut connected,
                &mut last_attempt,
                &app_id,
                enabled,
                &state,
            );
        }));
        if res.is_err() {
            log.warn("discord", "Сбой фонового клиента Discord Rich Presence");
            connected = false;
            client = None;
        }
    }
}
