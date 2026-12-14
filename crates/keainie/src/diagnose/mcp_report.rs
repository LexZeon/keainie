//! MCP 的只读诊断。按项目的管理路径规则逐段检查子项，报告只返回固定字段。

use std::ffi::OsStr;
use std::fs::File;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::MetadataExt;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

use anyhow::{bail, Context, Result};
use keainie_core::paths::check_managed_path;
use keainie_core::{runlog, EnvConfig, Home, RuntimeManifest};
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

use super::Redactor;

const ENTRIES: usize = 512;
const CONFIG_BYTES: u64 = 128 * 1024;
const SAMPLE_BYTES: u64 = 16 * 1024;

fn entries(root: &Path, section: &str) -> Result<Vec<PathBuf>> {
    let dir = root.join(section);
    if check_managed_path(root, &dir).is_err() || !dir.is_dir() {
        return Ok(vec![]);
    }
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(dir).with_context(|| tr!("diagnose.mcp.list_failed"))?.take(ENTRIES) {
        let entry = entry.with_context(|| tr!("diagnose.mcp.entry_failed"))?;
        if !entry.file_name().as_encoded_bytes().starts_with(b".") {
            paths.push(entry.path());
        }
    }
    paths.sort();
    Ok(paths)
}

fn regular(root: &Path, path: &Path) -> Option<File> {
    check_managed_path(root, path).ok()?;
    let meta = std::fs::symlink_metadata(path).ok()?;
    (meta.is_file() && meta.nlink() == 1).then(|| File::open(path).ok()).flatten()
}

fn records<T: DeserializeOwned>(root: &Path, section: &str, filename: &str) -> Result<Vec<T>> {
    let mut found = Vec::new();
    for dir in entries(root, section)? {
        let Some(file) = regular(root, &dir.join(filename)) else { continue };
        if file.metadata()?.len() > CONFIG_BYTES {
            continue;
        }
        let mut bytes = Vec::new();
        file.take(CONFIG_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 <= CONFIG_BYTES {
            if let Ok(config) = serde_json::from_slice(&bytes) {
                found.push(config);
            }
        }
        if found.len() == 32 {
            break;
        }
    }
    Ok(found)
}

fn recent_logs(root: &Path, redactor: &Redactor) -> Result<Vec<Value>> {
    let mut newest = Vec::new();
    for path in entries(root, "logs")? {
        if path.extension() != Some(OsStr::new("log")) {
            continue;
        }
        let Some(file) = regular(root, &path) else { continue };
        let m = file.metadata()?;
        newest.push((m.modified().unwrap_or(SystemTime::UNIX_EPOCH), file));
        newest.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
        newest.truncate(super::LOG_FILES);
    }
    let mut result = Vec::new();
    for (_, file) in newest {
        let (start, bytes) = super::read_tail(file, SAMPLE_BYTES)?;
        let sample = String::from_utf8_lossy(&bytes);
        let lines = sample.lines().skip(usize::from(start != 0));
        let mut errors = 0usize;
        let mut warnings = 0usize;
        let mut credential_redacted = false;
        let mut privacy_redacted = false;
        let mut codes = std::collections::BTreeSet::new();
        for line in lines {
            // 程序输出也可能回显登录参数。先抹凭证，再走与诊断报告相同的隐私处理。
            let hidden = runlog::hide_text(line);
            let cleaned = redactor.apply(&hidden);
            credential_redacted |= line != hidden;
            privacy_redacted |= hidden != cleaned;
            let lower = cleaned.to_ascii_lowercase();
            errors += usize::from(lower.contains("err:"));
            warnings += usize::from(lower.contains("warn:"));
            // 只交给客户端已知的诊断码，程序输出中的自由文本可能有账号、存档名或其它私人内容。
            for code in ["c0000135", "c0000005", "c000007b", "c0000142"] {
                if lower.contains(code) {
                    codes.insert(code);
                }
            }
        }
        result.push(json!({ "error_lines": errors, "warning_lines": warnings, "codes": codes,
                            "credential_redacted": credential_redacted, "privacy_redacted": privacy_redacted }));
    }
    Ok(result)
}

pub(crate) fn read(home: &Home) -> Result<Value> {
    let root: PathBuf = home.root().components().collect();
    if !root.is_absolute() || root.parent().is_none() || root.components().any(|c| c == Component::ParentDir) {
        bail!(tr!("diagnose.mcp.invalid_root"));
    }
    // 管理根本身可以指向外接盘。根下面的每个子项由 check_managed_path 检查。
    let root = match root.canonicalize() {
        Ok(path) if path.parent().is_some() && path.is_dir() => path,
        Err(err) if err.kind() == ErrorKind::NotFound => {
            return Ok(json!({
                "status": tr!("diagnose.mcp.root_missing"), "environments": [], "runtimes": [], "recent_logs": []
            }))
        }
        _ => bail!(tr!("diagnose.mcp.invalid_root")),
    };
    let mac_home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let redactor = Redactor::new(&mac_home, &std::env::var("USER").unwrap_or_default(), &[]);
    let environments = records::<EnvConfig>(&root, "envs", keainie_core::env::CONFIG_FILE)?
        .into_iter()
        .map(|e| {
            json!({ "graphics": e.graphics, "sync": e.sync, "dpi": e.dpi,
            "retina": e.retina, "avx": e.advertise_avx, "shell": e.shell, "schema": e.schema })
        })
        .collect::<Vec<_>>();
    let runtimes = records::<RuntimeManifest>(&root, "runtimes", keainie_core::runtime::MANIFEST_FILE)?
        .into_iter()
        .map(|m| {
            json!({ "kind": m.kind,
            "id": keainie_wine::pins::find(&m.id).map_or("custom", |pin| pin.id) })
        })
        .collect::<Vec<_>>();
    Ok(json!({ "keainie_version": env!("CARGO_PKG_VERSION"), "environments": environments, "runtimes": runtimes,
        "recent_logs": recent_logs(&root, &redactor)?, "limits": { "entries_per_directory": ENTRIES,
            "records_per_section": 32, "recent_logs": super::LOG_FILES, "bytes_per_log": SAMPLE_BYTES } }))
}
