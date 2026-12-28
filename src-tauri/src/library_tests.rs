use crate::error::ErrorCode;
use crate::library::{acquire, check_root, configured_root};
use std::{fs, path::PathBuf, process::Command};

struct Sandbox(PathBuf);

impl Sandbox {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "abi-plus-{label}-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
fn shared_drive_validation_never_recreates_missing_custom_locations() {
    let tmp = Sandbox::new("storage");
    let profile = tmp.0.join("AbiLauncher");
    let stable = profile.clone();
    let settings = stable.join("settings.json");
    fs::create_dir(&stable).unwrap();
    let games = tmp.0.join("Папка игры");
    let fallback = stable.join("gamedata");
    assert!(check_root(&profile, &fallback, false).is_ok());
    for invalid in [
        "{",
        "{}",
        r#"{"installDir":"../other"}"#,
        r#"{"installDir":"C:/"}"#,
        r#"{"installDir":"/"}"#,
    ] {
        fs::write(&settings, invalid).unwrap();
        assert!(configured_root(&profile).is_err());
        assert!(check_root(&profile, &fallback, true).is_err());
        assert_eq!(fs::read_to_string(&settings).unwrap(), invalid);
    }
    let body = serde_json::json!({"installDir":games}).to_string();
    fs::write(&settings, &body).unwrap();
    assert!(check_root(&profile, &games, false).is_err());
    assert!(check_root(&profile, &games, true).is_err());
    assert!(!games.exists() && !fallback.exists());
    fs::create_dir(&games).unwrap();
    assert_eq!(check_root(&profile, &games, false).unwrap(), games);
    assert!(check_root(&profile, &fallback, false).is_err());
    assert_eq!(fs::read_to_string(&settings).unwrap(), body);
}

#[test]
fn child_lock_worker() {
    let Some(path) = std::env::var_os("ABI_PLUS_TEST_LOCK_ROOT") else {
        return;
    };
    let root = PathBuf::from(path);
    assert!(root.starts_with(std::env::temp_dir()));
    assert!(root
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("abi-plus-process-"));
    if std::env::var_os("ABI_PLUS_TEST_ABRUPT").is_some() {
        let _held = acquire(&root, "Demo", true).unwrap();
        // Skip all destructors. The OS must release both file handles.
        std::process::exit(23);
    }
    assert_eq!(
        acquire(&root, "demo", false).unwrap_err().code,
        ErrorCode::Busy
    );
    assert_eq!(
        acquire(&root, "Other", true).unwrap_err().code,
        ErrorCode::Busy
    );
    let _independent = acquire(&root, "Other", false).unwrap();
}

#[test]
fn two_processes_share_pack_and_runtime_locks_and_recover_after_exit() {
    let tmp = Sandbox::new("process");
    let run = |abrupt: bool| {
        let mut cmd = Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", "library_tests::child_lock_worker"])
            .env("ABI_PLUS_TEST_LOCK_ROOT", &tmp.0)
            .env_remove("ABI_PLUS_TEST_ABRUPT");
        if abrupt {
            cmd.env("ABI_PLUS_TEST_ABRUPT", "1");
        }
        cmd.output().unwrap()
    };
    let lease = acquire(&tmp.0, "Demo", true).unwrap();
    let result = run(false);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stdout)
    );
    drop(lease);
    assert_eq!(run(true).status.code(), Some(23));
    let _recovered = acquire(&tmp.0, "Demo", true).unwrap();
}

#[test]
fn cancelling_an_operation_releases_both_locks() {
    let tmp = Sandbox::new("cancel");
    let token = crate::error::CancelToken::new();
    let action = || {
        let _held = acquire(&tmp.0, "Test", true)?;
        token.abort();
        token.check()
    };
    assert_eq!(action().unwrap_err().code, ErrorCode::Cancelled);
    let _next = acquire(&tmp.0, "Test", true).unwrap();
    assert!(acquire(&tmp.0, "../escape", false).is_err());
}

#[test]
fn user_files_are_initial_only_even_in_legacy_managed_manifests() {
    use crate::types::{FileMode, ManifestFile, ManifestFileSource};
    for path in [
        "saves/World/level.dat",
        "screenshots/a.png",
        "servers.dat",
        "servers.dat_old",
        "shaderpacks/test.zip",
        "resourcepacks/test.zip",
        "options.txt",
        "xaero/map.dat",
    ] {
        let file = ManifestFile {
            policy: None,
            path: path.into(),
            size: 0,
            sha256: "0".repeat(64),
            mode: FileMode::Managed,
            required: true,
            source: ManifestFileSource::Url {
                url: "https://example.test/item".into(),
            },
        };
        assert_eq!(
            crate::pack_updater::effective_file_mode(&file),
            FileMode::Initial,
            "{path}"
        );
    }
}

#[tokio::test]
async fn update_preview_cancels_rejects_stale_files_and_reuses_verified_cache() {
    use crate::error::CancelToken;
    use crate::pack_updater::{
        apply_pack_sync, plan_pack_sync, state_file_path, PackInstanceState,
    };
    use crate::types::{FileMode, Loader, ManifestFile, ManifestFileSource, ManifestJson};
    use crate::update_preview::{Gate, Request};
    use sha2::{Digest, Sha256};
    use std::sync::Arc;

    let tmp = Sandbox::new("update");
    let games = tmp.0.join("gamedata");
    let instance = games.join("instances/demo");
    let player = instance.join("options.txt");
    let dest = instance.join("mods/item.jar");
    let cached = instance.join(".abilauncher/staging/2/files/mods/item.jar");
    fs::create_dir_all(cached.parent().unwrap()).unwrap();
    fs::create_dir_all(dest.parent().unwrap()).unwrap();
    fs::write(&cached, b"verified").unwrap();
    fs::write(&player, b"keep").unwrap();
    let initial = PackInstanceState {
        schema_version: 1,
        pack_id: "demo".into(),
        version: "1".into(),
        updated_at: String::new(),
        managed: Default::default(),
    };
    let body = serde_json::to_vec(&initial).unwrap();
    fs::write(state_file_path(&instance), &body).unwrap();
    let manifest = ManifestJson {
        schema_version: 1,
        pack_id: "demo".into(),
        version: "2".into(),
        created_at: None,
        minecraft: "1.20.1".into(),
        loader: Loader::Forge {
            version: "47".into(),
        },
        java: None,
        archives: vec![],
        files: ["mods/item.jar", "options.txt"]
            .map(|path| ManifestFile {
                policy: None,
                path: path.to_owned(),
                size: 8,
                sha256: format!("{:x}", Sha256::digest(b"verified")),
                mode: FileMode::Managed,
                required: true,
                source: ManifestFileSource::Url {
                    url: "https://example.invalid/item".into(),
                },
            })
            .to_vec(),
    };
    let cancel = CancelToken::new();
    for scenario in ["cancel", "changed", "apply"] {
        let plan = plan_pack_sync(&instance, &manifest, true, &cancel, |_| {})
            .await
            .unwrap();
        assert_eq!(plan.to_download.len(), 1);
        let gate = Arc::new(Gate::default());
        let weak = Arc::downgrade(&gate);
        let target = dest.clone();
        gate.connect(move |event| {
            if let Some(p) = event {
                assert_eq!(p.added, ["mods/item.jar"]);
                assert!(p.removed.is_empty() && p.replaced.is_empty());
                assert_eq!(p.download, 0);
                assert_eq!((p.from.as_str(), p.to.as_str()), ("1", "2"));
                if scenario == "changed" {
                    fs::write(&target, b"another program").unwrap();
                }
                let cb = weak.upgrade().unwrap();
                assert!(!cb.respond(p.id + 1, true));
                assert!(cb.respond(p.id, scenario != "cancel"));
                assert!(!cb.respond(p.id, true));
            }
            true
        });
        let preview = Request {
            gate: &gate,
            name: "demo",
            profile: &tmp.0,
            root: &games,
        };
        let result = apply_pack_sync(
            &crate::http::build_http_client(),
            &crate::log::AppLogger::new(),
            &instance,
            &manifest,
            plan,
            &Default::default(),
            Some(preview),
            &cancel,
            |_| {},
        )
        .await;
        assert_eq!(fs::read(&player).unwrap(), b"keep");
        match scenario {
            "cancel" => {
                assert!(result.unwrap_err().is_cancelled());
                assert!(!dest.exists());
            }
            "changed" => {
                assert_eq!(result.unwrap_err().code, ErrorCode::Filesystem);
                assert_eq!(fs::read(&dest).unwrap(), b"another program");
                fs::remove_file(&dest).unwrap();
            }
            _ => {
                assert_eq!(result.unwrap().version, "2");
                assert_eq!(fs::read(&dest).unwrap(), b"verified");
                assert!(!cached.exists());
                continue;
            }
        }
        assert_eq!(fs::read(state_file_path(&instance)).unwrap(), body);
        assert_eq!(fs::read(&cached).unwrap(), b"verified");
    }
}

#[tokio::test]
async fn mod_only_updates_preserve_local_settings_until_the_author_changes_them() {
    use crate::error::CancelToken;
    use crate::pack_updater::{
        apply_pack_sync, plan_pack_repair, plan_pack_sync, state_file_path, ManagedFileRecord,
        PackInstanceState,
    };
    use crate::types::{FileMode, Loader, ManifestFile, ManifestFileSource, ManifestJson};
    use sha2::{Digest, Sha256};

    let tmp = Sandbox::new("config-delta");
    let root = &tmp.0;
    let cancel = CancelToken::new();
    let hash = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
    let make_file = |path: &str| ManifestFile {
        policy: None,
        path: path.into(),
        size: 4,
        sha256: hash(b"base"),
        mode: FileMode::Managed,
        required: true,
        source: ManifestFileSource::Url {
            url: "https://example.invalid/base".into(),
        },
    };
    let paths = [
        "config/mod/common.toml",
        "config/HUD/curios.json",
        "tacz/tacz-pre.toml",
    ];
    let mut state = PackInstanceState {
        schema_version: 1,
        pack_id: "demo".into(),
        version: "1".into(),
        updated_at: String::new(),
        managed: Default::default(),
    };
    for path in paths {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, b"local").unwrap();
        state.managed.insert(
            path.into(),
            ManagedFileRecord {
                sha256: hash(b"base"),
                size: 4,
                mtime_ms: 0.0,
                mode: FileMode::Managed,
                kept_by_user: None,
                target_sha256: None,
                merge_keys_sha256: None,
            },
        );
    }
    let cached = root.join(".abilauncher/staging/2/files/mods/new.jar");
    fs::create_dir_all(cached.parent().unwrap()).unwrap();
    fs::write(cached, b"base").unwrap();
    fs::write(state_file_path(root), serde_json::to_vec(&state).unwrap()).unwrap();
    let mut manifest = ManifestJson {
        schema_version: 1,
        pack_id: "demo".into(),
        version: "2".into(),
        created_at: None,
        minecraft: "1.20.1".into(),
        loader: Loader::Forge {
            version: "47".into(),
        },
        java: None,
        archives: vec![],
        files: paths.map(make_file).to_vec(),
    };
    manifest.files.push(make_file("mods/new.jar"));
    let plan = plan_pack_sync(root, &manifest, false, &cancel, |_| {})
        .await
        .unwrap();
    assert!(plan.conflicts.is_empty());
    assert_eq!(plan.kept_by_user.len(), paths.len());
    assert_eq!(plan.to_download.len(), 1);
    assert_eq!(plan.to_download[0].path, "mods/new.jar");
    let next = apply_pack_sync(
        &crate::http::build_http_client(),
        &crate::log::AppLogger::new(),
        root,
        &manifest,
        plan,
        &Default::default(),
        None,
        &cancel,
        |_| {},
    )
    .await
    .unwrap();
    for path in paths {
        assert_eq!(fs::read(root.join(path)).unwrap(), b"local");
        assert_eq!(next.managed[path].sha256, hash(b"local"));
        assert_eq!(next.managed[path].target_sha256, Some(hash(b"base")));
    }
    assert!(!root.join(".abilauncher/backups").exists());
    fs::write(root.join(paths[0]), b"local again").unwrap();
    let plan = plan_pack_sync(root, &manifest, true, &cancel, |_| {})
        .await
        .unwrap();
    assert!(plan.to_download.is_empty() && plan.conflicts.is_empty());
    let repair = plan_pack_repair(root, &manifest, &cancel, |_| {})
        .await
        .unwrap();
    assert_eq!(repair.to_download.len(), paths.len());

    manifest.version = "3".into();
    manifest.files[0].sha256 = hash(b"next");
    manifest.files[1].sha256 = hash(b"next");
    fs::write(root.join(paths[1]), b"base").unwrap();
    fs::remove_file(root.join(paths[2])).unwrap();
    fs::write(root.join("mods/new.jar"), b"wrong").unwrap();
    let plan = plan_pack_sync(root, &manifest, false, &cancel, |_| {})
        .await
        .unwrap();
    assert_eq!(
        plan.to_download
            .iter()
            .map(|f| f.path.as_str())
            .collect::<Vec<_>>(),
        [paths[1], paths[2]]
    );
    assert_eq!(
        plan.conflicts
            .iter()
            .map(|c| c.path.as_str())
            .collect::<Vec<_>>(),
        [paths[0], "mods/new.jar"]
    );
    assert!(plan.conflicts.iter().all(|c| !c.can_keep));
}

#[tokio::test]
async fn shared_addon_import_does_not_overwrite_or_toggle_into_existing_file() {
    use crate::types::PackAddonCategory::Mod;
    let tmp = Sandbox::new("addons");
    let dir = tmp.0.join("gamedata/instances/pack/mods");
    fs::create_dir_all(&dir).unwrap();
    let src = tmp.0.join("example.jar");
    let dst = dir.join("example.jar");
    let disabled = dir.join("example.jar.disabled");
    fs::write(&src, b"new").unwrap();
    fs::write(&dst, b"old").unwrap();
    fs::write(&disabled, b"disabled").unwrap();
    let svc = crate::launcher_service::LauncherService::new(
        tmp.0.clone(),
        "test".into(),
        crate::log::AppLogger::new(),
    );
    assert_eq!(
        svc.import_pack_addons("pack", Mod, vec![src])
            .await
            .unwrap_err()
            .code,
        ErrorCode::Conflict
    );
    assert_eq!(
        svc.toggle_pack_addon("pack", Mod, "example.jar")
            .await
            .unwrap_err()
            .code,
        ErrorCode::Conflict
    );
    let _lock = acquire(&tmp.0.join("gamedata"), "pack", false).unwrap();
    assert_eq!(
        svc.delete_pack_addon("pack", Mod, "example.jar")
            .await
            .unwrap_err()
            .code,
        ErrorCode::Busy
    );
    assert_eq!(fs::read(&dst).unwrap(), b"old");
    assert_eq!(fs::read(&disabled).unwrap(), b"disabled");
}

#[tokio::test]
async fn missing_staged_source_never_deletes_the_installed_file() {
    let tmp = Sandbox::new("rename");
    let target = tmp.0.join("installed.jar");
    fs::write(&target, b"original").unwrap();
    assert!(
        crate::fsutil::rename_with_retry(&tmp.0.join("missing.jar"), &target)
            .await
            .is_err()
    );
    assert_eq!(fs::read(&target).unwrap(), b"original");
}

#[tokio::test]
async fn backup_size_restore_creates_safety_copy_and_rejects_traversal() {
    let tmp = Sandbox::new("backups");
    let instance = tmp.0.join("gamedata/instances/pack");
    let cfg_dir = instance.join("config");
    let bk_dir = instance
        .join(crate::paths::LAUNCHER_META_DIR)
        .join("backups/20261220-120000/config");
    fs::create_dir_all(&cfg_dir).unwrap();
    fs::create_dir_all(&bk_dir).unwrap();
    fs::write(cfg_dir.join("game.cfg"), b"current-value-123").unwrap();
    fs::write(bk_dir.join("game.cfg"), b"old-backup").unwrap();

    let svc = crate::launcher_service::LauncherService::new(
        tmp.0.clone(),
        "test".into(),
        crate::log::AppLogger::new(),
    );
    let content = svc.list_pack_content("pack").await.unwrap();
    assert_eq!(content.backups.len(), 1);
    assert_eq!(content.backups[0].files_count, 1);
    assert_eq!(content.backups[0].size_bytes, b"old-backup".len() as u64);

    assert!(svc.restore_pack_backup("pack", "../escape").await.is_err());
    assert!(svc.delete_pack_backup("pack", "../escape").await.is_err());

    let restored = svc
        .restore_pack_backup("pack", "20261220-120000")
        .await
        .unwrap();
    assert_eq!(restored.restored_files, 1);
    assert_eq!(fs::read(cfg_dir.join("game.cfg")).unwrap(), b"old-backup");
    let safety = restored.safety_backup_name.expect("safety backup created");
    assert!(safety.starts_with("pre-restore-"));
    let safety_file = instance
        .join(crate::paths::LAUNCHER_META_DIR)
        .join("backups")
        .join(&safety)
        .join("config/game.cfg");
    assert_eq!(fs::read(safety_file).unwrap(), b"current-value-123");

    let after_delete = svc
        .delete_pack_backup("pack", "20261220-120000")
        .await
        .unwrap();
    assert!(after_delete
        .backups
        .iter()
        .all(|b| b.name != "20261220-120000"));
    assert!(after_delete.backups.iter().any(|b| b.name == safety));
}

#[tokio::test]
async fn reads_only_bounded_log_windows() {
    use crate::fsutil::read_window;
    use std::io::{Seek, SeekFrom, Write};
    let tmp = Sandbox::new("bounded-log");
    let path = tmp.0.join("debug.log");
    let mut file = fs::File::create(&path).unwrap();
    file.write_all(b"start").unwrap();
    file.seek(SeekFrom::Start(8 * 1024 * 1024)).unwrap();
    file.write_all(b"end").unwrap();
    drop(file);
    assert_eq!(
        read_window(&path, 5, false).await.unwrap(),
        (b"start".to_vec(), true)
    );
    assert_eq!(
        read_window(&path, 3, true).await.unwrap(),
        (b"end".to_vec(), true)
    );
}

#[tokio::test]
async fn session_totals_use_actual_times_not_unattributed_legacy_time() {
    let tmp = Sandbox::new("stats");
    let store = crate::storage::PlaytimeStore::new(tmp.0.clone());
    let now = chrono::Utc::now();
    for (days, duration) in [(1, 120), (12, 180), (35, 300)] {
        store
            .record_session(
                "a",
                duration,
                (now - chrono::Duration::days(days)).to_rfc3339(),
            )
            .await
            .unwrap();
    }
    let service = crate::launcher_service::LauncherService::new(
        tmp.0.clone(),
        "test".into(),
        crate::log::AppLogger::new(),
    );
    assert_eq!(service.play_stats().await, [120, 300, 3]);
    assert_eq!(store.get("a").await.playtime_seconds, 600);
}

#[tokio::test]
async fn merge_policy_preserves_unrelated_changes_but_repairs_author_keys() {
    use crate::config_policy::Policy;
    use crate::error::CancelToken;
    use crate::pack_updater::{apply_pack_sync, plan_pack_repair, plan_pack_sync};
    use crate::types::{FileMode, Loader, ManifestFile, ManifestFileSource, ManifestJson};
    use sha2::{Digest, Sha256};

    let tmp = Sandbox::new("merge-projection");
    let root = &tmp.0;
    let cancel = CancelToken::new();
    let client = crate::http::build_http_client();
    let log = crate::log::AppLogger::new();
    let rel = "config/demo.json";
    let target = root.join(rel);
    let incoming = br#"{"ui":{"scale":2,"lang":"en"}}"#;
    let cached = root.join(".abilauncher/staging/1/files").join(rel);
    let stage = || {
        fs::create_dir_all(cached.parent().unwrap()).unwrap();
        fs::write(&cached, incoming).unwrap();
    };
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, r#"{"ui":{"scale":1,"lang":"ru"}}"#).unwrap();
    stage();
    let mut manifest = ManifestJson {
        schema_version: 1, pack_id: "demo".into(), version: "1".into(),
        created_at: None, minecraft: "1.20.1".into(), loader: Loader::Forge {version:"47".into()},
        java: None, archives: vec![], files: vec![ManifestFile {
            path: rel.into(), size: incoming.len() as u64,
            sha256: format!("{:x}", Sha256::digest(incoming)),
            mode: FileMode::Managed, required: true,
            policy: Some(Policy {mode: "merge".into(), keys: vec!["ui.scale".into()]}),
            source: ManifestFileSource::Url { url: "https://example.invalid/config".into() },
        }],
    };
    let plan = plan_pack_sync(root,&manifest,true,&cancel,|_|{}).await.unwrap();
    assert_eq!(plan.to_download.len(),1);
    apply_pack_sync(&client,&log,root,&manifest,plan,&Default::default(),None,&cancel,|_|{}).await.unwrap();
    let data = || serde_json::from_slice::<serde_json::Value>(&fs::read(&target).unwrap()).unwrap();
    assert_eq!(data()["ui"],serde_json::json!({"scale":2,"lang":"ru"}));

    let user_edit = r#"{"ui":{"scale":2,"lang":"be"},"music":false}"#;
    fs::write(&target,user_edit).unwrap();
    for verify in [false,true] {
        let plan = plan_pack_sync(root,&manifest,verify,&cancel,|_|{}).await.unwrap();
        assert!(plan.to_download.is_empty(),"unrelated preferences triggered a download");
        assert!(plan.conflicts.is_empty());
    }
    let repair=plan_pack_repair(root,&manifest,&cancel,|_|{}).await.unwrap();
    assert!(repair.to_download.is_empty(),"repair reloaded an unchanged author setting");
    apply_pack_sync(&client,&log,root,&manifest,repair,&Default::default(),None,&cancel,|_|{}).await.unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(),user_edit);

    fs::write(&target, r#"{"ui":{"scale":3,"lang":"be"},"music":false}"#).unwrap();
    let plan=plan_pack_sync(root,&manifest,true,&cancel,|_|{}).await.unwrap();
    assert_eq!(plan.to_download.len(),1);
    let repair=plan_pack_repair(root,&manifest,&cancel,|_|{}).await.unwrap();
    assert_eq!(repair.to_download.len(),1);
    stage();
    apply_pack_sync(&client,&log,root,&manifest,repair,&Default::default(),None,&cancel,|_|{}).await.unwrap();
    assert_eq!(data(),serde_json::json!({"ui":{"scale":2,"lang":"be"},"music":false}));
    manifest.files[0].policy.as_mut().unwrap().keys.push("ui.lang".into());
    let plan=plan_pack_sync(root,&manifest,true,&cancel,|_|{}).await.unwrap();
    assert_eq!(plan.to_download.len(),1,"a new author policy must be applied");
}
