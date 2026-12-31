use crate::config::tianji_data_dir;
use crate::safety::{classify_command, CommandTier};
use crate::util::truncate_chars_with_ellipsis;
use once_cell::sync::Lazy;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use uuid::Uuid;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

const MAX_PIPE_CAPTURE_BYTES: usize = 256 * 1024;

static BLOCKED_CODE_RX: Lazy<Vec<Regex>> = Lazy::new(|| {
    [
        r"(?i)\bformat(\.com|\.exe)?\s+[a-z]:",
        r"(?i)\bdiskpart\b",
        r"(?i)\bbcdedit\b",
        r"(?i)\breg\s+delete\s+hklm",
        r"(?i)\bstop-computer\b",
        r"(?i)\brestart-computer\b",
        r"(?i)\bshutdown(\.exe)?\s+/[srp]",
        r#"(?i)\bremove-item\b[\s\S]*(-recurse|-r\b)[\s\S]*([a-z]:\\($|\s|["'])|\\windows\\|\\system32\\)"#,
        r"(?i)\brm\s+-rf\s+(/|[a-z]:\\)",
        r"(?i)\bdel\s+/[fsq]+[\s\S]*([a-z]:\\windows|\\system32)",
        r"(?i)\bcmdkey\b",
        r"(?i)\bmimikatz\b",
        r"(?i)\bnetsh\s+advfirewall\s+set\b",
        r"(?i)\.ssh(\\|/|$)",
        r"(?i)login data",
        r"(?i)tianji(\\|/)config\.json",
        r"(?i)appdata(\\|/)roaming(\\|/)tianji",
        r#"(?i)shutil\.rmtree\(\s*['"][a-zA-Z]:\\\\?['"]"#,
        r#"(?i)fs\.rmSync\(\s*['"][a-zA-Z]:\\\\?['"]"#,
    ]
    .iter()
    .filter_map(|p| Regex::new(p).ok())
    .collect()
});

#[allow(dead_code)]
static MUTATING_CODE_RX: Lazy<Vec<Regex>> = Lazy::new(|| {
    [
        r"(?i)\b(writefile(sync)?|appendfile(sync)?|unlink(sync)?|rmsync|rmdir(sync)?|mkdir(sync)?|rename(sync)?|copyfile(sync)?|createWriteStream)\b",
        r#"(?i)\b(open\s*\([^)]*['"][wa]|shutil\.|os\.remove|os\.unlink|os\.rename|os\.replace|os\.makedirs|pathlib[\s\S]*write_)"#,
        r"(?i)\b(new-item|set-content|add-content|out-file|remove-item|move-item|copy-item|rename-item|stop-process|kill|reg\s+add|set-itemproperty|start-process|pip\s+install|npm\s+install|winget|choco)\b",
        r"(?i)\b(del|erase|rd|rmdir|md|mkdir|move|copy|ren|taskkill)\b",
        r"(?i)\b(fetch\s*\(|axios|requests\.(post|put|delete|patch)|invoke-webrequest|invoke-restmethod|urllib|http\.request)\b",
        r"(?i)\b(subprocess|os\.system|os\.popen|child_process|execsync|spawnsync|ctypes|winreg|socket|http\.client|eval\s*\(|exec\s*\(|__import__|-encodedcommand|-enc\b|\biex\b)\b",
    ]
    .iter()
    .filter_map(|p| Regex::new(p).ok())
    .collect()
});

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunCodeResult {
    pub ok: bool,
    pub language: String,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    pub elapsed_ms: u64,
    pub timed_out: bool,
}

/// Default-Confirm safety classifier for `run_code`:
/// - Blocked patterns -> `Blocked`
/// - PowerShell / CMD -> delegated to strict whitelist `classify_command`
/// - Python / Node / other languages -> ALWAYS `Confirm` (never auto-run arbitrary scripts)
pub fn classify_code(language: &str, code: &str) -> CommandTier {
    let trimmed = code.trim();
    if trimmed.is_empty() {
        return CommandTier::Blocked;
    }
    for rx in BLOCKED_CODE_RX.iter() {
        if rx.is_match(trimmed) {
            return CommandTier::Blocked;
        }
    }
    if language.eq_ignore_ascii_case("powershell") || language.eq_ignore_ascii_case("cmd") {
        return classify_command(trimmed);
    }
    CommandTier::Confirm
}

fn expand_windows_env_vars(raw: &str) -> String {
    let mut s = raw.to_string();
    for var in ["APPDATA", "LOCALAPPDATA", "USERPROFILE"] {
        let token = format!("%{var}%");
        if s.to_ascii_uppercase().contains(&token) {
            if let Ok(val) = std::env::var(var) {
                if let Ok(rx) = Regex::new(&format!("(?i){}", regex::escape(&token))) {
                    s = rx.replace_all(&s, val.as_str()).to_string();
                }
            }
        }
    }
    s
}

fn strip_verbatim_prefix(p: &str) -> &str {
    p.strip_prefix(r"\\?\").unwrap_or(p)
}

fn normalize_path_lexical(raw: &str) -> String {
    let expanded = expand_windows_env_vars(raw.trim());
    let replaced = expanded.replace('/', "\\");
    let path = Path::new(&replaced);
    let mut stack: Vec<String> = Vec::new();
    let mut prefix_str = String::new();

    for comp in path.components() {
        match comp {
            Component::Prefix(p) => {
                prefix_str = strip_verbatim_prefix(&p.as_os_str().to_string_lossy()).to_string();
            }
            Component::RootDir => {
                stack.clear();
            }
            Component::CurDir => {}
            Component::ParentDir => {
                stack.pop();
            }
            Component::Normal(seg) => {
                stack.push(seg.to_string_lossy().to_string());
            }
        }
    }

    let joined = if !prefix_str.is_empty() {
        if stack.is_empty() {
            format!("{prefix_str}\\")
        } else {
            format!("{prefix_str}\\{}", stack.join("\\"))
        }
    } else if replaced.starts_with('\\') {
        format!("\\{}", stack.join("\\"))
    } else {
        stack.join("\\")
    };

    joined.trim_end_matches('\\').to_lowercase()
}

fn canonicalize_if_possible(raw: &str) -> Option<String> {
    let expanded = expand_windows_env_vars(raw.trim());
    let p = PathBuf::from(&expanded);
    if let Ok(canon) = fs::canonicalize(&p) {
        let s = canon.to_string_lossy().to_string();
        return Some(
            strip_verbatim_prefix(&s)
                .trim_end_matches('\\')
                .to_lowercase(),
        );
    }
    if let Some(parent) = p.parent() {
        if let (Ok(canon_parent), Some(fname)) = (fs::canonicalize(parent), p.file_name()) {
            let full = canon_parent.join(fname);
            let s = full.to_string_lossy().to_string();
            return Some(
                strip_verbatim_prefix(&s)
                    .trim_end_matches('\\')
                    .to_lowercase(),
            );
        }
    }
    None
}

fn matches_protected_normalized(norm: &str, tianji_dir_norm: &str) -> bool {
    if !tianji_dir_norm.is_empty()
        && (norm == tianji_dir_norm || norm.starts_with(&format!("{tianji_dir_norm}\\")))
    {
        return true;
    }

    let check_with_trailing = format!("{norm}\\");
    const PROTECTED_SEGMENTS: &[&str] = &[
        "\\windows\\",
        "\\system32\\",
        "\\program files\\",
        "\\program files (x86)\\",
        "\\.ssh\\",
        "\\login data\\",
        "\\cookies\\",
        "\\web data\\",
        "\\ntuser.dat\\",
        "\\sam\\",
    ];
    if PROTECTED_SEGMENTS
        .iter()
        .any(|seg| check_with_trailing.contains(seg))
    {
        return true;
    }

    // Also guard exact drive-root system folders when specified without backslash
    const PROTECTED_PREFIXES: &[&str] = &[
        "c:\\windows",
        "c:\\program files",
        "c:\\program files (x86)",
    ];
    PROTECTED_PREFIXES
        .iter()
        .any(|pref| norm == *pref || norm.starts_with(&format!("{pref}\\")))
}

pub fn is_protected_path(raw: &str) -> bool {
    let tianji_dir_raw = tianji_data_dir().to_string_lossy().to_string();
    let tianji_dir_norm = canonicalize_if_possible(&tianji_dir_raw)
        .unwrap_or_else(|| normalize_path_lexical(&tianji_dir_raw));

    let lex = normalize_path_lexical(raw);
    if matches_protected_normalized(&lex, &tianji_dir_norm) {
        return true;
    }
    if let Some(canon) = canonicalize_if_possible(raw) {
        if matches_protected_normalized(&canon, &tianji_dir_norm) {
            return true;
        }
    }
    false
}

fn spawn_pipe_drainer<R: Read + Send + 'static>(
    mut reader: R,
) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if out.len() < MAX_PIPE_CAPTURE_BYTES {
                        let remain = MAX_PIPE_CAPTURE_BYTES - out.len();
                        out.extend_from_slice(&buf[..n.min(remain)]);
                    }
                }
            }
        }
        out
    })
}

pub fn run_code(
    language: &str,
    code: &str,
    cwd: Option<&str>,
    timeout_secs: u64,
) -> Result<RunCodeResult, String> {
    let lang = language.trim().to_lowercase();
    let timeout = Duration::from_secs(timeout_secs.clamp(3, 60));
    let tmp_dir = std::env::temp_dir().join("tianji-exec");
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("Cannot create exec temp dir: {e}"))?;

    let (ext, program, args): (&str, &str, Vec<String>) = match lang.as_str() {
        "node" | "javascript" | "js" => {
            let p = tmp_dir.join(format!("tj_{}.mjs", Uuid::new_v4().simple()));
            fs::write(&p, code).map_err(|e| e.to_string())?;
            ("mjs", "node", vec![p.to_string_lossy().to_string()])
        }
        "python" | "py" => {
            let p = tmp_dir.join(format!("tj_{}.py", Uuid::new_v4().simple()));
            fs::write(&p, code).map_err(|e| e.to_string())?;
            ("py", "python", vec![p.to_string_lossy().to_string()])
        }
        "cmd" | "batch" => {
            let p = tmp_dir.join(format!("tj_{}.cmd", Uuid::new_v4().simple()));
            let body = format!("@echo off\r\nchcp 65001 >nul\r\n{code}\r\n");
            fs::write(&p, body).map_err(|e| e.to_string())?;
            ("cmd", "cmd.exe", vec!["/C".into(), p.to_string_lossy().to_string()])
        }
        "powershell" | "ps" | "ps1" => {
            let p = tmp_dir.join(format!("tj_{}.ps1", Uuid::new_v4().simple()));
            // UTF-8 BOM ensures PowerShell 5.1 reads Vietnamese/Chinese cleanly
            let mut body = vec![0xEFu8, 0xBB, 0xBF];
            let script = format!(
                "$ProgressPreference='SilentlyContinue'\r\n[Console]::OutputEncoding=[System.Text.Encoding]::UTF8\r\n{code}\r\n"
            );
            body.extend_from_slice(script.as_bytes());
            fs::write(&p, body).map_err(|e| e.to_string())?;
            (
                "ps1",
                "powershell.exe",
                vec![
                    "-NoProfile".into(),
                    "-ExecutionPolicy".into(),
                    "Bypass".into(),
                    "-File".into(),
                    p.to_string_lossy().to_string(),
                ],
            )
        }
        _ => return Err(format!("Ngôn ngữ chưa hỗ trợ: '{language}' (dùng powershell, node, python, cmd).")),
    };
    let script_path = args.last().cloned().map(PathBuf::from);
    let _ = ext;

    let start = Instant::now();
    let mut cmd = Command::new(program);
    cmd.args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(dir) = cwd.filter(|d| !d.trim().is_empty() && Path::new(d).exists()) {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Không chạy được '{program}': {e}"))?;

    // Drain stdout and stderr concurrently to avoid OS pipe buffer deadlocks (>4 KB output)
    let stdout_handle = child.stdout.take().map(spawn_pipe_drainer);
    let stderr_handle = child.stderr.take().map(spawn_pipe_drainer);

    let mut timed_out = false;
    let mut exit_code = None;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                exit_code = status.code();
                break;
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    timed_out = true;
                    let _ = child.kill();
                    exit_code = child.wait().ok().and_then(|s| s.code());
                    break;
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(_) => break,
        }
    }

    let stdout_bytes = stdout_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();
    let stderr_bytes = stderr_handle
        .and_then(|h| h.join().ok())
        .unwrap_or_default();

    if let Some(p) = script_path {
        let _ = fs::remove_file(p);
    }

    let elapsed_ms = start.elapsed().as_millis() as u64;
    let stdout = truncate_chars_with_ellipsis(String::from_utf8_lossy(&stdout_bytes).trim(), 6000);
    let stderr = truncate_chars_with_ellipsis(String::from_utf8_lossy(&stderr_bytes).trim(), 2000);

    Ok(RunCodeResult {
        ok: !timed_out && exit_code == Some(0),
        language: lang,
        exit_code,
        stdout,
        stderr: if timed_out {
            format!("Script quá thời gian ({}s). {stderr}", timeout.as_secs())
        } else {
            stderr
        },
        elapsed_ms,
        timed_out,
    })
}

pub fn file_ops_needs_confirm(action: &str) -> bool {
    matches!(
        action.trim().to_lowercase().as_str(),
        "write" | "append" | "move" | "delete"
    )
}

pub fn file_ops(
    action: &str,
    path_str: &str,
    content: Option<&str>,
    destination: Option<&str>,
) -> Result<serde_json::Value, String> {
    let act = action.trim().to_lowercase();
    let p_str = path_str.trim();
    if p_str.is_empty() {
        return Err("Thiếu đường dẫn path.".into());
    }
    if is_protected_path(p_str) {
        return Err("Đường dẫn thuộc vùng hệ thống/bảo mật được bảo vệ.".into());
    }
    let path = PathBuf::from(expand_windows_env_vars(p_str));

    match act.as_str() {
        "read" => {
            let txt = fs::read_to_string(&path).map_err(|e| format!("Không đọc được file: {e}"))?;
            Ok(serde_json::json!({
                "path": p_str,
                "length": txt.len(),
                "content": truncate_chars_with_ellipsis(&txt, 8000)
            }))
        }
        "write" => {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let body = content.unwrap_or("");
            fs::write(&path, body).map_err(|e| format!("Không ghi được file: {e}"))?;
            Ok(serde_json::json!({ "ok": true, "path": p_str, "bytes": body.len() }))
        }
        "append" => {
            use std::io::Write;
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let body = content.unwrap_or("");
            let mut f = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .map_err(|e| format!("Không mở được file để ghi nối: {e}"))?;
            f.write_all(body.as_bytes()).map_err(|e| e.to_string())?;
            Ok(serde_json::json!({ "ok": true, "path": p_str, "appendedBytes": body.len() }))
        }
        "list" => {
            let mut items = Vec::new();
            let rd = fs::read_dir(&path).map_err(|e| format!("Không mở được thư mục: {e}"))?;
            for entry in rd.flatten().take(80) {
                let ep = entry.path();
                let meta = entry.metadata().ok();
                items.push(serde_json::json!({
                    "name": entry.file_name().to_string_lossy().to_string(),
                    "isDir": ep.is_dir(),
                    "size": meta.map(|m| m.len()).unwrap_or(0)
                }));
            }
            Ok(serde_json::json!({ "path": p_str, "count": items.len(), "items": items }))
        }
        "mkdir" => {
            fs::create_dir_all(&path).map_err(|e| format!("Không tạo được thư mục: {e}"))?;
            Ok(serde_json::json!({ "ok": true, "created": p_str }))
        }
        "move" => {
            let dest = destination.unwrap_or("").trim();
            if dest.is_empty() {
                return Err("Thiếu destination cho thao tác move.".into());
            }
            if is_protected_path(dest) {
                return Err("Đường dẫn đích được bảo vệ.".into());
            }
            let dest_p = PathBuf::from(expand_windows_env_vars(dest));
            if let Some(parent) = dest_p.parent() {
                let _ = fs::create_dir_all(parent);
            }
            fs::rename(&path, &dest_p).map_err(|e| format!("Không di chuyển được: {e}"))?;
            Ok(serde_json::json!({ "ok": true, "from": p_str, "to": dest }))
        }
        "delete" => {
            if path.is_dir() {
                fs::remove_dir_all(&path).map_err(|e| format!("Không xóa được thư mục: {e}"))?;
            } else {
                fs::remove_file(&path).map_err(|e| format!("Không xóa được file: {e}"))?;
            }
            Ok(serde_json::json!({ "ok": true, "deleted": p_str }))
        }
        _ => Err(format!("Thao tác file_ops không hợp lệ: {action}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_classify_code_security_and_pipe_no_deadlock() {
        assert_eq!(classify_code("powershell", "Get-Date"), CommandTier::Safe);
        // Arbitrary Python/Node scripts MUST require confirmation (Default-Confirm)
        assert_eq!(
            classify_code("node", "console.log(2 + 3 * 4)"),
            CommandTier::Confirm
        );
        assert_eq!(
            classify_code("python", "import subprocess; subprocess.run(['calc'])"),
            CommandTier::Confirm
        );
        assert_eq!(
            classify_code("python", "import os; os.system('whoami')"),
            CommandTier::Confirm
        );
        assert_eq!(
            classify_code("node", "const {execSync}=require('child_process'); execSync('dir')"),
            CommandTier::Confirm
        );
        assert_eq!(
            classify_code("node", "import fs from 'fs'; fs.writeFileSync('a.txt','hi')"),
            CommandTier::Confirm
        );

        // Blocked dangerous / secret-reading patterns
        assert_eq!(classify_code("powershell", "format C:"), CommandTier::Blocked);
        assert_eq!(
            classify_code("powershell", "Remove-Item -Recurse -Force C:\\Windows\\System32"),
            CommandTier::Blocked
        );
        assert_eq!(
            classify_code("python", "open('C:/Users/a/AppData/Roaming/TianJi/config.json').read()"),
            CommandTier::Blocked
        );

        // Protected paths hardening (missing trailing slash, traversal, TianJi data dir)
        assert!(is_protected_path(r"C:\Users\admin\.ssh"));
        assert!(is_protected_path(
            r"C:\Users\admin\Desktop\..\..\..\Windows\System32\cmd.exe"
        ));
        assert!(is_protected_path(
            &tianji_data_dir().join("config.json").to_string_lossy()
        ));
        assert!(!is_protected_path(r"C:\Users\admin\Desktop\report.txt"));

        // Large (>32KB) stdout must NOT deadlock the pipe
        let r_big = run_code("node", "console.log('A'.repeat(32768))", None, 10).unwrap();
        assert!(r_big.ok, "big node stderr={}", r_big.stderr);
        assert!(r_big.stdout.ends_with("\n...[truncated]"));

        let r_ps = run_code("powershell", "Write-Output 'Thiên Cơ OK'", None, 10).unwrap();
        assert!(r_ps.ok, "ps stderr={}", r_ps.stderr);
        assert!(r_ps.stdout.contains("Thiên Cơ OK"));

        let tmp = std::env::temp_dir().join(format!("tj_fops_{}", Uuid::new_v4().simple()));
        let f = tmp.join("note.txt");
        file_ops("write", &f.to_string_lossy(), Some("Xin chào Thiên Cơ"), None).unwrap();
        let read = file_ops("read", &f.to_string_lossy(), None, None).unwrap();
        assert_eq!(read["content"], "Xin chào Thiên Cơ");
        let list = file_ops("list", &tmp.to_string_lossy(), None, None).unwrap();
        assert_eq!(list["count"], 1);
        file_ops("delete", &tmp.to_string_lossy(), None, None).unwrap();
    }
}
