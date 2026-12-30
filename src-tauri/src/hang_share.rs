use crate::{
    commands::AppContext,
    error::{AppResult, ErrorCode, LauncherError, ResultDto},
    launcher_service::LauncherService,
};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use tauri::{State, WebviewWindow};

fn path(root: &Path, account: &str) -> PathBuf {
    root.join(format!(
        "hang-consent-v1-{:x}.json",
        Sha256::digest(account.as_bytes())
    ))
}

async fn enabled(root: &Path, account: &str) -> bool {
    !account.is_empty()
        && matches!(
            crate::fsutil::read_json_file::<bool>(&path(root, account)).await,
            Ok(Some(true))
        )
}

#[tauri::command]
pub async fn hang_consent(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    account: String,
    allow: Option<bool>,
) -> Result<ResultDto<bool>, ()> {
    let result: AppResult<bool> = async {
        if window.label() != "main"
            || account.is_empty()
            || !state
                .service
                .get_auth_session()
                .await
                .is_some_and(|s| s.uuid == account)
        {
            return Err(LauncherError::new(
                ErrorCode::NoProfile,
                "Настройки диагностики",
                "Войдите в выбранный аккаунт.",
            ));
        }
        let root = state.service.user_data_dir();
        if let Some(value) = allow {
            crate::fsutil::write_json_atomic(&path(root, &account), &value).await?;
        }
        Ok(enabled(root, &account).await)
    }
    .await;
    Ok(ResultDto::from_result(result))
}

#[cfg(windows)]
pub async fn permitted(service: &LauncherService, owner: &str) -> bool {
    enabled(service.user_data_dir(), owner).await
        && service
            .get_auth_session()
            .await
            .is_some_and(|s| s.uuid == owner)
}

#[cfg(windows)]
pub async fn send(
    service: &LauncherService,
    key: &str,
    owner: &str,
    bytes: Vec<u8>,
) -> Result<(), String> {
    use crate::{crash_feedback as feedback, types::Loader};
    use serde_json::json;
    let session = service
        .get_auth_session()
        .await
        .filter(|s| s.uuid == owner)
        .ok_or("account")?;
    let instance = service
        .instance_dir_for_pack(key)
        .await
        .map_err(|_| "instance")?;
    for sub in [
        "logs",
        "mods",
        "logs/latest.log",
        "logs/debug.log",
        "options.txt",
    ] {
        crate::fsutil::assert_real_inside(&instance, &instance.join(sub))
            .await
            .map_err(|_| "path")?;
    }
    let m = crate::pack_updater::read_local_manifest(&instance)
        .await
        .ok_or("manifest")?;
    let history = crate::pack_updater::mod_history(&instance).await;
    let latest = history.first().filter(|h| h.version == m.version);
    let mut archive = feedback::context(latest, "");
    archive["minecraft"] = json!(m.minecraft);
    archive["platform"] = json!(std::env::consts::OS);
    archive["loader"] = json!(match m.loader {
        Loader::Vanilla => "vanilla",
        Loader::Forge { .. } => "forge",
        Loader::Fabric { .. } => "fabric",
        Loader::Neoforge { .. } => "neoforge",
    });
    let summary = json!({"pack":m.pack_id,"version":m.version,"launcher":env!("CARGO_PKG_VERSION"),
        "exit":null,"category":"hang","added":latest.map_or(0,|h|h.added.len()),
        "updated":latest.map_or(0,|h|h.updated.len()),"removed":latest.map_or(0,|h|h.removed.len())});
    let personal = vec![
        session.access_token,
        session.client_token,
        session.uuid,
        session.username,
    ];
    let mut files = tokio::task::spawn_blocking(move || feedback::share_files(bytes, personal))
        .await
        .map_err(|_| "task")?
        .ok_or("files")?;
    // The launcher log can contain output from other accounts and instances.
    files
        .as_object_mut()
        .ok_or("files")?
        .remove("logs/launcher.log");
    if !files["java-threads.txt"]
        .as_str()
        .is_some_and(|v| v.contains("java.lang.Thread.State:") || v.contains("Full thread dump"))
    {
        return Err("dump".into());
    }
    let id = uuid::Uuid::new_v4().to_string();
    let body = json!({"id":id,"consent":true,"archiveConsent":true,"logConsent":true,"summary":summary,"archive":archive,"files":files});
    if !permitted(service, owner).await {
        return Err("consent".into());
    }
    feedback::post_report(feedback::endpoint()?, body, &id).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn private_by_default_per_account_and_revocable() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        tokio::fs::create_dir(&root).await.unwrap();
        assert!(!enabled(&root, "player").await);
        let file = path(&root, "player");
        crate::fsutil::write_json_atomic(&file, &true)
            .await
            .unwrap();
        assert!(enabled(&root, "player").await);
        assert!(!enabled(&root, "other").await);
        crate::fsutil::write_json_atomic(&file, &false)
            .await
            .unwrap();
        assert!(!enabled(&root, "player").await);
        tokio::fs::remove_dir_all(root).await.unwrap();
    }
}
