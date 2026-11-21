//! t3code-claude-trim: a pass-through wrapper for claude.exe, used as T3 Code's Claude
//! binary path.
//!
//! T3 Code hands its extra instructions to the Agent SDK as
//! `systemPrompt.append`, and the SDK sends them to Claude Code as
//! `appendSystemPrompt` in the first stdin message, an `initialize` control
//! request. This wrapper rewrites only that field, removing what concerns
//! denied tools (see filter.rs). Everything else passes through untouched:
//! - stdout and stderr are inherited, so the wrapper never sees them;
//! - stdin is relayed line by line until `initialize` has passed, then copied raw.
//!
//! Any surprise (no `initialize`, a renamed field, invalid JSON) forwards the
//! original bytes unchanged, so the worst case is the full prompt.
//!
//! Denied tools come from, merged:
//! - `permissions.deny` in ~/.claude/settings.json (or $CLAUDE_CONFIG_DIR) and in
//!   the working directory's .claude/settings.json and .claude/settings.local.json,
//!   plus `disableWorkflows` (Workflow) and `disableArtifact` (Artifact*);
//! - `--disallowedTools` arguments the caller already passes;
//! - `--trim-deny <groups or patterns>` and $T3TRIM_DENY, comma-separated.
//!   These are consumed here and also passed on as `--disallowedTools`, so the
//!   tools themselves are removed too. Groups: see filter::GROUPS.
//!
//! Other options (consumed, never passed to claude):
//! - `--trim-off` or T3TRIM_DISABLE=1: pass everything through unchanged
//! - `--trim-preview <file>`: print <file> filtered with the current policy, and
//!   what was removed, without starting claude
//! - `--trim-help`: list the options and groups
//!
//! Environment:
//! - T3TRIM_TARGET: the real Claude Code binary (default: ~/.local/bin/claude[.exe])
//! - T3TRIM_LOG: append what each session's rewrite removed to this file

mod filter;

use std::env;
use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{exit, Command, Stdio};
use std::thread;

use filter::Policy;

/// `initialize` is the first message; stop looking after a few lines.
const SCAN_LINES: usize = 8;

struct Options {
    passthrough: Vec<OsString>,
    trim_deny: Vec<String>,
    preview: Option<PathBuf>,
    off: bool,
    help: bool,
}

fn main() {
    let opts = parse_args();
    if opts.help {
        print_help();
        return;
    }
    let caller_denied = disallowed_args(&opts.passthrough);
    let mut patterns = settings_patterns();
    patterns.extend(caller_denied);
    patterns.extend(opts.trim_deny.iter().cloned());
    let policy = Policy::new(filter::dedup(patterns));

    if let Some(path) = opts.preview {
        preview(&policy, &path);
        return;
    }

    let mut args = opts.passthrough;
    if !opts.trim_deny.is_empty() {
        // `=` keeps the variadic flag from swallowing whatever argument follows.
        let mut flag = OsString::from("--disallowedTools=");
        flag.push(opts.trim_deny.join(","));
        args.insert(0, flag);
    }

    let target = env::var_os("T3TRIM_TARGET").map_or_else(default_target, PathBuf::from);

    #[cfg(windows)]
    kill_children_with_me();

    let mut child = match Command::new(&target)
        .args(&args)
        .stdin(Stdio::piped())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => {
            eprintln!(
                "t3code-claude-trim: cannot start {}: {err}",
                target.display()
            );
            exit(127);
        }
    };

    let child_stdin = child.stdin.take().expect("piped stdin");
    let rewrite = !opts.off;
    thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || relay_stdin(child_stdin, rewrite.then_some(policy)))
        .expect("stdin thread");

    let code = match child.wait() {
        Ok(status) => status.code().unwrap_or(1),
        Err(_) => 1,
    };
    exit(code);
}

fn parse_args() -> Options {
    let mut opts = Options {
        passthrough: Vec::new(),
        trim_deny: Vec::new(),
        preview: None,
        off: env::var_os("T3TRIM_DISABLE").is_some_and(|v| v == "1"),
        help: false,
    };
    if let Some(v) = env::var_os("T3TRIM_DENY") {
        add_deny(&mut opts.trim_deny, &v.to_string_lossy());
    }
    let mut it = env::args_os().skip(1);
    while let Some(arg) = it.next() {
        let s = arg.to_string_lossy();
        if s == "--trim-deny" {
            if let Some(v) = it.next() {
                add_deny(&mut opts.trim_deny, &v.to_string_lossy());
            }
        } else if let Some(v) = s.strip_prefix("--trim-deny=") {
            add_deny(&mut opts.trim_deny, v);
        } else if s == "--trim-preview" {
            opts.preview = it.next().map(PathBuf::from);
        } else if let Some(v) = s.strip_prefix("--trim-preview=") {
            opts.preview = Some(PathBuf::from(v));
        } else if s == "--trim-off" {
            opts.off = true;
        } else if s == "--trim-help" {
            opts.help = true;
        } else {
            opts.passthrough.push(arg);
        }
    }
    opts.trim_deny = filter::dedup(std::mem::take(&mut opts.trim_deny));
    opts
}

/// Group names expand to their patterns; a bare snake_case name means a T3
/// tool; anything else is a deny pattern as written.
fn add_deny(out: &mut Vec<String>, list: &str) {
    for item in list
        .split([',', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        if let Some(patterns) = filter::group(item) {
            out.extend(patterns.iter().map(|p| p.to_string()));
        } else if item
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'*')
            && item.contains('_')
        {
            out.push(format!("mcp__t3-code__{item}"));
        } else {
            out.push(item.to_string());
        }
    }
}

/// Values of `--disallowedTools` / `--disallowed-tools` already in the arguments.
fn disallowed_args(args: &[OsString]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let s = args[i].to_string_lossy();
        let name = s.split('=').next().unwrap_or_default();
        if name == "--disallowedTools" || name == "--disallowed-tools" {
            if let Some((_, v)) = s.split_once('=') {
                out.extend(split_list(v));
            } else {
                while i + 1 < args.len() && !args[i + 1].to_string_lossy().starts_with('-') {
                    i += 1;
                    out.extend(split_list(&args[i].to_string_lossy()));
                }
            }
        }
        i += 1;
    }
    out
}

fn split_list(v: &str) -> Vec<String> {
    v.split([',', ' '])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn home() -> Option<PathBuf> {
    env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// Where Claude Code's native installer puts it.
fn default_target() -> PathBuf {
    let exe = if cfg!(windows) {
        "claude.exe"
    } else {
        "claude"
    };
    home().map_or_else(
        || PathBuf::from(exe),
        |h| h.join(".local").join("bin").join(exe),
    )
}

fn print_help() {
    println!(
        "t3code-claude-trim {}: runs Claude Code and removes T3 Code's instructions for denied tools

Options (all other arguments go to Claude Code):
  --trim-deny <list>     comma-separated groups, T3 tool names or deny patterns to remove
  --trim-preview <file>  print <file> as it would be filtered, then exit
  --trim-off             pass everything through unchanged
  --trim-help            show this help

Environment: T3TRIM_TARGET (Claude Code binary), T3TRIM_DENY, T3TRIM_LOG,
T3TRIM_DISABLE=1

Groups:",
        env!("CARGO_PKG_VERSION")
    );
    for (name, patterns) in filter::GROUPS {
        println!("  {name:<16} {}", patterns.join(" "));
    }
}

fn settings_patterns() -> Vec<String> {
    let config_dir = env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .or_else(|| home().map(|h| h.join(".claude")));
    let mut files = Vec::new();
    if let Some(dir) = config_dir {
        files.push(dir.join("settings.json"));
    }
    if let Ok(cwd) = env::current_dir() {
        files.push(cwd.join(".claude").join("settings.json"));
        files.push(cwd.join(".claude").join("settings.local.json"));
    }
    let mut out = Vec::new();
    for file in files {
        read_settings(&file, &mut out);
    }
    out
}

fn read_settings(path: &Path, out: &mut Vec<String>) {
    let Ok(text) = fs::read_to_string(path) else {
        return;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return;
    };
    if let Some(deny) = json.pointer("/permissions/deny").and_then(|d| d.as_array()) {
        out.extend(deny.iter().filter_map(|v| v.as_str()).map(String::from));
    }
    if json.get("disableWorkflows").and_then(|v| v.as_bool()) == Some(true) {
        out.push("Workflow".into());
    }
    if json.get("disableArtifact").and_then(|v| v.as_bool()) == Some(true) {
        out.push("Artifact*".into());
    }
}

fn preview(policy: &Policy, path: &Path) {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(err) => {
            eprintln!("t3code-claude-trim: cannot read {}: {err}", path.display());
            exit(2);
        }
    };
    let (out, dropped) = filter::filter(policy, &text);
    print!("{out}");
    eprintln!(
        "\n--- {} -> {} bytes; removed {}:",
        text.len(),
        out.len(),
        dropped.len()
    );
    for d in dropped {
        eprintln!("  - {d}");
    }
}

/// Relays stdin to the child. Lines are inspected only until `initialize` has
/// passed; after that it is a plain byte copy.
fn relay_stdin(mut out: std::process::ChildStdin, policy: Option<Policy>) {
    let stdin = io::stdin();
    let mut reader = BufReader::with_capacity(64 * 1024, stdin.lock());
    if let Some(policy) = policy {
        let mut line = Vec::new();
        for _ in 0..SCAN_LINES {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            let (bytes, done) = match rewrite_initialize(&policy, &line) {
                Some(new_line) => (new_line, true),
                None => (std::mem::take(&mut line), false),
            };
            if out.write_all(&bytes).and_then(|_| out.flush()).is_err() {
                return;
            }
            if done {
                break;
            }
        }
    }
    // Raw copy for the rest of the session; drops `out` (EOF to the child) at the end.
    let mut buf = [0u8; 16 * 1024];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => return,
            Ok(n) => {
                if out.write_all(&buf[..n]).and_then(|_| out.flush()).is_err() {
                    return;
                }
            }
        }
    }
}

/// Returns the rewritten line when `line` is the `initialize` control request.
/// A request with nothing to remove is returned as is, so the scan still stops.
fn rewrite_initialize(policy: &Policy, line: &[u8]) -> Option<Vec<u8>> {
    if !line.windows(12).any(|w| w == b"\"initialize\"") {
        return None;
    }
    let mut msg: serde_json::Value = serde_json::from_slice(line).ok()?;
    let request = msg.get_mut("request")?;
    if request.get("subtype")?.as_str()? != "initialize" {
        return None;
    }
    let Some(append) = request.get("appendSystemPrompt").and_then(|v| v.as_str()) else {
        return Some(line.to_vec());
    };
    let (trimmed, dropped) = filter::filter(policy, append);
    if dropped.is_empty() {
        return Some(line.to_vec());
    }
    log(append.len(), trimmed.len(), &dropped);
    request["appendSystemPrompt"] = serde_json::Value::String(trimmed);
    let mut bytes = serde_json::to_vec(&msg).ok()?;
    if line.ends_with(b"\r\n") {
        bytes.extend_from_slice(b"\r\n");
    } else if line.ends_with(b"\n") {
        bytes.push(b'\n');
    }
    Some(bytes)
}

fn log(before: usize, after: usize, dropped: &[String]) {
    let Some(path) = env::var_os("T3TRIM_LOG") else {
        return;
    };
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let _ = writeln!(
            file,
            "{secs} appendSystemPrompt {before} -> {after} bytes, removed {}:",
            dropped.len()
        );
        for d in dropped {
            let _ = writeln!(file, "  - {d}");
        }
    }
}

/// Puts this process in a job that kills everything in it when the last handle
/// closes, so claude.exe and its children never outlive the wrapper if T3
/// terminates it. Nested jobs work on Windows 8 and later.
#[cfg(windows)]
fn kill_children_with_me() {
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
        SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        if job.is_null() {
            return;
        }
        let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &info as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        // The handle is intentionally leaked: it closes when this process exits.
        AssignProcessToJobObject(job, GetCurrentProcess());
    }
}
