use crate::catalog_service::parse_and_validate_manifest;
use crate::error::CancelToken;
use crate::game_launcher::{
    build_extra_jvm_args, build_launch_arguments, parse_jvm_args, supports_legacy_server_arg,
    supports_quick_play, YggdrasilLaunchAuth,
};
use crate::github::{parse_repo_input, raw_url};
use crate::launcher_updater::{
    compare_semver, parse_sha256_digest, select_launcher_asset, GitHubReleaseAsset,
};
use crate::mc_version::{LibraryInfo, LoggingClient, LoggingClientFile, ResolvedVersion};
use crate::minecraft_installer::PreparedRuntime;
use crate::pack_updater::{
    local_manifest_path, plan_pack_sync, state_file_path, ManagedFileRecord, PackInstanceState,
    PROTECTED_USER_GLOBS,
};
use crate::paths::{check_relative_path, matches_any, LAUNCHER_META_DIR};
use crate::storage::{compute_default_memory_mb, offline_uuid_from_name, validate_nickname};
use crate::types::{
    ConflictKind, FileMode, InstallMode, JavaInfoView, Loader, ManifestFile, ManifestFileSource,
    ManifestJson, Profile, Resolution,
};
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    hex::encode(h.finalize())
}

#[test]
fn paths_security_and_globs() {
    assert!(check_relative_path("mods/sodium.jar").is_none());
    assert!(check_relative_path("config/jade/jade.json").is_none());
    assert!(check_relative_path("../secret.txt").is_some());
    assert!(check_relative_path("mods\\sodium.jar").is_some());
    assert!(check_relative_path("/etc/passwd").is_some());
    assert!(check_relative_path("C:foo.txt").is_some());
    assert!(check_relative_path("mods/CON.txt").is_some());
    assert!(check_relative_path(".abilauncher/state.json").is_some());
    assert!(check_relative_path("mods/file.").is_some());

    assert!(matches_any("saves/world/level.dat", PROTECTED_USER_GLOBS));
    assert!(matches_any("options.txt", PROTECTED_USER_GLOBS));
    assert!(matches_any(".abilauncher/state.json", PROTECTED_USER_GLOBS));
    assert!(!matches_any("mods/create.jar", PROTECTED_USER_GLOBS));
}

#[test]
fn github_repo_parsing_and_raw_urls() {
    let r1 = parse_repo_input("AbiBok89/abi_tfg", None).unwrap();
    assert_eq!(r1.repo, "AbiBok89/abi_tfg");
    assert_eq!(r1.branch, "main");
    assert_eq!(r1.path, "ForLauncher/pack.json");

    let r2 = parse_repo_input("https://github.com/AbiBok89/abi_tfg/tree/release-1", None).unwrap();
    assert_eq!(r2.repo, "AbiBok89/abi_tfg");
    assert_eq!(r2.branch, "release-1");

    assert!(parse_repo_input("http://github.com/a/b", None).is_err());
    assert!(parse_repo_input("https://evil.com/a/b", None).is_err());
    assert!(parse_repo_input("AbiBok89/../b", None).is_err());

    let url = raw_url("AbiBok89/abi_tfg", "main", "ForLauncher/pack.json").unwrap();
    assert_eq!(
        url,
        "https://raw.githubusercontent.com/AbiBok89/abi_tfg/main/ForLauncher/pack.json"
    );
}

#[test]
fn storage_defaults_memory_and_offline_uuid() {
    assert_eq!(compute_default_memory_mb(16384), 8192);
    assert_eq!(compute_default_memory_mb(10240), 8192);
    assert_eq!(compute_default_memory_mb(8192), 7168);
    assert_eq!(compute_default_memory_mb(2048), 2048);

    let u1 = offline_uuid_from_name("AbiBok");
    let u2 = offline_uuid_from_name("AbiBok");
    assert_eq!(u1, u2);
    assert_eq!(u1.len(), 36);
    assert_eq!(&u1[14..15], "3"); // UUID v3 nibble

    assert!(validate_nickname("Abi_Bok89").is_ok());
    assert!(validate_nickname("ab").is_err());
    assert!(validate_nickname("ИмяНаРусском").is_err());
}

#[test]
fn catalog_manifest_validation_checks() {
    let h = sha256_hex(b"hello");
    let valid_json = format!(
        r#"{{
          "schemaVersion": 1,
          "packId": "tfg-modern",
          "version": "0.13.18.1",
          "minecraft": "1.20.1",
          "loader": {{ "type": "forge", "version": "47.4.13" }},
          "archives": [
            {{ "id": "mods", "url": "https://github.com/AbiBok89/abi_tfg/releases/download/v1/mods.zip", "size": 123, "sha256": "{h}" }}
          ],
          "files": [
            {{ "path": "mods/a.jar", "size": 5, "sha256": "{h}", "mode": "managed", "required": true, "source": {{ "archive": "mods", "entry": "a.jar" }} }},
            {{ "path": "config/c.cfg", "size": 5, "sha256": "{h}", "url": "https://raw.githubusercontent.com/AbiBok89/abi_tfg/main/c.cfg" }}
          ]
        }}"#
    );
    let parsed = parse_and_validate_manifest(&valid_json).unwrap();
    assert_eq!(parsed.files.len(), 2);
    assert_eq!(
        parsed.loader,
        Loader::Forge {
            version: "47.4.13".to_string()
        }
    );

    // Дубликат с разным регистром
    let dup = format!(
        r#"{{
          "schemaVersion": 1, "packId": "x", "version": "1", "minecraft": "1.20.1",
          "loader": {{ "type": "vanilla" }},
          "files": [
            {{ "path": "mods/A.jar", "size": 5, "sha256": "{h}", "url": "https://raw.githubusercontent.com/a/b/main/A.jar" }},
            {{ "path": "mods/a.jar", "size": 5, "sha256": "{h}", "url": "https://raw.githubusercontent.com/a/b/main/a.jar" }}
          ]
        }}"#
    );
    assert!(parse_and_validate_manifest(&dup).is_err());

    // Запрещённый хост
    let bad_host = format!(
        r#"{{
          "schemaVersion": 1, "packId": "x", "version": "1", "minecraft": "1.20.1",
          "loader": {{ "type": "vanilla" }},
          "files": [
            {{ "path": "mods/a.jar", "size": 5, "sha256": "{h}", "url": "https://evil.example.com/a.jar" }}
          ]
        }}"#
    );
    assert!(parse_and_validate_manifest(&bad_host).is_err());
}

#[test]
fn mc_version_maven_and_jvm_args() {
    let info1 = LibraryInfo::resolve("net.minecraftforge:forge:1.20.1-47.4.13:universal");
    assert_eq!(
        info1.path,
        "net/minecraftforge/forge/1.20.1-47.4.13/forge-1.20.1-47.4.13-universal.jar"
    );

    let info2 = LibraryInfo::resolve("net.minecraft:client:1.20.1:mappings@txt");
    assert_eq!(
        info2.path,
        "net/minecraft/client/1.20.1/client-1.20.1-mappings.txt"
    );

    let parsed = parse_jvm_args(Some(r#"-Dfoo="hello world" -javaagent:C:\Apps\agent.jar -XX:+UseZGC"#));
    assert_eq!(
        parsed,
        vec![
            "-Dfoo=hello world",
            r"-javaagent:C:\Apps\agent.jar",
            "-XX:+UseZGC"
        ]
    );

    let defaults = build_extra_jvm_args(Some(""), Path::new("/tmp/shared"));
    assert!(defaults.iter().any(|a| a == "-XX:+UseG1GC"));
    assert!(defaults.iter().any(|a| a.starts_with("-DlibraryDirectory=")));

    let custom_zgc = build_extra_jvm_args(Some("-XX:+UseZGC"), Path::new("/tmp/shared"));
    assert!(!custom_zgc.iter().any(|a| a == "-XX:+UseG1GC"));
    assert!(custom_zgc.iter().any(|a| a == "-XX:+UseZGC"));

    assert!(supports_quick_play("1.20.1"));
    assert!(supports_quick_play("1.21.4"));
    assert!(!supports_quick_play("1.19.2"));
    assert!(supports_legacy_server_arg("1.12.2"));
    assert!(!supports_legacy_server_arg("1.5.2"));
}

#[test]
fn launcher_updater_semver_and_assets() {
    assert_eq!(compare_semver("0.2.0", "0.1.1"), Ordering::Greater);
    assert_eq!(compare_semver("v0.2.0", "0.2.0"), Ordering::Equal);
    assert_eq!(compare_semver("0.2.0", "0.2.0-beta.1"), Ordering::Greater);
    assert!(parse_sha256_digest(Some(&format!("sha256:{}", "a".repeat(64)))).is_some());
    assert!(parse_sha256_digest(Some("sha256:bad")).is_none());

    let assets = vec![
        GitHubReleaseAsset {
            name: "AbiLauncher-0.2.0-win-x64.exe".to_string(),
            size: 9_000_000,
            browser_download_url: "https://github.com/AbiBok89/Abi_Launcher/releases/download/v0.2.0/AbiLauncher-0.2.0-win-x64.exe".to_string(),
            digest: None,
        },
        GitHubReleaseAsset {
            name: "AbiLauncher-0.2.0-win-x64-portable.exe".to_string(),
            size: 8_000_000,
            browser_download_url: "https://github.com/AbiBok89/Abi_Launcher/releases/download/v0.2.0/AbiLauncher-0.2.0-win-x64-portable.exe".to_string(),
            digest: None,
        },
    ];
    let p = select_launcher_asset(&assets, "windows", "x86_64", InstallMode::Portable).unwrap();
    assert_eq!(p.name, "AbiLauncher-0.2.0-win-x64-portable.exe");
    let inst = select_launcher_asset(&assets, "windows", "x86_64", InstallMode::Installer).unwrap();
    assert_eq!(inst.name, "AbiLauncher-0.2.0-win-x64.exe");

    let standalone_assets = vec![GitHubReleaseAsset {
        name: "AbiLauncher.exe".to_string(),
        size: 8_500_000,
        browser_download_url:
            "https://github.com/AbiBok89/Abi_Launcher/releases/download/v0.4.1/AbiLauncher.exe"
                .to_string(),
        digest: None,
    }];
    let standalone_p =
        select_launcher_asset(&standalone_assets, "windows", "x86_64", InstallMode::Portable)
            .unwrap();
    assert_eq!(standalone_p.name, "AbiLauncher.exe");
    for (name, url) in [
        ("AbiLauncher.exe", "https://github.com/example/other/releases/download/v0.6.2/AbiLauncher.exe"),
        ("AbiLauncher.exe", "https://github.com/AbiBok89/Abi_Launcher/releases/download/v0.6.2/other.exe"),
        ("other.exe", "https://github.com/AbiBok89/Abi_Launcher/releases/download/v0.6.2/other.exe"),
        ("AbiLauncher-0.6.2-x64-setup.exe", "https://github.com/AbiBok89/Abi_Launcher/releases/download/v0.6.2/AbiLauncher-0.6.2-x64-setup.exe"),
    ] {
        let candidate = GitHubReleaseAsset {
            name: name.into(), browser_download_url: url.into(),
            size: 123, digest: Some(format!("sha256:{}", "a".repeat(64))),
        };
        assert!(select_launcher_asset(&[candidate], "windows", "x86_64", InstallMode::Portable).is_none());
    }

    assert!(select_launcher_asset(&standalone_assets, "windows", "x86_64", InstallMode::Installer).is_none());
    let mut mixed = standalone_assets;
    mixed.push(GitHubReleaseAsset {
        name: "AbiLauncher-0.6.0-x64-setup.exe".into(),
        size: 3_000_000,
        browser_download_url: "https://github.com/AbiBok89/Abi_Launcher/releases/download/v0.6.0/AbiLauncher-0.6.0-x64-setup.exe".into(),
        digest: None,
    });
    for _ in 0..2 {
        assert_eq!(select_launcher_asset(&mixed, "windows", "x86_64", InstallMode::Installer).unwrap().name, "AbiLauncher-0.6.0-x64-setup.exe");
        assert_eq!(select_launcher_asset(&mixed, "windows", "x86_64", InstallMode::Portable).unwrap().name, "AbiLauncher.exe");
        mixed.reverse();
    }
    let linux_assets = vec![
        GitHubReleaseAsset {
            name: "AbiLauncher.exe".to_string(),
            size: 6_900_000,
            browser_download_url:
                "https://github.com/AbiBok89/Abi_Launcher/releases/download/v0.4.3/AbiLauncher.exe"
                    .to_string(),
            digest: None,
        },
        GitHubReleaseAsset {
            name: "AbiLauncher-linux-x86_64.AppImage".to_string(),
            size: 85_000_000,
            browser_download_url:
                "https://github.com/AbiBok89/Abi_Launcher/releases/download/v0.4.3/AbiLauncher-linux-x86_64.AppImage"
                    .to_string(),
            digest: None,
        },
    ];
    let linux_p =
        select_launcher_asset(&linux_assets, "linux", "x86_64", InstallMode::Portable).unwrap();
    assert_eq!(linux_p.name, "AbiLauncher-linux-x86_64.AppImage");
}

#[tokio::test]
async fn auth_config_migrates_legacy_domain_to_abiclub() {
    let dir = std::env::temp_dir().join(format!(
        "abi-launcher-test-authcfg-{}",
        std::process::id()
    ));
    let _ = tokio::fs::remove_dir_all(&dir).await;
    tokio::fs::create_dir_all(&dir).await.unwrap();

    let cfg_path = dir.join("auth_config.json");
    let legacy = serde_json::json!({
        "siteUrl": "https://hm575903.webhm.cloud",
        "yggdrasilUrl": "https://hm575903.webhm.cloud/api/yggdrasil"
    });
    tokio::fs::write(&cfg_path, serde_json::to_vec_pretty(&legacy).unwrap())
        .await
        .unwrap();

    let loaded = crate::auth_config::load_auth_config(&dir).await;
    assert_eq!(loaded.site_url, "https://abiclub.of.by");
    assert_eq!(loaded.yggdrasil_url, "https://abiclub.of.by/api/yggdrasil");
    assert_eq!(
        loaded.proxy_site_url.as_deref(),
        Some("https://eu.abiclub.of.by")
    );

    let persisted: crate::auth_config::AuthConfig =
        serde_json::from_slice(&tokio::fs::read(&cfg_path).await.unwrap()).unwrap();
    assert_eq!(persisted.site_url, "https://abiclub.of.by");
    assert_eq!(
        persisted.proxy_site_url.as_deref(),
        Some("https://eu.abiclub.of.by")
    );

    let _ = tokio::fs::remove_dir_all(&dir).await;
}

#[tokio::test]
async fn pack_updater_plan_conflicts_and_extra_mods() {
    let base = std::env::temp_dir().join(format!("abi_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("mods")).unwrap();
    std::fs::create_dir_all(base.join("config")).unwrap();
    std::fs::create_dir_all(base.join("saves/world")).unwrap();
    std::fs::create_dir_all(base.join(LAUNCHER_META_DIR)).unwrap();

    let mod_orig = b"original-mod";
    let mod_edited = b"edited-mod";
    let cfg_orig = b"cfg-v1";
    let cfg_v2 = b"cfg-v2";
    let obsolete_bytes = b"old-mod";

    std::fs::write(base.join("mods/req.jar"), mod_edited).unwrap();
    std::fs::write(base.join("mods/player-addon.jar"), b"user").unwrap();
    std::fs::write(base.join("mods/obsolete.jar"), obsolete_bytes).unwrap();
    std::fs::write(base.join("config/user.txt"), b"custom").unwrap();
    std::fs::write(base.join("saves/world/level.dat"), b"save").unwrap();

    let mut prev_managed = HashMap::new();
    prev_managed.insert(
        "mods/req.jar".to_string(),
        ManagedFileRecord {
            sha256: sha256_hex(mod_orig),
            size: mod_orig.len() as u64,
            mtime_ms: 1.0,
            mode: FileMode::Managed,
            kept_by_user: None,
            target_sha256: None,
            merge_keys_sha256: None,
        },
    );
    prev_managed.insert(
        "mods/obsolete.jar".to_string(),
        ManagedFileRecord {
            sha256: sha256_hex(obsolete_bytes),
            size: obsolete_bytes.len() as u64,
            mtime_ms: 1.0,
            mode: FileMode::Managed,
            kept_by_user: None,
            target_sha256: None,
            merge_keys_sha256: None,
        },
    );
    prev_managed.insert(
        "config/user.txt".to_string(),
        ManagedFileRecord {
            sha256: sha256_hex(cfg_orig),
            size: cfg_orig.len() as u64,
            mtime_ms: 1.0,
            mode: FileMode::Initial,
            kept_by_user: None,
            target_sha256: None,
            merge_keys_sha256: None,
        },
    );

    let state = PackInstanceState {
        schema_version: 1,
        pack_id: "tfg-modern".to_string(),
        version: "0.13.18.0".to_string(),
        updated_at: "2026-11-18T00:00:00Z".to_string(),
        managed: prev_managed,
    };
    std::fs::write(
        state_file_path(&base),
        serde_json::to_string(&state).unwrap(),
    )
    .unwrap();
    let _ = local_manifest_path(&base);

    let manifest = ManifestJson {
        schema_version: 1,
        pack_id: "tfg-modern".to_string(),
        version: "0.13.18.1".to_string(),
        created_at: None,
        minecraft: "1.20.1".to_string(),
        loader: Loader::Forge {
            version: "47.4.13".to_string(),
        },
        java: None,
        archives: Vec::new(),
        files: vec![
            ManifestFile {
                policy: None,
                path: "mods/req.jar".to_string(),
                size: mod_orig.len() as u64,
                sha256: sha256_hex(mod_orig),
                mode: FileMode::Managed,
                required: true,
                source: ManifestFileSource::Url {
                    url: "https://github.com/AbiBok89/abi_tfg/releases/download/v1/req.jar"
                        .to_string(),
                },
            },
            ManifestFile {
                policy: None,
                path: "mods/new.jar".to_string(),
                size: 3,
                sha256: sha256_hex(b"new"),
                mode: FileMode::Managed,
                required: true,
                source: ManifestFileSource::Url {
                    url: "https://github.com/AbiBok89/abi_tfg/releases/download/v1/new.jar"
                        .to_string(),
                },
            },
            ManifestFile {
                policy: None,
                path: "config/user.txt".to_string(),
                size: cfg_v2.len() as u64,
                sha256: sha256_hex(cfg_v2),
                mode: FileMode::Initial,
                required: false,
                source: ManifestFileSource::Url {
                    url: "https://raw.githubusercontent.com/AbiBok89/abi_tfg/main/config/user.txt"
                        .to_string(),
                },
            },
        ],
    };

    let cancel = CancelToken::new();
    let plan = plan_pack_sync(&base, &manifest, true, &cancel, |_| {})
        .await
        .unwrap();

    assert_eq!(plan.to_download.len(), 1);
    assert_eq!(plan.to_download[0].path, "mods/new.jar");
    assert_eq!(plan.to_delete, vec!["mods/obsolete.jar".to_string()]);
    assert_eq!(plan.conflicts.len(), 1);
    assert_eq!(plan.conflicts[0].path, "mods/req.jar");
    assert_eq!(plan.conflicts[0].kind, ConflictKind::Modified);
    assert!(!plan.conflicts[0].can_keep); // required managed mod -> can_keep == false
    assert!(!plan.warnings.is_empty()); // extra player-addon.jar warning

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn forge_launch_args_use_minecraft_version_in_ignore_list_and_full_id_in_game_args() {
    let runtime = PreparedRuntime {
        resolved: ResolvedVersion {
            id: "1.20.1-forge-47.4.13".to_string(),
            minecraft_version: "1.20.1".to_string(),
            main_class: "cpw.mods.bootstraplauncher.BootstrapLauncher".to_string(),
            version_type: "release".to_string(),
            assets: "5".to_string(),
            asset_index: None,
            downloads: HashMap::new(),
            libraries: Vec::new(),
            jvm_args: vec![
                serde_json::json!("-DignoreList=client-extra,fmlcore,forge-,${version_name}.jar"),
                serde_json::json!("-DlibraryDirectory=${library_directory}"),
                serde_json::json!("-cp"),
                serde_json::json!("${classpath}"),
            ],
            game_args: vec![
                serde_json::json!("--version"),
                serde_json::json!("${version_name}"),
                serde_json::json!("--gameDir"),
                serde_json::json!("${game_directory}"),
            ],
            legacy_args: None,
            logging: Some(LoggingClient {
                argument: "-Dlog4j.configurationFile=${path}".to_string(),
                file: LoggingClientFile {
                    id: "client-1.12.xml".to_string(),
                    sha1: String::new(),
                    size: 0,
                    url: String::new(),
                },
            }),
            java_major: Some(17),
        },
        java: JavaInfoView {
            path: "E:/Games/Sborki/runtimes/java-17/bin/java.exe".to_string(),
            version: "17.0.15".to_string(),
            major_version: 17,
            managed: true,
        },
        shared_dir: Path::new("E:/Games/Sborki/shared").to_path_buf(),
        version_id: "1.20.1-forge-47.4.13".to_string(),
    };

    let profile = Profile {
        id: "p1".to_string(),
        name: "PlayerOne".to_string(),
        uuid: "e2a6ed12-cd91-3221-b5be-a3304b8f74fe".to_string(),
        created_at: "2026-11-18T00:00:00Z".to_string(),
    };
    let resolution = Resolution {
        width: 1280,
        height: 720,
        fullscreen: false,
    };

    let args = build_launch_arguments(
        &runtime,
        Path::new("E:/Games/Sborki/instances/tfg"),
        Path::new("E:/Games/Sborki/shared/versions/1.20.1-forge-47.4.13/natives"),
        &profile,
        8192,
        &resolution,
        None,
        None,
        false,
        "0.2.1",
        None,
    );

    assert!(args.contains(&"-DignoreList=client-extra,fmlcore,forge-,1.20.1.jar".to_string()));
    assert!(!args.iter().any(|a| a.contains("1.20.1-forge-47.4.13.jar")));
    assert_eq!(
        args.iter().filter(|a| a.starts_with("-DlibraryDirectory=")).count(),
        1
    );

    let ver_pos = args.iter().position(|a| a == "--version").unwrap();
    assert_eq!(args[ver_pos + 1], "1.20.1-forge-47.4.13");

    let log_arg = args
        .iter()
        .find(|a| a.starts_with("-Dlog4j.configurationFile="))
        .unwrap();
    #[cfg(windows)]
    assert!(!log_arg.contains('/'), "Log4j path on Windows must use native separators: {log_arg}");
    assert!(log_arg.ends_with("client-1.12.xml"));

    let server = crate::types::ServerRef {
        name: "Test".into(), host: "mc.example.test".into(), port: Some(25570),
    };
    let run = |version: &str, join, target: Option<&crate::types::ServerRef>| {
        let mut rt = runtime.clone();
        rt.resolved.minecraft_version = version.to_owned();
        build_launch_arguments(&rt, Path::new("instance"), Path::new("natives"),
            &profile, 4096, &resolution, None, target, join, "0.5.1", None)
    };
    for options in [run("1.20.1", false, Some(&server)), run("1.20.1", true, None),
                    run("1.19.4", false, Some(&server))] {
        assert!(!options.iter().any(|v| v.contains("mc.example.test") || v == "--server"
            || v == "--port" || v == "--quickPlayMultiplayer"));
    }
    assert!(run("1.20.1", true, Some(&server))
        .ends_with(&["--quickPlayMultiplayer".into(), "mc.example.test:25570".into()]));
    assert!(run("1.19.4", true, Some(&server))
        .ends_with(&["--server".into(), "mc.example.test".into(), "--port".into(), "25570".into()]));
}

#[tokio::test]
async fn preserves_map_voice_and_existing_servers_and_installs_missing_servers() {
    let dir = std::env::temp_dir().join(format!(
        "abi-launcher-test-map-voice-{}",
        std::process::id()
    ));
    let _ = tokio::fs::remove_dir_all(&dir).await;
    tokio::fs::create_dir_all(dir.join("config/voicechat"))
        .await
        .unwrap();
    tokio::fs::create_dir_all(dir.join("config/xaero/minimap"))
        .await
        .unwrap();

    // Настройки игрока уже изменены на диске
    tokio::fs::write(
        dir.join("config/voicechat/voicechat-client.properties"),
        b"microphone=MyMic\nvolume=1.5\n",
    )
    .await
    .unwrap();
    tokio::fs::write(
        dir.join("config/xaero/minimap/config.txt"),
        b"minimapSize:250\n",
    )
    .await
    .unwrap();
    tokio::fs::write(dir.join("servers.dat"), b"old-servers-data")
        .await
        .unwrap();

    let new_voice = b"microphone=Default\n";
    let new_xaero = b"minimapSize:100\n";
    let new_servers = b"updated-servers-v2";

    // Даже если старый манифест пометил конфиги карты и voicechat как managed,
    // лаунчер должен сохранить пользовательские файлы без конфликтов,
    // включая существующий список серверов. Отсутствующий список установится.
    let manifest = ManifestJson {
        schema_version: 1,
        pack_id: "test-pack".to_string(),
        version: "2.0.0".to_string(),
        minecraft: "1.20.1".to_string(),
        loader: Loader::Vanilla,
        java: None,
        created_at: None,
        archives: Vec::new(),
        files: vec![
            ManifestFile {
                policy: None,
                path: "config/voicechat/voicechat-client.properties".to_string(),
                size: new_voice.len() as u64,
                sha256: sha256_hex(new_voice),
                mode: FileMode::Managed,
                required: true,
                source: ManifestFileSource::Url {
                    url: "https://raw.githubusercontent.com/a/b/main/v".to_string(),
                },
            },
            ManifestFile {
                policy: None,
                path: "config/xaero/minimap/config.txt".to_string(),
                size: new_xaero.len() as u64,
                sha256: sha256_hex(new_xaero),
                mode: FileMode::Managed,
                required: true,
                source: ManifestFileSource::Url {
                    url: "https://raw.githubusercontent.com/a/b/main/x".to_string(),
                },
            },
            ManifestFile {
                policy: None,
                path: "servers.dat".to_string(),
                size: new_servers.len() as u64,
                sha256: sha256_hex(new_servers),
                mode: FileMode::Managed,
                required: true,
                source: ManifestFileSource::Url {
                    url: "https://raw.githubusercontent.com/a/b/main/servers.dat".to_string(),
                },
            },
        ],
    };

    let cancel = CancelToken::new();
    let plan = plan_pack_sync(&dir, &manifest, true, &cancel, |_| {})
        .await
        .unwrap();

    assert!(
        plan.conflicts.is_empty(),
        "Настройки карты, voicechat и servers.dat не должны вызывать конфликтов: {:?}",
        plan.conflicts
    );
    assert!(plan.to_download.is_empty());
    assert_eq!(tokio::fs::read(dir.join("servers.dat")).await.unwrap(), b"old-servers-data");
    tokio::fs::remove_file(dir.join("servers.dat")).await.unwrap();
    let missing = plan_pack_sync(&dir, &manifest, true, &cancel, |_| {}).await.unwrap();
    assert_eq!(missing.to_download.len(), 1);
    assert_eq!(missing.to_download[0].path, "servers.dat");

    let def = crate::storage::default_settings(&dir);
    assert!(!def.auto_join_server);
    assert!(def.resizable_window);
    assert!(def.auto_check_launcher_updates);
    assert_eq!(std::path::Path::new(&def.install_dir), dir.join("gamedata"));

    let _ = tokio::fs::remove_dir_all(&dir).await;
}

fn push_nbt_string(out: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    out.extend_from_slice(&(bytes.len() as u16).to_be_bytes());
    out.extend_from_slice(bytes);
}

#[tokio::test]
async fn servers_dat_extracts_only_abiclub_and_ping_enforces_domain() {
    use crate::server_ping::{
        default_pack_server, extract_allowed_server_from_servers_dat, is_allowed_server_host,
        ping_minecraft_server,
    };

    assert!(is_allowed_server_host("tfg.abiclub.of.by"));
    assert!(is_allowed_server_host("ANY.ABICLUB.OF.BY."));
    assert!(!is_allowed_server_host("abibok.20tps.ru"));
    assert!(!is_allowed_server_host("slavka.skuf.club"));
    assert!(!is_allowed_server_host("abiclub.of.by"));
    assert!(!is_allowed_server_host("fakeabiclub.of.by"));

    assert_eq!(
        default_pack_server("tfg-modern").map(|s| s.host),
        Some("tfg.abiclub.of.by".to_string())
    );
    assert_eq!(
        default_pack_server("sky-greg").map(|s| s.host),
        Some("any.abiclub.of.by".to_string())
    );

    // Собираем валидный несжатый NBT servers.dat с двумя серверами:
    // 1) Старый домен -> abibok.20tps.ru (должен быть пропущен)
    // 2) Новый прокси -> tfg.abiclub.of.by:25577 (должен быть выбран)
    let mut nbt = Vec::new();
    nbt.push(0x0a); // TAG_Compound root
    push_nbt_string(&mut nbt, "");
    nbt.push(0x09); // TAG_List "servers"
    push_nbt_string(&mut nbt, "servers");
    nbt.push(0x0a); // elem type TAG_Compound
    nbt.extend_from_slice(&2i32.to_be_bytes());

    // Entry 1
    nbt.push(0x01); // TAG_Byte hidden
    push_nbt_string(&mut nbt, "hidden");
    nbt.push(0);
    nbt.push(0x08); // TAG_String ip
    push_nbt_string(&mut nbt, "ip");
    push_nbt_string(&mut nbt, "abibok.20tps.ru");
    nbt.push(0x08); // TAG_String name
    push_nbt_string(&mut nbt, "name");
    push_nbt_string(&mut nbt, "Старый");
    nbt.push(0x00);

    // Entry 2
    nbt.push(0x01); // TAG_Byte hidden
    push_nbt_string(&mut nbt, "hidden");
    nbt.push(0);
    nbt.push(0x08); // TAG_String ip
    push_nbt_string(&mut nbt, "ip");
    push_nbt_string(&mut nbt, "tfg.abiclub.of.by:25577");
    nbt.push(0x08); // TAG_String name
    push_nbt_string(&mut nbt, "name");
    push_nbt_string(&mut nbt, "Прокси");
    nbt.push(0x00);

    nbt.push(0x00); // root end

    let parsed = extract_allowed_server_from_servers_dat(&nbt).unwrap();
    assert_eq!(parsed.name, "Прокси");
    assert_eq!(parsed.host, "tfg.abiclub.of.by");
    assert_eq!(parsed.port, Some(25577));

    // Пинг не-*.abiclub.of.by хоста должен отклоняться сразу без сети
    let blocked = ping_minecraft_server("abibok.20tps.ru", None, 200).await;
    assert!(!blocked.online);
    assert!(blocked.error.unwrap_or_default().contains("abiclub.of.by"));

    // Заглушка Anycast-прокси (HM Proxy / Сервер недоступен) при 0 игроках считается офлайном
    assert!(crate::server_ping::is_proxy_offline_stub(
        Some("HM Proxy"),
        Some("Сервер недоступен"),
        Some(0)
    ));
    assert!(!crate::server_ping::is_proxy_offline_stub(
        Some("1.20.1"),
        Some("Sky Greg Server"),
        Some(0)
    ));
    assert!(!crate::server_ping::is_proxy_offline_stub(
        Some("HM Proxy"),
        Some("Сервер недоступен"),
        Some(3)
    ));
}

#[test]
fn yggdrasil_launch_args_prepend_javaagent_and_real_tokens() {
    let runtime = PreparedRuntime {
        shared_dir: PathBuf::from("E:/Games/Sborki/shared"),
        version_id: "1.20.1-forge-47.4.13".to_string(),
        resolved: ResolvedVersion {
            id: "1.20.1-forge-47.4.13".to_string(),
            minecraft_version: "1.20.1".to_string(),
            version_type: "release".to_string(),
            main_class: "cpw.mods.bootstraplauncher.BootstrapLauncher".to_string(),
            assets: "5".to_string(),
            asset_index: None,
            downloads: HashMap::new(),
            libraries: vec![],
            jvm_args: vec![],
            game_args: vec![],
            legacy_args: Some(
                "--username ${auth_player_name} --uuid ${auth_uuid} --accessToken ${auth_access_token} --userType ${user_type}".to_string(),
            ),
            logging: None,
            java_major: Some(17),
        },
        java: JavaInfoView {
            path: "C:/Java/bin/javaw.exe".to_string(),
            major_version: 17,
            version: "17.0.10".to_string(),
            managed: true,
        },
    };
    let profile = Profile {
        id: "id1".to_string(),
        name: "AbiBok".to_string(),
        uuid: "e2a6ed124c1b302a90e7b63761b12345".to_string(),
        created_at: String::new(),
    };
    let resolution = Resolution {
        width: 1280,
        height: 720,
        fullscreen: false,
    };
    let args = build_launch_arguments(
        &runtime,
        Path::new("E:/Games/Sborki/instances/tfg"),
        Path::new("E:/Games/Sborki/shared/natives"),
        &profile,
        4096,
        &resolution,
        None,
        None,
        false,
        "0.3.6",
        Some(YggdrasilLaunchAuth {
            access_token: "secret-access-token-123",
            authlib_injector_path: Path::new("E:/Games/My Launcher/shared/authlib-injector.jar"),
            yggdrasil_url: "http://localhost:3000/api/yggdrasil",
        }),
    );

    assert!(
        args[0].starts_with("-javaagent:") && args[0].ends_with("=http://localhost:3000/api/yggdrasil"),
        "Первый аргумент JVM должен быть -javaagent, получено: {}",
        args[0]
    );
    let token_pos = args.iter().position(|a| a == "--accessToken").unwrap();
    assert_eq!(args[token_pos + 1], "secret-access-token-123");
    let utype_pos = args.iter().position(|a| a == "--userType").unwrap();
    assert_eq!(args[utype_pos + 1], "mojang");
    let user_pos = args.iter().position(|a| a == "--username").unwrap();
    assert_eq!(args[user_pos + 1], "AbiBok");
}

#[tokio::test]
async fn auth_config_effective_fallback_ip_rules() {
    use crate::auth_config::{AuthConfig, DEFAULT_FALLBACK_IP, DEFAULT_PROXY_SITE_URL};

    let def = AuthConfig::default();
    assert_eq!(
        def.effective_fallback_ip().map(|ip| ip.to_string()),
        Some(DEFAULT_FALLBACK_IP.to_string())
    );
    assert_eq!(
        def.effective_proxy_site_url().as_deref(),
        Some(DEFAULT_PROXY_SITE_URL)
    );

    let local_cfg = AuthConfig {
        site_url: "http://localhost:3000".to_string(),
        yggdrasil_url: "http://localhost:3000/api/yggdrasil".to_string(),
        fallback_ip: Some(DEFAULT_FALLBACK_IP.to_string()),
        proxy_site_url: Some(DEFAULT_PROXY_SITE_URL.to_string()),
    };
    assert_eq!(local_cfg.effective_fallback_ip(), None);
    assert_eq!(local_cfg.effective_proxy_site_url(), None);

    let no_fb = AuthConfig {
        site_url: "https://abiclub.of.by".to_string(),
        yggdrasil_url: "https://abiclub.of.by/api/yggdrasil".to_string(),
        fallback_ip: None,
        proxy_site_url: None,
    };
    assert_eq!(no_fb.effective_fallback_ip(), None);
    assert_eq!(no_fb.effective_proxy_site_url(), None);
}

#[tokio::test]
async fn yggdrasil_multi_account_migration_limit_switch_and_logout() {
    use crate::auth_config::{AuthConfig, AuthEndpointResolver};
    use crate::log::AppLogger;
    use crate::yggdrasil_auth::{AuthSession, YggdrasilAuthStore, MAX_SAVED_ACCOUNTS};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let dir = std::env::temp_dir().join(format!(
        "abi-launcher-test-multiauth-{}",
        std::process::id()
    ));
    let _ = tokio::fs::remove_dir_all(&dir).await;
    tokio::fs::create_dir_all(&dir).await.unwrap();

    // 1. Проверяем миграцию auth_session.json -> auth_sessions.json
    let legacy = AuthSession {
        username: "LegacyUser".to_string(),
        uuid: "11111111111111111111111111111111".to_string(),
        access_token: "legacy-tok".to_string(),
        client_token: "legacy-client".to_string(),
        site_url: "http://127.0.0.1".to_string(),
        yggdrasil_url: "http://127.0.0.1/api/yggdrasil".to_string(),
        expired: false,
    };
    let legacy_path = dir.join("auth_session.json");
    tokio::fs::write(&legacy_path, serde_json::to_vec(&legacy).unwrap())
        .await
        .unwrap();

    let store = YggdrasilAuthStore::new(dir.clone());
    let migrated = store.get_state().await;
    assert_eq!(migrated.accounts.len(), 1);
    assert_eq!(migrated.accounts[0].username, "LegacyUser");
    assert_eq!(
        migrated.active_uuid.as_deref(),
        Some("11111111111111111111111111111111")
    );
    assert!(dir.join("auth_sessions.json").exists());
    assert!(!legacy_path.exists());

    // 2. Поднимаем локальный mock Yggdrasil HTTP сервер для проверки login / switch / logout
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv_handle = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first_line = req.lines().next().unwrap_or("");
                let body_str = req.split("\r\n\r\n").nth(1).unwrap_or("");

                let (status_line, content_type, resp_body) = if first_line.starts_with("GET /api/yggdrasil ") {
                    (
                        "HTTP/1.1 200 OK",
                        "application/json",
                        r#"{"signaturePublickey":"MOCK_KEY"}"#.to_string(),
                    )
                } else if first_line.contains("/authserver/authenticate") {
                    let parsed: serde_json::Value =
                        serde_json::from_str(body_str.trim_end_matches('\0')).unwrap_or_default();
                    let uname = parsed["username"].as_str().unwrap_or("User");
                    let ctok = parsed["clientToken"].as_str().unwrap_or("ctok");
                    let uuid = match uname {
                        "UserTwo" => "22222222222222222222222222222222",
                        "UserThree" => "33333333333333333333333333333333",
                        "UserFour" => "44444444444444444444444444444444",
                        _ => "11111111111111111111111111111111",
                    };
                    (
                        "HTTP/1.1 200 OK",
                        "application/json",
                        serde_json::json!({
                            "accessToken": format!("tok-{uname}"),
                            "clientToken": ctok,
                            "selectedProfile": { "id": uuid, "name": uname }
                        })
                        .to_string(),
                    )
                } else {
                    ("HTTP/1.1 204 No Content", "application/json", String::new())
                };

                let reply = if resp_body.is_empty() {
                    format!("{status_line}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                } else {
                    format!(
                        "{status_line}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                        resp_body.len()
                    )
                };
                let _ = sock.write_all(reply.as_bytes()).await;
            });
        }
    });

    let cfg = AuthConfig {
        site_url: format!("http://{addr}"),
        yggdrasil_url: format!("http://{addr}/api/yggdrasil"),
        fallback_ip: None,
        proxy_site_url: None,
    };
    let test_client = reqwest::Client::builder()
        .no_proxy()
        .build()
        .unwrap();
    let resolver = AuthEndpointResolver::new(test_client, AppLogger::new());

    // Добавляем 2-й и 3-й аккаунты
    let s2 = store.login(&resolver, &cfg, "UserTwo", "pass").await.unwrap();
    assert_eq!(s2.accounts.len(), 2);
    assert_eq!(
        s2.active_uuid.as_deref(),
        Some("22222222222222222222222222222222")
    );

    let s3 = store.login(&resolver, &cfg, "UserThree", "pass").await.unwrap();
    assert_eq!(s3.accounts.len(), MAX_SAVED_ACCOUNTS);
    assert_eq!(
        s3.active_uuid.as_deref(),
        Some("33333333333333333333333333333333")
    );

    // Повторный вход в существующий аккаунт при 3/3 обновляет его на месте без ошибки лимита
    let s_upd = store.login(&resolver, &cfg, "UserTwo", "pass").await.unwrap();
    assert_eq!(s_upd.accounts.len(), MAX_SAVED_ACCOUNTS);
    assert_eq!(
        s_upd.active_uuid.as_deref(),
        Some("22222222222222222222222222222222")
    );

    // Попытка добавить 4-й уникальный аккаунт должна вернуть ошибку
    let err4 = store.login(&resolver, &cfg, "UserFour", "pass").await;
    assert!(err4.is_err());

    // Переключение на LegacyUser
    let sw = store
        .switch_account(&resolver, &cfg, "11111111111111111111111111111111")
        .await
        .unwrap();
    assert!(!sw.needs_relogin);
    assert_eq!(
        sw.state.active_uuid.as_deref(),
        Some("11111111111111111111111111111111")
    );

    // Удаление активного аккаунта должно автоматически переключить active_uuid на следующий оставшийся
    let after_logout = store.logout(&resolver, &cfg, None).await.unwrap();
    assert_eq!(after_logout.accounts.len(), 2);
    assert_eq!(
        after_logout.active_uuid.as_deref(),
        Some("22222222222222222222222222222222")
    );

    srv_handle.abort();
    let _ = tokio::fs::remove_dir_all(&dir).await;
}

#[tokio::test]
async fn crash_analyzer_categorizes_and_redacts_secrets() {
    use crate::crash_report::{analyze_crash_text, build_smart_crash_report, format_safe_launch_params};
    use crate::log::AppLogger;
    use crate::types::CrashDiagnosisCategory;

    assert_eq!(
        analyze_crash_text("java.lang.OutOfMemoryError: Java heap space", "", Some(1)).0,
        CrashDiagnosisCategory::Oom
    );
    assert_eq!(
        analyze_crash_text("GLFW error 65542: WGL: The driver does not appear to support OpenGL", "", Some(-1)).0,
        CrashDiagnosisCategory::Opengl
    );
    assert_eq!(
        analyze_crash_text("", "java.lang.UnsupportedClassVersionError: compiled by a more recent version of the Java Runtime", Some(1)).0,
        CrashDiagnosisCategory::Java
    );
    assert_eq!(
        analyze_crash_text("net.minecraftforge.fml.ModLoadingException: Mod create failed", "", Some(1)).0,
        CrashDiagnosisCategory::Mod
    );
    assert_eq!(
        analyze_crash_text("", "java.io.IOException: No space left on device", Some(1)).0,
        CrashDiagnosisCategory::Disk
    );
    assert_eq!(
        analyze_crash_text("Unknown error occurred", "", Some(42)).0,
        CrashDiagnosisCategory::Unknown
    );

    let dir = std::env::temp_dir().join(format!("abi-crash-test-{}", std::process::id()));
    let _ = tokio::fs::remove_dir_all(&dir).await;
    tokio::fs::create_dir_all(dir.join("crash-reports")).await.unwrap();
    tokio::fs::create_dir_all(dir.join("logs")).await.unwrap();

    let session=crate::session_files::SessionFiles::begin(&dir).await;
    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    tokio::fs::write(
        dir.join("crash-reports/crash-2026-12-10-client.txt"),
        b"---- Minecraft Crash Report ----\njava.lang.OutOfMemoryError: Java heap space\naccessToken=secret-token-xyz",
    )
    .await
    .unwrap();
    tokio::fs::write(
        dir.join("logs/latest.log"),
        b"[12:00:00] [Render thread/ERROR]: OutOfMemoryError\nAuthorization: Bearer my-secret-jwt",
    )
    .await
    .unwrap();

    let logger = AppLogger::new();
    let launch_params = format_safe_launch_params(
        &[
            "--username".to_string(),
            "AbiBok".to_string(),
            "--accessToken".to_string(),
            "super-secret-token".to_string(),
        ],
        "C:/Java/bin/javaw.exe",
        4096,
        Some("aikar"),
    );
    assert!(!launch_params.contains("super-secret-token"));

    let report = build_smart_crash_report(
        &logger,
        "pack__tfg",
        "TerraFirmaGreg",
        &dir,
        Some(1),
        session.report(&dir,std::time::SystemTime::now(),&logger).await,
        &launch_params,
    )
    .await;

    assert_eq!(report.pack_key, "pack__tfg");
    assert_eq!(report.pack_name, "TerraFirmaGreg");
    assert_eq!(report.exit_code, Some(1));
    assert_eq!(report.diagnosis_category, CrashDiagnosisCategory::Oom);
    assert!(report.crash_file_path.as_deref().unwrap_or("").contains("crash-2026-12-10-client.txt"));
    assert!(!report.full_report_text.contains("secret-token-xyz"));
    assert!(!report.full_report_text.contains("super-secret-token"));
    assert!(report.full_report_text.contains("<скрыто>"));

    let _ = tokio::fs::remove_dir_all(&dir).await;
}

#[test]
fn jvm_presets_apply_and_respect_user_overrides() {
    use crate::game_launcher::build_extra_jvm_args_with_preset;

    let shared = Path::new("/tmp/shared");

    let std_args = build_extra_jvm_args_with_preset(None, shared, Some("standard"), 8192, 17);
    assert!(std_args.contains(&"-XX:+UseG1GC".to_string()));
    assert!(!std_args.contains(&"-XX:+AlwaysPreTouch".to_string()));

    let aikar_8g = build_extra_jvm_args_with_preset(None, shared, Some("aikar"), 8192, 17);
    assert!(aikar_8g.contains(&"-XX:+AlwaysPreTouch".to_string()));
    assert!(aikar_8g.contains(&"-XX:G1NewSizePercent=30".to_string()));

    let aikar_12g = build_extra_jvm_args_with_preset(None, shared, Some("aikar"), 12288, 17);
    assert!(aikar_12g.contains(&"-XX:G1NewSizePercent=40".to_string()));

    let zgc_21 = build_extra_jvm_args_with_preset(None, shared, Some("zgc"), 10240, 21);
    assert!(zgc_21.contains(&"-XX:+UseZGC".to_string()));
    assert!(zgc_21.contains(&"-XX:+ZGenerational".to_string()));

    // На Java 8 ZGC не поддерживается — безопасный откат к G1GC
    let zgc_8 = build_extra_jvm_args_with_preset(None, shared, Some("zgc"), 8192, 8);
    assert!(!zgc_8.contains(&"-XX:+UseZGC".to_string()));
    assert!(zgc_8.contains(&"-XX:+UseG1GC".to_string()));

    // Пользовательский флаг MaxGCPauseMillis не дублируется с пресетом Aikar
    let override_pause = build_extra_jvm_args_with_preset(
        Some("-XX:MaxGCPauseMillis=75 -Dcustom=1"),
        shared,
        Some("aikar"),
        8192,
        17,
    );
    assert_eq!(
        override_pause
            .iter()
            .filter(|a| a.starts_with("-XX:MaxGCPauseMillis="))
            .count(),
        1
    );
    assert!(override_pause.contains(&"-XX:MaxGCPauseMillis=75".to_string()));
    assert!(override_pause.contains(&"-Dcustom=1".to_string()));

    // Пользовательский GC отключает GC-флаги пресета
    let override_gc = build_extra_jvm_args_with_preset(
        Some("-XX:+UseParallelGC"),
        shared,
        Some("aikar"),
        8192,
        17,
    );
    assert!(!override_gc.contains(&"-XX:+UseG1GC".to_string()));
    assert!(override_gc.contains(&"-XX:+UseParallelGC".to_string()));
}

#[tokio::test]
async fn repair_pack_protects_user_files_and_detects_corrupted_mods() {
    use crate::pack_updater::{is_repair_protected_path, plan_pack_repair};

    for protected in [
        "options.txt",
        "servers.dat",
        "xaero/minimap/waypoints.txt",
        "journeymap/data/mp/world.json",
        "screenshots/2026-12-10.png",
        "shaderpacks/BSL.zip",
        "saves/MyWorld/level.dat",
        "resourcepacks/Faithful.zip",
    ] {
        assert!(
            is_repair_protected_path(protected, FileMode::Managed),
            "Путь {protected} должен быть защищён при ремонте"
        );
    }
    assert!(is_repair_protected_path("config/custom-mod.toml", FileMode::Initial));
    assert!(!is_repair_protected_path("mods/create.jar", FileMode::Managed));

    let dir = std::env::temp_dir().join(format!("abi-repair-test-{}", std::process::id()));
    let _ = tokio::fs::remove_dir_all(&dir).await;
    tokio::fs::create_dir_all(dir.join("mods")).await.unwrap();
    tokio::fs::create_dir_all(dir.join("config")).await.unwrap();
    tokio::fs::create_dir_all(dir.join("xaero/minimap")).await.unwrap();
    tokio::fs::create_dir_all(dir.join("saves/world")).await.unwrap();

    let good_mod = b"good-mod-bytes";
    let bad_mod_expected = b"expected-mod-bytes";
    let user_opts = b"fov:90.0\n";
    let user_servers = b"user-servers-nbt";

    tokio::fs::write(dir.join("mods/good.jar"), good_mod).await.unwrap();
    tokio::fs::write(dir.join("mods/corrupted.jar"), b"broken").await.unwrap();
    tokio::fs::write(dir.join("mods/extra-user.jar"), b"user-extra").await.unwrap();
    tokio::fs::write(dir.join("options.txt"), user_opts).await.unwrap();
    tokio::fs::write(dir.join("servers.dat"), user_servers).await.unwrap();
    tokio::fs::write(dir.join("config/user.toml"), b"user=true").await.unwrap();
    tokio::fs::write(dir.join("xaero/minimap/wp.txt"), b"wp").await.unwrap();
    tokio::fs::write(dir.join("saves/world/level.dat"), b"save").await.unwrap();

    let manifest = ManifestJson {
        schema_version: 1,
        pack_id: "test-pack".to_string(),
        version: "1.0.0".to_string(),
        created_at: None,
        minecraft: "1.20.1".to_string(),
        loader: Loader::Vanilla,
        java: None,
        archives: Vec::new(),
        files: vec![
            ManifestFile {
                policy: None,
                path: "mods/good.jar".to_string(),
                size: good_mod.len() as u64,
                sha256: sha256_hex(good_mod),
                mode: FileMode::Managed,
                required: true,
                source: ManifestFileSource::Url {
                    url: "https://raw.githubusercontent.com/a/b/main/good.jar".to_string(),
                },
            },
            ManifestFile {
                policy: None,
                path: "mods/corrupted.jar".to_string(),
                size: bad_mod_expected.len() as u64,
                sha256: sha256_hex(bad_mod_expected),
                mode: FileMode::Managed,
                required: true,
                source: ManifestFileSource::Url {
                    url: "https://raw.githubusercontent.com/a/b/main/corrupted.jar".to_string(),
                },
            },
            ManifestFile {
                policy: None,
                path: "mods/missing.jar".to_string(),
                size: 7,
                sha256: sha256_hex(b"missing"),
                mode: FileMode::Managed,
                required: true,
                source: ManifestFileSource::Url {
                    url: "https://raw.githubusercontent.com/a/b/main/missing.jar".to_string(),
                },
            },
            ManifestFile {
                policy: None,
                path: "options.txt".to_string(),
                size: 3,
                sha256: sha256_hex(b"def"),
                mode: FileMode::Managed,
                required: false,
                source: ManifestFileSource::Url {
                    url: "https://raw.githubusercontent.com/a/b/main/options.txt".to_string(),
                },
            },
            ManifestFile {
                policy: None,
                path: "servers.dat".to_string(),
                size: 3,
                sha256: sha256_hex(b"srv"),
                mode: FileMode::Managed,
                required: false,
                source: ManifestFileSource::Url {
                    url: "https://raw.githubusercontent.com/a/b/main/servers.dat".to_string(),
                },
            },
            ManifestFile {
                policy: None,
                path: "config/user.toml".to_string(),
                size: 10,
                sha256: sha256_hex(b"user=false"),
                mode: FileMode::Initial,
                required: false,
                source: ManifestFileSource::Url {
                    url: "https://raw.githubusercontent.com/a/b/main/user.toml".to_string(),
                },
            },
        ],
    };

    let cancel = CancelToken::new();
    let plan = plan_pack_repair(&dir, &manifest, &cancel, |_| {}).await.unwrap();
    let dl_paths: Vec<&str> = plan.to_download.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(dl_paths, vec!["mods/corrupted.jar", "mods/missing.jar"]);
    assert!(plan.to_delete.is_empty());
    assert!(plan.conflicts.is_empty());

    let _ = tokio::fs::remove_dir_all(&dir).await;
}

#[tokio::test]
async fn playtime_and_settings_patch_persist_correctly() {
    use crate::storage::{PlaytimeStore, SettingsStore};
    use crate::types::SettingsPatch;

    let dir = std::env::temp_dir().join(format!("abi-pt-test-{}", std::process::id()));
    let _ = tokio::fs::remove_dir_all(&dir).await;
    tokio::fs::create_dir_all(&dir).await.unwrap();

    let pt = PlaytimeStore::new(dir.clone());
    let r1 = pt
        .record_session("pack__tfg", 120, "2026-12-10T10:00:00Z".to_string())
        .await
        .unwrap();
    assert_eq!(r1.playtime_seconds, 120);
    let r2 = pt
        .record_session("pack__tfg", 45, "2026-12-10T11:00:00Z".to_string())
        .await
        .unwrap();
    assert_eq!(r2.playtime_seconds, 165);
    assert_eq!(r2.last_played_at.as_deref(), Some("2026-12-10T11:00:00Z"));

    let ss = SettingsStore::new(dir.clone());
    let def = ss.load().await.unwrap();
    assert!(def.discord_rpc_enabled);
    assert_eq!(def.jvm_preset, None);
    assert_eq!(def.preferred_route, None);

    let patch: SettingsPatch = serde_json::from_str(
        r#"{"jvmPreset":"aikar","discordRpcEnabled":false,"preferredRoute":"cloudflare"}"#,
    )
    .unwrap();
    let upd = ss.update(patch).await.unwrap();
    assert_eq!(upd.jvm_preset.as_deref(), Some("aikar"));
    assert!(!upd.discord_rpc_enabled);
    assert_eq!(upd.preferred_route.as_deref(), Some("cloudflare"));

    let clear_patch: SettingsPatch =
        serde_json::from_str(r#"{"jvmPreset":null,"preferredRoute":null}"#).unwrap();
    let cleared = ss.update(clear_patch).await.unwrap();
    assert_eq!(cleared.jvm_preset, None);
    assert_eq!(cleared.preferred_route, None);

    let _ = tokio::fs::remove_dir_all(&dir).await;
}

#[tokio::test]
async fn site_announcement_and_preferred_route_work_with_mock_server() {
    use crate::auth_config::{active_route_from_status, AuthConfig, AuthConnectionMode, AuthEndpointResolver};
    use crate::log::AppLogger;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let srv = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = vec![0u8; 4096];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let first = req.lines().next().unwrap_or("");
                let body = if first.contains("/api/public/announcement") {
                    r#"{"active":true,"level":"warning","title":"Техработы","message":"Перезагрузка в 03:00","updatedAt":"2026-12-10T10:00:00Z"}"#
                } else {
                    r#"{"signaturePublickey":"MOCK"}"#
                };
                let reply = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = sock.write_all(reply.as_bytes()).await;
            });
        }
    });

    let cfg = AuthConfig {
        site_url: "https://nonexistent.invalid".to_string(),
        yggdrasil_url: "https://nonexistent.invalid/api/yggdrasil".to_string(),
        fallback_ip: None,
        proxy_site_url: Some(format!("http://{addr}")),
    };
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let resolver = AuthEndpointResolver::new(client, AppLogger::new());

    let ep = resolver
        .resolve_with_preference(&cfg, Some("cloudflare"), false)
        .await;
    assert_eq!(ep.status.mode, AuthConnectionMode::CloudflareProxy);
    let route = active_route_from_status(&ep.status);
    assert_eq!(route.route, "cloudflare");
    assert_eq!(route.base_url, format!("http://{addr}"));

    let ann = resolver
        .fetch_site_announcement(&cfg, Some("cloudflare"))
        .await
        .unwrap();
    assert!(ann.active);
    assert_eq!(ann.level, "warning");
    assert_eq!(ann.title, "Техработы");

    srv.abort();
}

#[tokio::test]
async fn upgrade_keeps_library_and_respects_rollback_preference() {
    let root = std::env::temp_dir().join(format!("abi-upgrade-{}-{}",std::process::id(),chrono::Utc::now().timestamp_nanos_opt().unwrap()));
    let profile = root.join("AbiLauncher");
    std::fs::create_dir_all(&profile).unwrap();
    let source = profile.join("settings.json");
    let games = root.join("Папка игры");
    std::fs::create_dir(&games).unwrap();
    let mut previous = crate::storage::default_settings(&profile);
    previous.install_dir = games.to_string_lossy().into_owned();
    previous.auto_join_server = true;
    previous.auto_check_launcher_updates = false;
    let body = serde_json::to_string(&previous).unwrap();
    std::fs::write(&source,&body).unwrap();
    let store = crate::storage::SettingsStore::new(profile.clone());
    let settings = store.load().await.unwrap();
    assert_eq!(std::path::Path::new(&settings.install_dir),games);
    assert!(!settings.auto_join_server && !settings.auto_check_launcher_updates);
    assert_eq!(std::fs::read_to_string(&source).unwrap(),body);
    assert!(crate::library::check_root(&profile,&games,true).is_ok());
    std::fs::write(&source, "{").unwrap();
    assert!(crate::storage::SettingsStore::new(profile).load().await.is_err());
    assert_eq!(std::fs::read_to_string(&source).unwrap(),"{");
    std::fs::remove_dir_all(&root).unwrap();
}

#[tokio::test]
async fn zip_manifest_unicode_and_integrity() {
    use crate::archive::{extract_zip_entries, ZipExtractSpec};
    use std::{fs, io::Write};
    let root = std::env::temp_dir().join(format!(
        "abi-zip-{}-{}", std::process::id(), chrono::Utc::now().timestamp_nanos_opt().unwrap()
    ));
    fs::create_dir(&root).unwrap();
    let archive = root.join("pack.zip");
    let name = "config/Пример настроек.toml";
    let target = root.join(name);
    let bytes = b"enabled = true";
    let mut writer = zip::ZipWriter::new(fs::File::create(&archive).unwrap());
    writer.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
    writer.write_all(bytes).unwrap();
    drop(writer.finish().unwrap());

    for valid in [false, true] {
        let spec = ZipExtractSpec {
            target_abs_path: target.clone(),
            expected_size: bytes.len() as u64,
            expected_sha256: if valid { sha256_hex(bytes) } else { "0".repeat(64) },
        };
        let result = extract_zip_entries(
            &archive, HashMap::from([(name.to_owned(), spec)]), &root,
            &CancelToken::new(), |_, _| {},
        ).await;
        if valid {
            result.unwrap();
            assert_eq!(fs::read(&target).unwrap(), bytes);
        } else {
            assert_eq!(result.unwrap_err().code, crate::error::ErrorCode::Integrity);
            assert!(!target.exists());
        }
    }
    fs::remove_file(&target).unwrap();
    fs::remove_file(archive).unwrap();
    fs::remove_dir(root.join("config")).unwrap();
    fs::remove_dir(root).unwrap();
}
