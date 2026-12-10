//! Claude CLI 呼叫器（translation-spec P3）。
//! D1：Windows 程式以 `wsl.exe --cd <WSL 路徑> -e <claude 路徑>` 呼叫；claude 路徑讀自 `translate_config.json`（`claude_path` 模組）。
//! prompt 由 stdin 傳入（中文與換行不經命令列）；全域同時只有 1 個呼叫；逾時或 schema 錯誤重試 1 次；
//! 每次呼叫用 `<app_data>/translate_tmp/<job_id>/` 當工作目錄，結束後一律刪除。

use super::cli_classify::{classify, ErrorKind};
use super::prompt::SYSTEM_PROMPT;
use super::validate::Finding;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::Mutex;

/// 怎麼啟動 claude
#[derive(Debug, Clone)]
pub enum Launcher {
    /// 正式：`wsl.exe --cd <工作目錄的 WSL 路徑> -e <claude>`
    Wsl { wsl_exe: String, claude: String },
    /// 測試：直接執行（假的 claude 腳本），工作目錄用 current_dir
    #[cfg(test)]
    Direct { program: PathBuf },
}

#[derive(Debug, Clone)]
pub struct CliConfig {
    pub launcher: Launcher,
    pub model: String,
    pub timeout: Duration,
    /// 可重試錯誤的重試次數（不含第一次）
    pub retries: u32,
    /// 暫存資料夾的上層（每次呼叫在底下建 <job_id>）
    pub tmp_root: PathBuf,
}

impl CliConfig {
    /// 正式設定（D1、D7）：不在執行時自動猜測；claude 路徑讀自目前資料夾的設定檔
    pub fn wsl_default() -> Self {
        Self {
            launcher: Launcher::Wsl { wsl_exe: "wsl.exe".into(), claude: super::claude_path::claude_in(Path::new(".")) },
            model: "claude-opus-5-5".into(),
            timeout: Duration::from_secs(120), // 【未驗證】
            retries: 1,
            tmp_root: PathBuf::from("translate_tmp"),
        }
    }
}

#[derive(Debug)]
pub struct CallSuccess<T> {
    pub value: T,
    pub attempts: u32,
    pub cost_usd: f64,
}

#[derive(Debug, PartialEq)]
pub struct CallFailure {
    pub kind: ErrorKind,
    pub message: String,
    pub attempts: u32,
}

/// 全域只允許 1 個呼叫在執行
static CALL_LOCK: Mutex<()> = Mutex::const_new(());
static JOB_SEQ: AtomicU64 = AtomicU64::new(0);

/// Windows 路徑 → WSL 路徑（`C:\Users\x` → `/mnt/c/Users/x`）；不是磁碟代號開頭的路徑原樣傳回
pub fn to_wsl_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let rest = s[2..].replace('\\', "/");
        format!("/mnt/{}{}", (bytes[0] as char).to_ascii_lowercase(), rest)
    } else {
        s.to_owned()
    }
}

/// 工作目錄；離開作用域時刪除（成功、失敗、逾時都一樣）
struct JobDir(PathBuf);

impl JobDir {
    fn create(root: &Path) -> Result<Self, CallFailure> {
        let root = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
        let id = format!("{}-{}", chrono::Local::now().format("%Y%m%d%H%M%S%3f"), JOB_SEQ.fetch_add(1, Ordering::Relaxed));
        let dir = root.join(id);
        std::fs::create_dir_all(&dir).map_err(|e| CallFailure {
            kind: ErrorKind::Other,
            message: format!("建立暫存資料夾失敗：{}（{}）", dir.display(), e),
            attempts: 0,
        })?;
        Ok(Self(dir))
    }
}

impl Drop for JobDir {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_dir_all(&self.0) {
            eprintln!("刪除翻譯暫存資料夾失敗：{}（{}）", self.0.display(), e);
        }
    }
}

/// 逾時後重試前的等待（P5 r1 後使用者裁示）
const TIMEOUT_RETRY_DELAY: Duration = Duration::from_secs(1);

/// 基本回合數；讀檔（圖片切段）時每個檔案再加 1 回合（P5 r1 後使用者裁示：依需要調整，不寫死 3）
const BASE_MAX_TURNS: u32 = 3;

/// 呼叫前放進工作目錄的檔案（P5 圖片切段），Claude 以 Read 工具讀取；呼叫結束隨工作目錄一起刪除
pub struct InputFile {
    pub name: String,
    pub bytes: Vec<u8>,
}

/// 一次呼叫的參數
#[derive(Clone, Copy)]
struct Invocation<'a> {
    json_schema: Option<&'a str>,
    max_turns: u32,
}

fn claude_args(config: &CliConfig, inv: Invocation) -> Vec<String> {
    let max_turns = inv.max_turns.to_string();
    let mut args: Vec<String> = [
        "-p", "--output-format", "json", "--model", &config.model, "--strict-mcp-config", "--setting-sources", "project",
        "--no-session-persistence", "--allowedTools", "Read", "--disallowedTools", "Bash,Write,Edit", "--max-turns", &max_turns,
        "--append-system-prompt", SYSTEM_PROMPT,
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if let Some(schema) = inv.json_schema {
        args.extend(["--json-schema".to_owned(), schema.to_owned()]);
    }
    args
}

/// 工作目錄在 claude 那一端看到的絕對路徑（prompt 裡要給 Read 工具用）
fn path_for_claude(config: &CliConfig, dir: &Path) -> String {
    match &config.launcher {
        Launcher::Wsl { .. } => to_wsl_path(dir),
        #[cfg(test)]
        Launcher::Direct { .. } => dir.to_string_lossy().into_owned(),
    }
}

fn build_command(config: &CliConfig, dir: &Path, inv: Invocation) -> Command {
    let mut cmd = match &config.launcher {
        Launcher::Wsl { wsl_exe, claude } => {
            let mut c = Command::new(wsl_exe);
            c.args(["--cd", &to_wsl_path(dir), "-e", claude]);
            c
        }
        #[cfg(test)]
        Launcher::Direct { program } => {
            let mut c = Command::new(program);
            c.current_dir(dir);
            c
        }
    };
    cmd.args(claude_args(config, inv))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW：不跳出主控台視窗
    cmd
}

/// 單次執行：回傳 claude 輸出的內容字串，或錯誤分類
async fn run_once(config: &CliConfig, dir: &Path, prompt: &str, inv: Invocation<'_>) -> Result<(String, f64), (ErrorKind, String)> {
    let mut child = build_command(config, dir, inv)
        .spawn()
        .map_err(|e| (ErrorKind::Other, format!("無法啟動 Claude：{}", e)))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(prompt.as_bytes()).await.map_err(|e| (ErrorKind::Other, format!("傳送 prompt 失敗：{}", e)))?;
    }
    let output = match tokio::time::timeout(config.timeout, child.wait_with_output()).await {
        Ok(out) => out.map_err(|e| (ErrorKind::Other, format!("等待 Claude 失敗：{}", e)))?,
        Err(_) => return Err((ErrorKind::Timeout, format!("超過 {} 秒沒有回應", config.timeout.as_secs()))),
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    classify(&stdout, &stderr).map(|p| (p.text, p.cost_usd))
}

/// 呼叫 claude 並用 `parse` 檢查格式（P2 schema）；逾時或格式錯誤重試，其餘錯誤直接回報
pub async fn call<T>(
    config: &CliConfig,
    prompt: &str,
    json_schema: Option<&str>,
    parse: impl Fn(&str) -> Result<T, Finding>,
) -> Result<CallSuccess<T>, CallFailure> {
    call_with_files(config, &[], |_| prompt.to_owned(), json_schema, parse).await
}

/// 同 `call`，但先把 `files` 寫進工作目錄；`prompt` 收到工作目錄在 claude 端的絕對路徑。
/// 每個檔案多給 1 回合（Read），回合數 = 3 + 檔案數。
pub async fn call_with_files<T>(
    config: &CliConfig,
    files: &[InputFile],
    prompt: impl FnOnce(&str) -> String,
    json_schema: Option<&str>,
    parse: impl Fn(&str) -> Result<T, Finding>,
) -> Result<CallSuccess<T>, CallFailure> {
    let _guard = CALL_LOCK.lock().await;
    let dir = JobDir::create(&config.tmp_root)?;
    for f in files {
        std::fs::write(dir.0.join(&f.name), &f.bytes).map_err(|e| CallFailure {
            kind: ErrorKind::Other,
            message: format!("寫入暫存檔失敗：{}（{}）", f.name, e),
            attempts: 0,
        })?;
    }
    let prompt = prompt(&path_for_claude(config, &dir.0));
    let inv = Invocation { json_schema, max_turns: BASE_MAX_TURNS + files.len() as u32 };
    let mut attempts = 0;
    loop {
        attempts += 1;
        let outcome = run_once(config, &dir.0, &prompt, inv)
            .await
            .and_then(|(text, cost)| parse(&text).map(|v| (v, cost)).map_err(|f| (ErrorKind::Schema, f.message)));
        match outcome {
            Ok((value, cost_usd)) => return Ok(CallSuccess { value, attempts, cost_usd }),
            Err((kind, message)) if !kind.retryable() || attempts > config.retries => {
                return Err(CallFailure { kind, message, attempts });
            }
            // 逾時：上一次的 claude 被結束後約 1 秒內才消失（P5 實測），先等它結束再重試，維持同時只有 1 個
            Err((ErrorKind::Timeout, _)) => tokio::time::sleep(TIMEOUT_RETRY_DELAY).await,
            Err(_) => continue,
        }
    }
}

#[cfg(test)]
#[path = "cli_tests.rs"]
pub(crate) mod tests;
