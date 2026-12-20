use crate::types::PackAddonCategory;
use serde_json::Value;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use zip::ZipArchive;

const MAX_ENTRY_BYTES: u64 = 256 * 1024;
const MAX_DESC_CHARS: usize = 220;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AddonMeta {
    pub mod_id: Option<String>,
    pub dependencies: Vec<String>,
    pub provides: Vec<String>,
    pub game_range: Option<String>,
    pub display_name: Option<String>,
    pub version: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub pack_format: Option<i64>,
    pub loader_hint: Option<String>,
}

fn clean_text(raw: &str) -> Option<String> {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '§' {
            let _ = chars.next();
            continue;
        }
        out.push(c);
    }
    let collapsed = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return None;
    }
    if collapsed.chars().count() > MAX_DESC_CHARS {
        let cut: String = collapsed.chars().take(MAX_DESC_CHARS).collect();
        Some(format!("{cut}…"))
    } else {
        Some(collapsed)
    }
}

fn read_zip_text(archive: &mut ZipArchive<File>, name: &str) -> Option<String> {
    let entry = archive.by_name(name).ok()?;
    if entry.is_dir() || entry.size() > MAX_ENTRY_BYTES {
        return None;
    }
    let mut buf = String::new();
    entry.take(MAX_ENTRY_BYTES).read_to_string(&mut buf).ok()?;
    Some(buf)
}

fn unquote_toml(val: &str) -> Option<String> {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return None;
    }
    let s = if (trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2)
        || (trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2)
    {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    if s.contains("${") {
        return None;
    }
    clean_text(s)
}

fn parse_mods_toml(content: &str, loader: &str) -> AddonMeta {
    let mut meta = AddonMeta {
        loader_hint: Some(loader.to_string()),
        ..Default::default()
    };
    let mut in_mods_block = false;
    let mut seen_mods_block = false;
    let mut in_multiline_desc = false;
    let mut desc_buf = String::new();

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if in_multiline_desc {
            if let Some(pos) = line.find("'''").or_else(|| line.find("\"\"\"")) {
                desc_buf.push_str(&line[..pos]);
                desc_buf.push(' ');
                in_multiline_desc = false;
                if meta.description.is_none() {
                    meta.description = clean_text(&desc_buf);
                }
            } else {
                desc_buf.push_str(line);
                desc_buf.push(' ');
            }
            continue;
        }
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            if line == "[[mods]]" {
                if seen_mods_block {
                    break;
                }
                seen_mods_block = true;
                in_mods_block = true;
            } else {
                in_mods_block = false;
            }
            continue;
        }
        if !in_mods_block {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        let val = v.trim();
        match key {
            "modId" if meta.mod_id.is_none() => meta.mod_id = unquote_toml(val),
            "displayName" if meta.display_name.is_none() => meta.display_name = unquote_toml(val),
            "version" if meta.version.is_none() => meta.version = unquote_toml(val),
            "authors" if meta.author.is_none() => meta.author = unquote_toml(val),
            "description" if meta.description.is_none() => {
                if val.starts_with("'''") || val.starts_with("\"\"\"") {
                    let delim = &val[..3];
                    let rest = &val[3..];
                    if let Some(end) = rest.find(delim) {
                        meta.description = clean_text(&rest[..end]);
                    } else {
                        desc_buf.clear();
                        desc_buf.push_str(rest);
                        desc_buf.push(' ');
                        in_multiline_desc = true;
                    }
                } else {
                    meta.description = unquote_toml(val);
                }
            }
            _ => {}
        }
    }
    // Only required client-side entries are actionable. Unknown rules stay advisory.
    for block in content.split("[[dependencies.").skip(1) {
        let fields: std::collections::HashMap<_,_> = block.lines().skip(1)
            .take_while(|line| !line.trim().starts_with('['))
            .filter_map(|line| line.split_once('='))
            .map(|(k,v)| (k.trim(), v.split('#').next().unwrap_or("").trim().trim_matches('"').trim_matches(char::from(39))))
            .collect();
        if fields.get("side").is_some_and(|v|v.eq_ignore_ascii_case("server")) {continue;}
        if fields.get("mandatory")!=Some(&"true") && fields.get("type")!=Some(&"required") {continue;}
        if let Some(&id)=fields.get("modId") {
            if id=="minecraft" {meta.game_range=fields.get("versionRange").and_then(|s|clean_text(s));}
            else if let Some(value)=clean_text(id) {meta.dependencies.push(value);}
        }
    }
    meta
}

fn parse_fabric_mod_json(content: &str) -> AddonMeta {
    let Ok(v) = serde_json::from_str::<Value>(content) else {
        return AddonMeta::default();
    };
    let author = v.get("authors").and_then(|a| {
        a.as_array()?.first().and_then(|first| {
            first
                .as_str()
                .map(|s| s.to_string())
                .or_else(|| first.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
        })
    });
    AddonMeta {
        dependencies: v.get("depends").and_then(Value::as_object).into_iter()
            .flat_map(|deps|deps.keys()).filter_map(|id|clean_text(id)).collect(),
        provides: v.get("provides").and_then(Value::as_array).into_iter().flatten()
            .filter_map(|v|v.as_str().and_then(clean_text)).collect(),
        game_range: v.pointer("/depends/minecraft").and_then(Value::as_str).and_then(clean_text),
        mod_id: v.get("id").and_then(|s| s.as_str()).and_then(clean_text),
        display_name: v.get("name").and_then(|s| s.as_str()).and_then(clean_text),
        version: v.get("version").and_then(|s| s.as_str()).and_then(clean_text),
        author: author.as_deref().and_then(clean_text),
        description: v
            .get("description")
            .and_then(|s| s.as_str())
            .and_then(clean_text),
        pack_format: None,
        loader_hint: Some("Fabric".to_string()),
    }
}

fn extract_json_text(val: &Value) -> Option<String> {
    if let Some(s) = val.as_str() {
        return clean_text(s);
    }
    if let Some(s) = val.get("text").and_then(|t| t.as_str()) {
        return clean_text(s);
    }
    None
}

fn parse_pack_mcmeta(content: &str) -> AddonMeta {
    let Ok(v) = serde_json::from_str::<Value>(content) else {
        return AddonMeta::default();
    };
    let pack = v.get("pack");
    AddonMeta {
        description: pack
            .and_then(|p| p.get("description"))
            .and_then(extract_json_text),
        pack_format: pack
            .and_then(|p| p.get("pack_format"))
            .and_then(|f| f.as_i64()),
        ..Default::default()
    }
}

fn parse_manifest_mf(content: &str) -> AddonMeta {
    let mut meta = AddonMeta::default();
    for raw in content.lines() {
        if let Some((k, v)) = raw.split_once(':') {
            let key = k.trim();
            if key.eq_ignore_ascii_case("Implementation-Title") && meta.display_name.is_none() {
                meta.display_name = clean_text(v);
            } else if key.eq_ignore_ascii_case("Implementation-Version") && meta.version.is_none() {
                meta.version = clean_text(v);
            }
        }
    }
    meta
}

/// Читает метаданные JAR/ZIP-дополнения без исполнения содержимого.
pub fn read_addon_meta(path: &Path, category: PackAddonCategory) -> AddonMeta {
    let Ok(file) = File::open(path) else {
        return AddonMeta::default();
    };
    let Ok(mut archive) = ZipArchive::new(file) else {
        return AddonMeta::default();
    };

    match category {
        PackAddonCategory::Mod => {
            if let Some(txt) = read_zip_text(&mut archive, "fabric.mod.json") {
                let m = parse_fabric_mod_json(&txt);
                if m.mod_id.is_some() || m.display_name.is_some() {
                    return m;
                }
            }
            if let Some(txt) = read_zip_text(&mut archive, "META-INF/neoforge.mods.toml") {
                let m = parse_mods_toml(&txt, "NeoForge");
                if m.mod_id.is_some() || m.display_name.is_some() {
                    return m;
                }
            }
            if let Some(txt) = read_zip_text(&mut archive, "META-INF/mods.toml") {
                let m = parse_mods_toml(&txt, "Forge");
                if m.mod_id.is_some() || m.display_name.is_some() {
                    return m;
                }
            }
            if let Some(txt) = read_zip_text(&mut archive, "META-INF/MANIFEST.MF") {
                return parse_manifest_mf(&txt);
            }
            AddonMeta::default()
        }
        PackAddonCategory::Resourcepack => {
            if let Some(txt) = read_zip_text(&mut archive, "pack.mcmeta") {
                return parse_pack_mcmeta(&txt);
            }
            AddonMeta::default()
        }
        PackAddonCategory::Shader => {
            if let Some(txt) = read_zip_text(&mut archive, "shaders/shaders.properties") {
                let first_comment = txt
                    .lines()
                    .find_map(|l| l.trim().strip_prefix('#').and_then(clean_text));
                return AddonMeta {
                    description: first_comment,
                    ..Default::default()
                };
            }
            AddonMeta::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    #[test]
    fn reads_fabric_forge_and_resourcepack_metadata_without_executing() {
        let dir = std::env::temp_dir().join(format!("abi-addon-meta-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let fabric_jar = dir.join("sample-fabric.jar");
        {
            let f = File::create(&fabric_jar).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("fabric.mod.json", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(
                br#"{"id":"demo_fabric","name":"Demo Fabric","version":"1.2.3","description":"Test mod","authors":["Alice"]}"#,
            )
            .unwrap();
            zw.finish().unwrap();
        }
        let fm = read_addon_meta(&fabric_jar, PackAddonCategory::Mod);
        assert_eq!(fm.mod_id.as_deref(), Some("demo_fabric"));
        assert_eq!(fm.display_name.as_deref(), Some("Demo Fabric"));
        assert_eq!(fm.version.as_deref(), Some("1.2.3"));
        assert_eq!(fm.author.as_deref(), Some("Alice"));
        assert_eq!(fm.loader_hint.as_deref(), Some("Fabric"));

        let forge_jar = dir.join("sample-forge.jar");
        {
            let f = File::create(&forge_jar).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("META-INF/mods.toml", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(
                b"[[mods]]\nmodId=\"exampleforge\"\nversion=\"2.0.0\"\ndisplayName=\"Example Forge\"\nauthors=\"Bob\"\ndescription='''Multi\nline desc'''\n",
            )
            .unwrap();
            zw.finish().unwrap();
        }
        let fg = read_addon_meta(&forge_jar, PackAddonCategory::Mod);
        assert_eq!(fg.mod_id.as_deref(), Some("exampleforge"));
        assert_eq!(fg.display_name.as_deref(), Some("Example Forge"));
        assert_eq!(fg.version.as_deref(), Some("2.0.0"));
        assert_eq!(fg.description.as_deref(), Some("Multi line desc"));
        assert_eq!(fg.loader_hint.as_deref(), Some("Forge"));

        let rp_zip = dir.join("sample-rp.zip");
        {
            let f = File::create(&rp_zip).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            zw.start_file("pack.mcmeta", SimpleFileOptions::default())
                .unwrap();
            zw.write_all(
                br#"{"pack":{"pack_format":15,"description":"\u00a7aEmerald Textures"}}"#,
            )
            .unwrap();
            zw.finish().unwrap();
        }
        let rm = read_addon_meta(&rp_zip, PackAddonCategory::Resourcepack);
        assert_eq!(rm.pack_format, Some(15));
        assert_eq!(rm.description.as_deref(), Some("Emerald Textures"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn required_mod_dependencies_exclude_optional_and_server_only() {
    let forge=parse_mods_toml(r#"[[mods]]
modId="example"
[[dependencies.example]]
modId="api"
mandatory=true
[[dependencies.example]]
modId="opt"
mandatory=false
[[dependencies.example]]
modId="srv"
mandatory=true
side="SERVER"
[[dependencies.example]]
modId="minecraft"
mandatory=true
versionRange="[1.20,1.21)"
"#,"Forge");
    assert_eq!(forge.dependencies,["api"]);
    assert_eq!(forge.game_range.as_deref(),Some("[1.20,1.21)"));
    let fabric=parse_fabric_mod_json(r#"{"id":"f","depends":{"lib":"*","minecraft":">=1.20"},"provides":["compat"]}"#);
    assert!(fabric.dependencies.contains(&"lib".into()));
    assert_eq!(fabric.provides,["compat"]);
}
