use crate::log::AppLogger;
use crate::types::{CrashDiagnosisCategory, CrashReportView};
use chrono::Utc;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

const MAX_CRASH_FILE_BYTES: usize = 64 * 1024;
const MAX_LATEST_LOG_READ_BYTES: usize = 128 * 1024;
const LATEST_LOG_TAIL_LINES: usize = 150;
const EXCERPT_MAX_CHARS: usize = 2400;

/// Анализирует текст краш-репорта, хвост лога и код выхода Minecraft,
/// возвращая категорию, заголовок и совет на русском языке.
pub fn analyze_crash_text(
    crash_text: &str,
    latest_log_tail: &str,
    exit_code: Option<i32>,
) -> (CrashDiagnosisCategory, String, String) {
    let combined = format!("{crash_text}\n{latest_log_tail}");
    let lower = combined.to_ascii_lowercase();

    if lower.contains("invalid session") || lower.contains("failed to verify username") {
        return (CrashDiagnosisCategory::Unknown, "Сервер не подтвердил сессию".into(),
            "Войдите в аккаунт заново. Если ошибка повторится, откройте Настройки → Сеть и каталог → Проверить маршрут.".into());
    }
    if lower.contains("could not reserve enough space") || lower.contains("native memory allocation (malloc) failed") {
        return (CrashDiagnosisCategory::Oom, "Java не смогла выделить системную память".into(),
            "Закройте лишние приложения, проверьте 64-битную Java и уменьшите выделенную игре память, оставив запас для системы.".into());
    }
    // 1. Нехватка памяти (OOM)
    if lower.contains("outofmemoryerror")
        || lower.contains("java heap space")
        || lower.contains("gc overhead limit exceeded")
        || lower.contains("metaspace")
        || lower.contains("could not reserve enough space for")
        || lower.contains("insufficient memory for the java runtime")
        || exit_code == Some(137)
    {
        return (
            CrashDiagnosisCategory::Oom,
            "Нехватка оперативной памяти (OutOfMemory)".to_string(),
            "Увеличьте выделенный объём ОЗУ в настройках лаунчера или конкретной сборки, либо закройте тяжёлые фоновые программы (браузер и др.).".to_string(),
        );
    }

    // 2. Недостаточно места на диске / ошибка записи
    if lower.contains("no space left on device")
        || lower.contains("there is not enough space on the disk")
        || lower.contains("insufficient system resources")
        || lower.contains("disk full")
        || lower.contains("enospc")
        || lower.contains("недостаточно места на диске")
    {
        return (
            CrashDiagnosisCategory::Disk,
            "Недостаточно места на диске или ошибка записи".to_string(),
            "Освободите место на диске со сборкой и проверьте права доступа к папке игры (антивирус может блокировать запись).".to_string(),
        );
    }

    // 3. Ошибки OpenGL / видеодрайвера
    if lower.contains("pixel format not accelerated")
        || lower.contains("glfw error")
        || lower.contains("glxbadfbconfig")
        || lower.contains("wgl: the driver does not appear to support opengl")
        || lower.contains("could not initialize class com.mojang.blaze3d")
        || lower.contains("org.lwjgl")
        || lower.contains("atio6axx.dll")
        || lower.contains("nvoglv64.dll")
        || lower.contains("ig75icd64.dll")
        || lower.contains("igxelpicd64.dll")
        || (lower.contains("opengl") && (lower.contains("error") || lower.contains("failed") || lower.contains("exception")))
    {
        return (
            CrashDiagnosisCategory::Opengl,
            "Сбой графики или драйвера OpenGL".to_string(),
            "Обновите драйверы видеокарты (NVIDIA, AMD или Intel), убедитесь что игра запускается на дискретной видеокарте, или временно отключите шейдеры.".to_string(),
        );
    }

    // 4. Несовместимая Java или некорректные аргументы JVM
    if lower.contains("unsupportedclassversionerror")
        || lower.contains("compiled by a more recent version of the java runtime")
        || lower.contains("unrecognized vm option")
        || lower.contains("could not create the java virtual machine")
        || lower.contains("invalid maximum heap size")
        || lower.contains("could not find or load main class")
        || lower.contains("unsupported java detected")
        || lower.contains("java.lang.nosuchmethoderror")
    {
        return (
            CrashDiagnosisCategory::Java,
            "Несовместимая версия Java или неверные аргументы JVM".to_string(),
            "Переключите выбор Java на «Автоматически» в настройках лаунчера, а также проверьте пресет флагов и дополнительные аргументы JVM.".to_string(),
        );
    }

    // 5. Дубликаты модов / отсутствующие зависимости / конфликт загрузки модов
    if lower.contains("found duplicate")
        || lower.contains("duplicate mod")
        || lower.contains("multiple mods with the same")
    {
        return (
            CrashDiagnosisCategory::Mod,
            "Вероятно, найдены дубликаты модов".to_string(),
            "Две версии одного и того же мода могут конфликтовать. Откройте менеджер модов, найдите повторяющиеся файлы (особенно добавленные вручную) и отключите лишний.".to_string(),
        );
    }

    if lower.contains("missing or unsupported mandatory dependencies")
        || lower.contains("missing mandatory dependencies")
        || lower.contains("requires version")
        || lower.contains("unsatisfied dependency")
        || lower.contains("is missing dependency")
    {
        return (
            CrashDiagnosisCategory::Mod,
            "Вероятно, отсутствует обязательная зависимость мода".to_string(),
            "Один из модов требует дополнительную библиотеку или другую версию мода. Проверьте добавленные вручную моды и фрагмент лога ниже — там обычно указано имя недостающего мода.".to_string(),
        );
    }

    if lower.contains("zipexception")
        || lower.contains("invalid or corrupt jarfile")
        || lower.contains("unexpected end of zlib input stream")
        || lower.contains("classformaterror")
    {
        return (
            CrashDiagnosisCategory::Disk,
            "Вероятно, повреждён JAR-файл или библиотека".to_string(),
            "Нажмите «Проверить файлы и моды» → «Починить сборку», чтобы перекачать повреждённые файлы. Если ошибка связана с вашим модом, переустановите его.".to_string(),
        );
    }

    if lower.contains("modloadingexception")
        || lower.contains("mixinapplyerror")
        || lower.contains("mixintransformererror")
        || lower.contains("incompatible mods found")
        || lower.contains("failed to create mod instance")
        || lower.contains("caught exception from")
        || lower.contains("suspicious classes")
        || lower.contains("net.fabricmc.loader.impl.formattedexception")

    {
        return (
            CrashDiagnosisCategory::Mod,
            "Конфликт или ошибка загрузки модов".to_string(),
            "Проверьте дополнительные моды, добавленные вручную, или нажмите «Починить сборку», чтобы восстановить повреждённые файлы.".to_string(),
        );
    }

    // 6. Ошибки подключения к серверу
    if lower.contains("failed to connect to the server")
        || lower.contains("connection refused")
        || lower.contains("unknownhostexception")
        || lower.contains("invalid session")
    {
        return (
            CrashDiagnosisCategory::Unknown,
            "Вероятная проблема с подключением к серверу".to_string(),
            "Проверьте интернет-соединение, доступность сервера и актуальность авторизации (при ошибке Invalid session перезайдите в аккаунт).".to_string(),
        );
    }

    // 6. Неизвестная ошибка
    (
        CrashDiagnosisCategory::Unknown,
        "Непредвиденное завершение Minecraft".to_string(),
        "Проверьте файлы и моды сборки. Если сбой повторится, нажмите «Отправить отчёт» внизу окна.".to_string(),
    )
}

/// Находит самый свежий файл `crash-reports/crash-*.txt`, созданный не раньше `min_mtime_secs`.
pub async fn find_latest_crash_txt(
    instance_dir: &Path,
    min_mtime_secs: Option<u64>,
) -> Option<(PathBuf, String)> {
    let crash_dir = instance_dir.join("crash-reports");
    let mut rd = tokio::fs::read_dir(&crash_dir).await.ok()?;
    let mut best: Option<(u64, PathBuf)> = None;

    while let Ok(Some(entry)) = rd.next_entry().await {
        let name = entry.file_name().to_string_lossy().into_owned();
        if !name.starts_with("crash-") || !name.ends_with(".txt") {
            continue;
        }
        let Ok(meta) = entry.metadata().await else {
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if let Some(threshold) = min_mtime_secs {
            if mtime < threshold {
                continue;
            }
        }
        if best.as_ref().is_none_or(|(best_t, _)| mtime > *best_t) {
            best = Some((mtime, entry.path()));
        }
    }

    let (_, path) = best?;
    let (bytes,truncated) = crate::fsutil::read_window(&path,MAX_CRASH_FILE_BYTES,false).await?;
    let text = String::from_utf8_lossy(&bytes);
    let trimmed = if truncated {
        let cut: String = text.chars().take(MAX_CRASH_FILE_BYTES).collect();
        format!("{cut}\n\n... (файл краш-репорта сокращён до 64 КБ)")
    } else {
        text.into_owned()
    };
    Some((path, trimmed))
}

/// Читает хвост `logs/latest.log` (до 150 последних строк).
pub async fn read_latest_log_tail(instance_dir: &Path) -> String {
    let log_path = instance_dir.join("logs").join("latest.log");
    let Some((bytes,_)) = crate::fsutil::read_window(&log_path,MAX_LATEST_LOG_READ_BYTES,true).await else {
        return String::new();
    };
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(LATEST_LOG_TAIL_LINES);
    lines[start..].join("\n")
}

/// Маскирует токен доступа в аргументах запуска перед попаданием в отчёт.
pub fn format_safe_launch_params(args: &[String], java_path: &str, memory_mb: u32, jvm_preset: Option<&str>) -> String {
    let mut safe_args = Vec::with_capacity(args.len());
    let mut skip_next = false;
    for arg in args {
        if skip_next {
            safe_args.push("<скрыто>".to_string());
            skip_next = false;
            continue;
        }
        if arg == "--accessToken" || arg == "--session" {
            safe_args.push(arg.clone());
            skip_next = true;
            continue;
        }
        if arg.starts_with("--accessToken=") {
            safe_args.push("--accessToken=<скрыто>".to_string());
            continue;
        }
        safe_args.push(arg.clone());
    }
    let preset_label = jvm_preset.unwrap_or("standard");
    format!(
        "Java: {java_path}\nMemory: {memory_mb} MB\nJVM Preset: {preset_label}\nArgs: {}",
        safe_args.join(" ")
    )
}

fn build_excerpt(crash_text: Option<&str>, latest_log_tail: &str) -> String {
    let source = if let Some(ct) = crash_text.filter(|s| !s.trim().is_empty()) {
        let lines: Vec<&str> = ct.lines().take(55).collect();
        lines.join("\n")
    } else if !latest_log_tail.trim().is_empty() {
        let lines: Vec<&str> = latest_log_tail.lines().collect();
        let start = lines.len().saturating_sub(45);
        lines[start..].join("\n")
    } else {
        "Файл краш-репорта и logs/latest.log не содержат дополнительных деталей.".to_string()
    };

    if source.chars().count() > EXCERPT_MAX_CHARS {
        let cut: String = source.chars().take(EXCERPT_MAX_CHARS).collect();
        format!("{cut}\n...")
    } else {
        source
    }
}

/// Собирает полный умный краш-репорт с маскированием секретов и путей пользователя через `AppLogger::redact`.
pub async fn build_smart_crash_report(
    log: &AppLogger,
    pack_key: &str,
    pack_name: &str,
    instance_dir: &Path,
    exit_code: Option<i32>,
    min_mtime_secs: Option<u64>,
    launch_params: &str,
) -> CrashReportView {
    let occurred_at = Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    let crash_found = find_latest_crash_txt(instance_dir, min_mtime_secs).await;
    let latest_log_tail = read_latest_log_tail(instance_dir).await;

    let crash_text_raw = crash_found.as_ref().map(|(_, text)| text.as_str()).unwrap_or("");
    let (category, title, advice) = analyze_crash_text(crash_text_raw, &latest_log_tail, exit_code);

    let crash_file_path = crash_found
        .as_ref()
        .map(|(p, _)| log.redact(&p.to_string_lossy()));

    let raw_excerpt = build_excerpt(crash_found.as_ref().map(|(_, t)| t.as_str()), &latest_log_tail);
    let excerpt = log.redact(&raw_excerpt);

    let mut full_sections = Vec::new();
    full_sections.push(format!(
        "=== AbiLauncher Crash Report ===\nСборка: {pack_name} ({pack_key})\nВремя: {occurred_at}\nКод выхода: {}\nДиагноз: {title}\nСовет: {advice}",
        exit_code.map_or_else(|| "неизвестен".to_string(), |c| c.to_string())
    ));
    full_sections.push(format!("=== Параметры запуска ===\n{launch_params}"));
    if let Some((ref p, ref text)) = crash_found {
        full_sections.push(format!("=== Файл краш-репорта ({}) ===\n{text}", p.display()));
    }
    if !latest_log_tail.trim().is_empty() {
        full_sections.push(format!("=== Хвост logs/latest.log ===\n{latest_log_tail}"));
    }

    let full_report_text = log.redact(&full_sections.join("\n\n"));

    CrashReportView {
        pack_key: pack_key.to_string(),
        pack_name: pack_name.to_string(),
        exit_code,
        occurred_at,
        diagnosis_category: category,
        diagnosis_title: title,
        diagnosis_advice: advice,
        crash_file_path,
        excerpt,
        full_report_text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_duplicates_missing_deps_corrupt_jars_and_connection_errors() {
        let (cat, title, _) = analyze_crash_text("Found duplicate mods: foo", "", Some(1));
        assert_eq!(cat, CrashDiagnosisCategory::Mod);
        assert!(title.to_lowercase().contains("дубликат"));

        let (cat, title, _) =
            analyze_crash_text("Missing or unsupported mandatory dependencies: bar", "", Some(1));
        assert_eq!(cat, CrashDiagnosisCategory::Mod);
        assert!(title.to_lowercase().contains("зависимост"));

        let (cat, title, _) =
            analyze_crash_text("java.util.zip.ZipException: invalid LOC header", "", Some(1));
        assert_eq!(cat, CrashDiagnosisCategory::Disk);
        assert!(title.to_lowercase().contains("поврежд"));

        let (cat, title, _) =
            analyze_crash_text("", "Failed to connect to the server: Connection refused", Some(1));
        assert_eq!(cat, CrashDiagnosisCategory::Unknown);
        assert!(title.to_lowercase().contains("подключ"));
    }

    #[test]
    fn redacts_access_token_from_launch_params() {
        let args = vec![
            "--username".to_string(),
            "Tester".to_string(),
            "--accessToken".to_string(),
            "fake-secret-token-999".to_string(),
            "--accessToken=another-fake-888".to_string(),
        ];
        let safe = format_safe_launch_params(&args, "java", 4096, None);
        assert!(!safe.contains("fake-secret-token-999"));
        assert!(!safe.contains("another-fake-888"));
        assert!(safe.contains("<скрыто>"));
    }
}

#[test]
fn distinguishes_native_memory_and_login_from_forge_context() {
    let (kind,_,hint)=analyze_crash_text("Could not reserve enough space", "net.minecraftforge.fml",Some(1));
    assert_eq!(kind,CrashDiagnosisCategory::Oom);
    assert!(hint.contains("уменьшите"));
    assert!(analyze_crash_text("Invalid session", "net.neoforged",Some(1)).1.contains("сессию"));
}
