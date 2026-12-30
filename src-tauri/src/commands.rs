use crate::error::{AppResult, ErrorCode, LauncherError, ResultDto};
use crate::fsutil::{abs_lexical, ensure_dir};
use crate::launcher_service::LauncherService;
use crate::launcher_updater::{LauncherUpdater, LAUNCHER_RELEASES_PAGE_URL};
use crate::types::{
    ActiveRouteInfo, AppInfo, BackupRestoreResult, CatalogResult, ConflictChoice,
    CrashFileReportView, CrashReportView, JavaInfoView, LauncherUpdateState, LogEntry, NewsResult,
    PackAddonCategory, PackContentView, PackSubfolder, PackView, PlayOptions, ProfilesState,
    RepairPackResult, ServerStatus, Settings, SettingsPatch, SiteAnnouncement,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, State, Theme, WebviewWindow};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::oneshot;

pub struct AppContext {
    pub service: LauncherService,
    pub updater: Arc<LauncherUpdater>,
}

fn assert_main_window(window: &WebviewWindow) -> AppResult<()> {
    if window.label() != "main" {
        return Err(LauncherError::new(
            ErrorCode::Unknown,
            "Неизвестный источник вызова",
            "Команды разрешены только из главного окна лаунчера.",
        ));
    }
    Ok(())
}

fn map_theme(theme: tauri::Result<Theme>) -> String {
    match theme {
        Ok(Theme::Dark) => "dark".to_string(),
        _ => "light".to_string(),
    }
}

#[tauri::command]
pub async fn app_info(window: WebviewWindow, state: State<'_, AppContext>) -> Result<ResultDto<AppInfo>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(state.service.get_app_info().await)))
}

#[tauri::command]
pub async fn settings_get(window: WebviewWindow, state: State<'_, AppContext>) -> Result<ResultDto<Settings>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(state.service.get_settings().await))
}

pub fn apply_window_resizable(window: &WebviewWindow, resizable: bool) {
    if resizable {
        let _ = window.set_min_size(Some(tauri::LogicalSize::new(800.0_f64, 560.0_f64)));
        let _ = window.set_max_size(None::<tauri::LogicalSize<f64>>);
        let _ = window.set_resizable(true);
        let _ = window.set_maximizable(true);
    } else {
        if window.is_maximized().unwrap_or(false) {
            let _ = window.unmaximize();
        }
        let fixed = tauri::LogicalSize::new(1240.0_f64, 800.0_f64);
        let _ = window.set_resizable(false);
        let _ = window.set_maximizable(false);
        let _ = window.set_min_size(Some(fixed));
        let _ = window.set_max_size(Some(fixed));
        let _ = window.set_size(fixed);
    }
}

#[tauri::command]
pub async fn settings_update(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    patch: SettingsPatch,
) -> Result<ResultDto<Settings>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let changed_resizable = patch.resizable_window;
    let res = state.service.update_settings(patch).await;
    if let (Some(_), Ok(ref updated)) = (changed_resizable, &res) {
        apply_window_resizable(&window, updated.resizable_window);
    }
    Ok(ResultDto::from_result(res))
}

#[tauri::command]
pub async fn dialog_pick_directory(
    app: AppHandle,
    window: WebviewWindow,
    default_path: Option<String>,
) -> Result<ResultDto<Option<String>>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let mut builder = app
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Выберите папку для сборок и данных Minecraft");
    if let Some(ref p) = default_path {
        let pb = PathBuf::from(p);
        if pb.exists() {
            builder = builder.set_directory(pb);
        }
    }
    let (tx, rx) = oneshot::channel();
    builder.pick_folder(move |picked| {
        let _ = tx.send(picked.and_then(|f| f.into_path().ok()));
    });
    let res = match rx.await {
        Ok(Some(path)) => Ok(Some(path.to_string_lossy().into_owned())),
        _ => Ok(None),
    };
    Ok(ResultDto::from_result(res))
}

#[tauri::command]
pub async fn dialog_pick_java(
    app: AppHandle,
    window: WebviewWindow,
) -> Result<ResultDto<Option<String>>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let mut builder = app
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Выберите исполняемый файл Java");
    if cfg!(windows) {
        builder = builder.add_filter("Java", &["exe"]);
    }
    let (tx, rx) = oneshot::channel();
    builder.pick_file(move |picked| {
        let _ = tx.send(picked.and_then(|f| f.into_path().ok()));
    });
    let res = match rx.await {
        Ok(Some(path)) => Ok(Some(path.to_string_lossy().into_owned())),
        _ => Ok(None),
    };
    Ok(ResultDto::from_result(res))
}

#[tauri::command]
pub async fn theme_get_system(window: WebviewWindow) -> Result<ResultDto<String>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(map_theme(window.theme()))))
}

#[tauri::command]
pub async fn window_minimize(window: WebviewWindow) -> Result<ResultDto<()>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let res = window
        .minimize()
        .map_err(|e| LauncherError::new(ErrorCode::Unknown, "Ошибка окна", e.to_string()));
    Ok(ResultDto::from_result(res))
}

#[tauri::command]
pub async fn window_toggle_maximize(window: WebviewWindow) -> Result<ResultDto<()>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    if window.is_maximizable().unwrap_or(false) {
        if window.is_maximized().unwrap_or(false) {
            let _ = window.unmaximize();
        } else {
            let _ = window.maximize();
        }
    }
    Ok(ResultDto::from_result(Ok(())))
}

#[tauri::command]
pub async fn window_close(window: WebviewWindow) -> Result<ResultDto<()>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let res = window
        .close()
        .map_err(|e| LauncherError::new(ErrorCode::Unknown, "Ошибка закрытия окна", e.to_string()));
    Ok(ResultDto::from_result(res))
}

#[tauri::command]
pub async fn window_is_maximized(window: WebviewWindow) -> Result<ResultDto<bool>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(window.is_maximized().unwrap_or(false))))
}

#[tauri::command]
pub async fn profiles_get(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<ProfilesState>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(state.service.get_profiles().await))
}

#[tauri::command]
pub async fn profiles_create(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    name: String,
) -> Result<ResultDto<ProfilesState>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(state.service.create_profile(&name).await))
}

#[tauri::command]
pub async fn profiles_rename(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    id: String,
    name: String,
) -> Result<ResultDto<ProfilesState>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(state.service.rename_profile(&id, &name).await))
}

#[tauri::command]
pub async fn profiles_delete(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    id: String,
) -> Result<ResultDto<ProfilesState>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(state.service.delete_profile(&id).await))
}

#[tauri::command]
pub async fn profiles_select(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    id: String,
) -> Result<ResultDto<ProfilesState>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(state.service.select_profile(&id).await))
}

#[tauri::command]
pub async fn library_status(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppContext>,
    open_folder: bool,
) -> Result<ResultDto<String>, ()> {
    let result: AppResult<String> = async {
        assert_main_window(&window)?;
        if open_folder {
            let (root, _) = crate::library::configured_root(state.service.user_data_dir())?;
            let folder = root.ancestors().find(|p| p.is_dir())
                .unwrap_or_else(|| state.service.user_data_dir());
            let path = folder.to_string_lossy().into_owned();
            app.opener().open_path(path.clone(), None::<&str>).map_err(|_| {
                LauncherError::new(ErrorCode::Filesystem, "Не удалось открыть папку", &path)
            })?;
            return Ok(path);
        }
        Ok(state.service.library_root(false).await?.to_string_lossy().into_owned())
    }.await;
    Ok(ResultDto::from_result(result))
}

#[tauri::command]
pub async fn library_free_space(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<Option<u64>>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let root = match state.service.library_root(false).await {
        Ok(p) => p,
        Err(_) => return Ok(ResultDto::from_result(Ok(None))),
    };
    let mut probe = root;
    while !probe.exists() {
        match probe.parent() {
            Some(p) if p != probe => probe = p.to_path_buf(),
            _ => return Ok(ResultDto::from_result(Ok(None))),
        }
    }
    Ok(ResultDto::from_result(Ok(crate::fsutil::free_disk_bytes(&probe))))
}

#[tauri::command]
pub async fn catalog_load(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<CatalogResult>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(state.service.load_catalog().await))
}

#[tauri::command]
pub async fn catalog_add_repo(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    repo_input: String,
    branch: Option<String>,
) -> Result<ResultDto<Settings>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(
        state
            .service
            .add_custom_repo(&repo_input, branch.as_deref())
            .await,
    ))
}

#[tauri::command]
pub async fn catalog_remove_repo(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    repo: String,
) -> Result<ResultDto<Settings>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(
        state.service.remove_custom_repo(&repo).await,
    ))
}

#[tauri::command]
pub async fn pack_check(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
) -> Result<ResultDto<PackView>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(state.service.check_pack(&pack_key).await))
}

#[tauri::command]
pub fn pack_confirm_update(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    id: u32,
    approved: bool,
) -> ResultDto<bool> {
    ResultDto::from_result(assert_main_window(&window).map(|_| state.service.preview.respond(id, approved)))
}

#[tauri::command]
pub async fn pack_install(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
    resolutions: Option<HashMap<String, ConflictChoice>>,
) -> Result<ResultDto<PackView>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(
        state
            .service
            .install_pack(&pack_key, resolutions.unwrap_or_default())
            .await,
    ))
}

#[tauri::command]
pub async fn pack_play(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
    options: Option<PlayOptions>,
) -> Result<ResultDto<PackView>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(
        state
            .service
            .play_pack(&pack_key, options.unwrap_or_default())
            .await,
    ))
}

#[tauri::command]
pub fn pack_transfer(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: Option<String>,
    paused: Option<bool>,
    limit_kib: Option<u32>,
) -> ResultDto<bool> {
    ResultDto::from_result(assert_main_window(&window).map(|_| {
        if let Some(limit)=limit_kib { crate::transfer::set_speed(limit); }
        if let (Some(key),Some(value))=(pack_key,paused) {
            return state.service.pause_download(&key,value);
        }
        limit_kib.is_some()
    }))
}

#[tauri::command]
pub async fn pack_cancel(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
) -> Result<ResultDto<bool>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(state
        .service
        .cancel_operation(&pack_key))))
}

#[tauri::command]
pub async fn open_hang_archives(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<String>, ()> {
    let result: AppResult<String> = async {
        assert_main_window(&window)?;
        let dir = crate::hang_watch::directory(state.service.user_data_dir()).await?;
        let path = dir.to_string_lossy().into_owned();
        app.opener().open_path(path.clone(), None::<&str>).map_err(|e| {
            LauncherError::new(ErrorCode::Filesystem, "Не удалось открыть папку", e.to_string())
        })?;
        Ok(path)
    }.await;
    Ok(ResultDto::from_result(result))
}

#[tauri::command]
pub async fn pack_open_folder(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
    subfolder: Option<PackSubfolder>,
) -> Result<ResultDto<String>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let res: AppResult<String> = async {
        let inst = abs_lexical(&state.service.instance_dir_for_pack(&pack_key).await?);
        let target = match subfolder.unwrap_or(PackSubfolder::Root) {
            PackSubfolder::Root => inst.clone(),
            PackSubfolder::Mods => inst.join("mods"),
            PackSubfolder::Saves => inst.join("saves"),
            PackSubfolder::Shaderpacks => inst.join("shaderpacks"),
            PackSubfolder::Resourcepacks => inst.join("resourcepacks"),
            PackSubfolder::Screenshots => inst.join("screenshots"),
            PackSubfolder::CrashReports => inst.join("crash-reports"),
            PackSubfolder::Logs => inst.join("logs"),
            PackSubfolder::Backups => inst.join(".abilauncher").join("backups"),
        };
        if !target.is_dir() {
            let _lease = state.service.lock_library(&pack_key, false).await?;
            crate::fsutil::assert_real_inside(&state.service.library_root(false).await?, &target.join("entry")).await?;
            ensure_dir(&target).await?;
        }
        let target_str = target.to_string_lossy().into_owned();
        app.opener()
            .open_path(target_str.clone(), None::<&str>)
            .map_err(|e| {
                LauncherError::new(
                    ErrorCode::Filesystem,
                    "Не удалось открыть папку",
                    e.to_string(),
                )
            })?;
        Ok(target_str)
    }
    .await;
    Ok(ResultDto::from_result(res))
}

#[tauri::command]
pub async fn pack_latest_crash_report(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
) -> Result<ResultDto<Option<CrashFileReportView>>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(
        state.service.get_latest_crash_report(&pack_key).await,
    ))
}

#[tauri::command]
pub async fn get_last_crash_report(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
) -> Result<ResultDto<Option<CrashReportView>>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(state
        .service
        .get_last_crash_report(&pack_key))))
}

#[tauri::command]
pub async fn get_active_route(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<ActiveRouteInfo>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(
        state.service.get_active_route().await,
    )))
}

#[tauri::command]
pub async fn repair_pack(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
) -> Result<ResultDto<RepairPackResult>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(
        state.service.repair_pack(&pack_key).await,
    ))
}

#[tauri::command]
pub async fn get_site_announcement(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<Option<SiteAnnouncement>>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(
        state.service.get_site_announcement().await,
    )))
}

#[tauri::command]
pub async fn pack_list_content(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
) -> Result<ResultDto<PackContentView>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(
        state.service.list_pack_content(&pack_key).await,
    ))
}

#[tauri::command]
pub async fn pack_toggle_addon(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
    category: PackAddonCategory,
    file_name: String,
) -> Result<ResultDto<PackContentView>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(
        state
            .service
            .toggle_pack_addon(&pack_key, category, &file_name)
            .await,
    ))
}

#[tauri::command]
pub async fn pack_delete_addon(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
    category: PackAddonCategory,
    file_name: String,
) -> Result<ResultDto<PackContentView>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let (tx, rx) = oneshot::channel();
    window.dialog()
        .message(format!("Удалить «{file_name}» из общей папки игр? Дополнение исчезнет и в основном AbiLauncher. Если это папка, будет удалено всё её содержимое."))
        .title("Удаление дополнения")
        .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancelCustom("Удалить".into(), "Отмена".into()))
        .show(move |confirmed| { let _ = tx.send(confirmed); });
    if !rx.await.unwrap_or(false) {
        return Ok(ResultDto::from_result(Err(LauncherError::cancelled())));
    }
    Ok(ResultDto::from_result(
        state
            .service
            .delete_pack_addon(&pack_key, category, &file_name)
            .await,
    ))
}

#[tauri::command]
pub async fn pack_import_addon(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
    category: PackAddonCategory,
) -> Result<ResultDto<Option<PackContentView>>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let (title, filter_name, exts): (&str, &str, &[&str]) = match category {
        PackAddonCategory::Mod => ("Выберите файл мода (.jar)", "Моды Minecraft", &["jar"]),
        PackAddonCategory::Shader => ("Выберите архив шейдеров (.zip)", "Шейдеры", &["zip"]),
        PackAddonCategory::Resourcepack => ("Выберите ресурс-пак (.zip)", "Ресурс-паки", &["zip"]),
    };
    let (tx, rx) = oneshot::channel();
    app.dialog()
        .file()
        .set_parent(&window)
        .set_title(title)
        .add_filter(filter_name, exts)
        .pick_files(move |picked| {
            let paths = picked
                .map(|list| {
                    list.into_iter()
                        .filter_map(|f| f.into_path().ok())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let _ = tx.send(paths);
        });
    let paths = rx.await.unwrap_or_default();
    if paths.is_empty() {
        return Ok(ResultDto::from_result(Ok(None)));
    }
    let res = state
        .service
        .import_pack_addons(&pack_key, category, paths)
        .await
        .map(Some);
    Ok(ResultDto::from_result(res))
}

#[tauri::command]
pub async fn pack_import_addon_paths(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
    category: PackAddonCategory,
    paths: Vec<String>,
) -> Result<ResultDto<PackContentView>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let path_bufs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    if path_bufs.is_empty() {
        return Ok(ResultDto::from_result(Err(LauncherError::new(
            ErrorCode::Filesystem,
            "Не выбраны файлы",
            "Перетащите один или несколько файлов .jar или .zip.",
        ))));
    }
    Ok(ResultDto::from_result(
        state
            .service
            .import_pack_addons(&pack_key, category, path_bufs)
            .await,
    ))
}

#[tauri::command]
pub async fn pack_snapshot(window: WebviewWindow, state: State<'_, AppContext>, pack_key: String)
    -> Result<ResultDto<PackContentView>, ()> {
    if let Err(e) = assert_main_window(&window) {return Ok(ResultDto::from_result(Err(e)))}
    Ok(ResultDto::from_result(state.service.snapshot_pack(&pack_key).await))
}

#[tauri::command]
pub async fn pack_restore_backup(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
    backup_name: String,
) -> Result<ResultDto<BackupRestoreResult>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let (tx, rx) = oneshot::channel();
    window
        .dialog()
        .message(format!(
            "Восстановить файлы из резервной копии «{backup_name}»?\n\nТекущие версии заменяемых файлов будут автоматически сохранены в новую страховочную копию (pre-restore-*), чтобы изменение можно было откатить."
        ))
        .title("Восстановление резервной копии")
        .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancelCustom(
            "Восстановить".into(),
            "Отмена".into(),
        ))
        .show(move |confirmed| {
            let _ = tx.send(confirmed);
        });
    if !rx.await.unwrap_or(false) {
        return Ok(ResultDto::from_result(Err(LauncherError::cancelled())));
    }
    Ok(ResultDto::from_result(
        state
            .service
            .restore_pack_backup(&pack_key, &backup_name)
            .await,
    ))
}

#[tauri::command]
pub async fn pack_delete_backup(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
    backup_name: String,
) -> Result<ResultDto<PackContentView>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let (tx, rx) = oneshot::channel();
    window
        .dialog()
        .message(format!(
            "Удалить резервную копию «{backup_name}» без возможности восстановления?"
        ))
        .title("Удаление резервной копии")
        .buttons(tauri_plugin_dialog::MessageDialogButtons::OkCancelCustom(
            "Удалить".into(),
            "Отмена".into(),
        ))
        .show(move |confirmed| {
            let _ = tx.send(confirmed);
        });
    if !rx.await.unwrap_or(false) {
        return Ok(ResultDto::from_result(Err(LauncherError::cancelled())));
    }
    Ok(ResultDto::from_result(
        state
            .service
            .delete_pack_backup(&pack_key, &backup_name)
            .await,
    ))
}

#[tauri::command]
pub async fn play_stats(window: WebviewWindow, state: State<'_, AppContext>) -> Result<ResultDto<[u64;3]>, ()> {
    if let Err(e) = assert_main_window(&window) { return Ok(ResultDto::from_result(Err(e))); }
    Ok(ResultDto::from_result(Ok(state.service.play_stats().await)))
}

#[tauri::command]
pub async fn java_list(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<Vec<JavaInfoView>>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(state.service.list_java().await))
}

#[tauri::command]
pub async fn java_test(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    java_path: String,
) -> Result<ResultDto<JavaInfoView>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(state.service.test_java(&java_path).await))
}

#[tauri::command]
pub async fn server_ping(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    host: String,
    port: Option<u16>,
) -> Result<ResultDto<ServerStatus>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(state
        .service
        .ping_server(&host, port)
        .await)))
}

#[tauri::command]
pub async fn news_load(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<NewsResult>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(state.service.load_news().await))
}

#[tauri::command]
pub async fn logs_get(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<Vec<LogEntry>>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(state.service.log().entries())))
}

#[tauri::command]
pub async fn diagnostics_export(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<Option<String>>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let res: AppResult<Option<String>> = async {
        let json = state.service.build_diagnostics_json().await?;
        let (tx, rx) = oneshot::channel();
        app.dialog()
            .file()
            .set_parent(&window)
            .set_title("Сохранить отчёт диагностики")
            .set_file_name("abilauncher-diagnostics.json")
            .add_filter("JSON", &["json"])
            .save_file(move |p| {
                let _ = tx.send(p.and_then(|f| f.into_path().ok()));
            });
        let Some(dest) = rx.await.ok().flatten() else {
            return Ok(None);
        };
        tokio::fs::write(&dest, json.as_bytes()).await?;
        Ok(Some(dest.to_string_lossy().into_owned()))
    }
    .await;
    Ok(ResultDto::from_result(res))
}

#[tauri::command]
pub async fn pack_export_crash_bundle(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppContext>,
    pack_key: String,
    hang: Option<bool>,
) -> Result<ResultDto<Option<String>>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let res: AppResult<Option<String>> = async {
        let hang = hang.unwrap_or(false);
        let (suggested_name, bytes) = if hang {
            state.service.export_hang_zip(&pack_key).await?
        } else {
            state.service.export_crash_bundle_zip(&pack_key).await?
        };
        let (tx, rx) = oneshot::channel();
        app.dialog()
            .file()
            .set_parent(&window)
            .set_title(if hang {"Сохранить дамп потоков и журналы (.zip)"} else {"Сохранить архив логов краша (.zip)"})
            .set_file_name(&suggested_name)
            .add_filter("ZIP-архив", &["zip"])
            .save_file(move |p| {
                let _ = tx.send(p.and_then(|f| f.into_path().ok()));
            });
        let Some(dest) = rx.await.ok().flatten() else {
            return Ok(None);
        };
        tokio::fs::write(&dest, &bytes).await?;
        Ok(Some(dest.to_string_lossy().into_owned()))
    }
    .await;
    Ok(ResultDto::from_result(res))
}

#[tauri::command]
pub async fn launcher_update_get_state(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<LauncherUpdateState>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(state.updater.get_state())))
}

#[tauri::command]
pub async fn launcher_update_check(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<LauncherUpdateState>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let svc = state.service.clone();
    Ok(ResultDto::from_result(Ok(state
        .updater
        .check_and_auto_update(move || !svc.has_active_ops_or_games())
        .await)))
}

#[tauri::command]
pub async fn launcher_update_download(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<LauncherUpdateState>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let svc = state.service.clone();
    Ok(ResultDto::from_result(
        state
            .updater
            .download_and_install_if_ready(move || !svc.has_active_ops_or_games())
            .await,
    ))
}

#[tauri::command]
pub async fn launcher_update_cancel_download(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<()>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    state.updater.cancel_download();
    Ok(ResultDto::from_result(Ok(())))
}

#[tauri::command]
pub async fn launcher_update_install(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<()>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(
        state.updater.install_downloaded_update().await,
    ))
}

#[tauri::command]
pub async fn launcher_update_open_release_page(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<()>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let st = state.updater.get_state();
    let target = st
        .release_url
        .filter(|u| u.starts_with("https://github.com/AbiBok89/Abi_Launcher"))
        .unwrap_or_else(|| LAUNCHER_RELEASES_PAGE_URL.to_string());
    let res = app
        .opener()
        .open_url(target, None::<&str>)
        .map_err(|e| LauncherError::new(ErrorCode::Unknown, "Не удалось открыть браузер", e.to_string()));
    Ok(ResultDto::from_result(res))
}

#[tauri::command]
pub async fn auth_get_config(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<crate::auth_config::AuthConfig>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(state.service.get_auth_config().await)))
}

#[tauri::command]
pub async fn auth_appearance(window: WebviewWindow, state: State<'_, AppContext>)
    -> Result<ResultDto<crate::appearance::Appearance>, ()> {
    if let Err(e) = assert_main_window(&window) {return Ok(ResultDto::from_result(Err(e)))}
    let session=state.service.get_auth_session().await;
    Ok(ResultDto::from_result(crate::appearance::load(session.map(|s|s.uuid).unwrap_or_default()).await))
}

#[tauri::command]
pub async fn auth_get_state(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<crate::yggdrasil_auth::AuthState>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(state.service.get_auth_state().await)))
}

#[tauri::command]
pub async fn auth_get_session(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<Option<crate::yggdrasil_auth::AuthSession>>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(state.service.get_auth_session().await)))
}

#[tauri::command]
pub async fn auth_get_endpoint_status(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<crate::auth_config::AuthEndpointStatus>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(
        state.service.get_auth_endpoint_status().await,
    )))
}

#[tauri::command]
pub async fn auth_probe_endpoint(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<crate::auth_config::AuthEndpointStatus>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(Ok(
        state.service.probe_auth_endpoint().await,
    )))
}

#[tauri::command]
pub async fn auth_login(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    login: String,
    password: String,
) -> Result<ResultDto<crate::yggdrasil_auth::AuthState>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(
        state.service.auth_login(&login, &password).await,
    ))
}

#[tauri::command]
pub async fn auth_validate_or_refresh(
    window: WebviewWindow,
    state: State<'_, AppContext>,
) -> Result<ResultDto<crate::yggdrasil_auth::AuthState>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(
        state.service.auth_validate_or_refresh().await,
    ))
}

#[tauri::command]
pub async fn auth_switch_account(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    uuid: String,
) -> Result<ResultDto<crate::yggdrasil_auth::AuthSwitchResult>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(
        state.service.auth_switch_account(&uuid).await,
    ))
}

#[tauri::command]
pub async fn auth_logout(
    window: WebviewWindow,
    state: State<'_, AppContext>,
    uuid: Option<String>,
) -> Result<ResultDto<crate::yggdrasil_auth::AuthState>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    Ok(ResultDto::from_result(
        state.service.auth_logout(uuid.as_deref()).await,
    ))
}

#[tauri::command]
pub async fn auth_open_site_page(
    app: AppHandle,
    window: WebviewWindow,
    state: State<'_, AppContext>,
    page_path: String,
) -> Result<ResultDto<()>, ()> {
    if let Err(e) = assert_main_window(&window) {
        return Ok(ResultDto::from_result(Err(e)));
    }
    let status = state.service.get_auth_endpoint_status().await;
    let rel = if page_path.starts_with('/') {
        page_path
    } else {
        format!("/{page_path}")
    };
    let target = format!("{}{}", status.active_site_url.trim_end_matches('/'), rel);
    let res = app
        .opener()
        .open_url(target, None::<&str>)
        .map_err(|e| LauncherError::new(ErrorCode::Unknown, "Не удалось открыть сайт", e.to_string()));
    Ok(ResultDto::from_result(res))
}

#[tauri::command]
pub async fn workshop(window: WebviewWindow,state:State<'_,AppContext>,pack_key:String,action:String,data:serde_json::Value)
 -> Result<serde_json::Value,String>{
    assert_main_window(&window).map_err(|e|e.to_string())?;
    crate::workshop::run(&state.service,&pack_key,&action,data).await.map_err(|e|e.to_string())
}

#[tauri::command]
pub async fn vault(window: WebviewWindow,state:State<'_,AppContext>,pack_key:String,action:String,data:serde_json::Value)
 -> Result<serde_json::Value,String>{
    assert_main_window(&window).map_err(|e|e.to_string())?;
    crate::vault::run(&state.service,&pack_key,&action,data).await.map_err(|e|e.to_string())
}
