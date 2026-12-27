//! P3 呼叫器測試：假的 claude 腳本模擬各種回應，檢查分類、重試次數、參數與暫存資料夾。

use super::*;
use crate::translate::schema::{parse_text_output, TextOutput};
use std::fs;

const GOOD: &str = r#"{"type":"result","subtype":"success","is_error":false,"api_error_status":null,"result":"{\"features\": \"a\", \"specs\": \"b\", \"description\": \"c\", \"title_zh\": \"濾水壺\", \"seo_title\": \"濾水壺推薦\", \"seo_description\": \"說明\", \"handle_keywords\": \"water-filter-pitcher\", \"tags\": [\"濾水壺\", \"淨水\", \"廚房\", \"居家\", \"選物\"]}","structured_output":{"features":"a","specs":"b","description":"c","title_zh":"濾水壺","seo_title":"濾水壺推薦","seo_description":"說明","handle_keywords":"water-filter-pitcher","tags":["濾水壺","淨水","廚房","居家","選物"]},"total_cost_usd":0.05}"#;
pub(crate) const AUTH: &str = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":401,"result":"Failed to authenticate. API Error: 401 OAuth access token has expired. Re-authenticate to continue."}"#;
const NOT_LOGGED_IN: &str = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":null,"result":"Not logged in · Please run /login"}"#;
const QUOTA: &str = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"result":"You're out of usage credits."}"#;
pub(crate) const OFFLINE: &str = r#"{"type":"result","subtype":"success","is_error":true,"api_error_status":null,"result":"API Error: Connection error. getaddrinfo ENOTFOUND api.anthropic.com"}"#;
const BAD_JSON: &str = r#"{"type":"result","subtype":"success","is_error":false,"api_error_status":null,"result":"這不是 JSON"}"#;

/// 每個測試一個沙盒：假腳本、呼叫次數紀錄、參數與工作目錄紀錄、tmp_root
pub(crate) struct Sandbox {
    pub(crate) root: PathBuf,
}

impl Sandbox {
    pub(crate) fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("shopify_lister_p3_{}_{}", name, crate::test_dirs::run_id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        Self { root }
    }

    /// `body` 是腳本主體（stdin 已讀掉；$CALLS 第幾次呼叫）
    pub(crate) fn config(&self, body: &str, timeout_ms: u64) -> CliConfig {
        let script = self.root.join("fake-claude.sh");
        let log = self.root.join("calls.log");
        let text = format!(
            "#!/usr/bin/env bash\ncat > /dev/null\necho x >> '{log}'\nCALLS=$(wc -l < '{log}')\npwd > '{root}/pwd.txt'\nprintf '%s\\n' \"$@\" > '{root}/args.txt'\n{body}\n",
            log = log.display(),
            root = self.root.display(),
            body = body
        );
        fs::write(&script, text).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        }
        CliConfig {
            launcher: Launcher::Direct { program: script },
            model: "claude-opus-5-5".into(),
            timeout: Duration::from_millis(timeout_ms),
            retries: 1,
            tmp_root: self.root.join("translate_tmp"),
        }
    }

    pub(crate) fn calls(&self) -> usize {
        fs::read_to_string(self.root.join("calls.log")).map(|s| s.lines().count()).unwrap_or(0)
    }

    pub(crate) fn read(&self, name: &str) -> String {
        fs::read_to_string(self.root.join(name)).unwrap_or_default()
    }

    /// 暫存資料夾底下不可留下任何 job 資料夾
    pub(crate) fn assert_tmp_clean(&self) {
        let left: Vec<_> = fs::read_dir(self.root.join("translate_tmp")).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        assert!(left.is_empty(), "暫存資料夾未刪除：{:?}", left);
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub(crate) fn echo(json: &str) -> String {
    format!("cat <<'JSON'\n{}\nJSON", json)
}

async fn run(config: &CliConfig) -> Result<CallSuccess<TextOutput>, CallFailure> {
    call(config, "原文", Some(r#"{"type":"object"}"#), parse_text_output).await
}

#[tokio::test]
async fn success_returns_structured_output_once() {
    let sb = Sandbox::new("success");
    let cfg = sb.config(&echo(GOOD), 5_000);
    let ok = run(&cfg).await.expect("應成功");
    assert_eq!(ok.value.features, "a");
    assert_eq!(ok.value.title_zh, "濾水壺");
    assert_eq!(ok.value.tags.len(), 5);
    assert_eq!((ok.attempts, sb.calls()), (1, 1));
    assert!((ok.cost_usd - 0.05).abs() < 1e-9);
    let args = sb.read("args.txt");
    for expected in ["-p", "--output-format\njson", "--model\nclaude-opus-5-5", "--strict-mcp-config", "--setting-sources\nproject",
        "--no-session-persistence", "--allowedTools\nRead", "--disallowedTools\nBash,Write,Edit", "--max-turns\n3",
        "--append-system-prompt", "--json-schema\n{\"type\":\"object\"}"] {
        assert!(args.contains(expected), "參數缺少 {:?}：\n{}", expected, args);
    }
    assert!(sb.read("pwd.txt").trim().starts_with(&sb.root.join("translate_tmp").display().to_string()), "工作目錄應在 translate_tmp 底下");
    sb.assert_tmp_clean();
}

/// 逾時要留給假腳本「啟動 bash → 讀完 stdin → 寫 calls.log」的時間：機器忙時 300 ms 不夠，
/// 腳本還沒記到呼叫就被砍，calls 會少算（P7a r1 質詢 3；翻譯規格 P7 裁示 7）。改成 2 秒、腳本睡 30 秒。
/// 用 `exec`：bash 本身換成 sleep，逾時被砍時一起結束，不留孤兒 sleep（P7b r1 質詢 2）。
const TIMEOUT_MS: u64 = 2_000;

#[tokio::test]
async fn timeout_retries_once_then_fails() {
    let sb = Sandbox::new("timeout");
    let cfg = sb.config("exec sleep 30", TIMEOUT_MS);
    let started = std::time::Instant::now();
    let err = run(&cfg).await.unwrap_err();
    assert_eq!((err.kind, err.attempts, sb.calls()), (ErrorKind::Timeout, 2, 2));
    assert!(started.elapsed() >= Duration::from_millis(TIMEOUT_MS * 2 + 1000), "逾時後要等 1 秒再重試：{:?}", started.elapsed());
    sb.assert_tmp_clean();
}

#[tokio::test]
async fn auth_error_is_not_retried() {
    for (name, body) in [("auth401", AUTH), ("auth_login", NOT_LOGGED_IN)] {
        let sb = Sandbox::new(name);
        let err = run(&sb.config(&echo(body), 5_000)).await.unwrap_err();
        assert_eq!((err.kind, err.attempts, sb.calls()), (ErrorKind::Auth, 1, 1), "{}", name);
        sb.assert_tmp_clean();
    }
}

#[tokio::test]
async fn bad_json_retries_once_as_schema_error() {
    let sb = Sandbox::new("badjson");
    let err = run(&sb.config(&echo(BAD_JSON), 5_000)).await.unwrap_err();
    assert_eq!((err.kind, err.attempts, sb.calls()), (ErrorKind::Schema, 2, 2));
    sb.assert_tmp_clean();
}

#[tokio::test]
async fn schema_error_then_success_on_retry() {
    let sb = Sandbox::new("retry_ok");
    let body = format!("if [ \"$CALLS\" -eq 1 ]; then\n{}\nelse\n{}\nfi", echo(BAD_JSON), echo(GOOD));
    let ok = run(&sb.config(&body, 5_000)).await.expect("第二次應成功");
    assert_eq!((ok.attempts, sb.calls()), (2, 2));
    sb.assert_tmp_clean();
}

#[tokio::test]
async fn quota_offline_mount_other_are_not_retried() {
    let cases = [
        ("quota", echo(QUOTA), ErrorKind::Quota),
        ("offline", echo(OFFLINE), ErrorKind::Offline),
        ("mount", "echo 'chdir(/mnt/c/x) failed: Input/output error' >&2\nexit 1".to_owned(), ErrorKind::Mount),
        ("other", "echo 'segfault' >&2\nexit 2".to_owned(), ErrorKind::Other),
    ];
    for (name, body, kind) in cases {
        let sb = Sandbox::new(name);
        let err = run(&sb.config(&body, 5_000)).await.unwrap_err();
        assert_eq!((err.kind, err.attempts, sb.calls()), (kind, 1, 1), "{}：{}", name, err.message);
        sb.assert_tmp_clean();
    }
}

#[tokio::test]
async fn calls_run_one_at_a_time() {
    let sb = Sandbox::new("serial");
    let marker = sb.root.join("running");
    let body = format!(
        "if [ -e '{m}' ]; then echo overlap >> '{r}/overlap.txt'; fi\ntouch '{m}'\nsleep 0.3\nrm '{m}'\n{good}",
        m = marker.display(),
        r = sb.root.display(),
        good = echo(GOOD)
    );
    let cfg = sb.config(&body, 5_000);
    let (a, b, c) = tokio::join!(run(&cfg), run(&cfg), run(&cfg));
    assert!(a.is_ok() && b.is_ok() && c.is_ok());
    assert_eq!(sb.calls(), 3);
    assert!(sb.read("overlap.txt").is_empty(), "同時有兩個呼叫在執行");
    sb.assert_tmp_clean();
}

#[test]
fn windows_paths_convert_to_wsl() {
    assert_eq!(to_wsl_path(Path::new(r"C:\Users\someone\AppData\Local\ShopifyLister\translate_tmp\1")), "/mnt/c/Users/someone/AppData/Local/ShopifyLister/translate_tmp/1");
    assert_eq!(to_wsl_path(Path::new(r"\\?\D:\x\y.jpg")), "/mnt/d/x/y.jpg");
    assert_eq!(to_wsl_path(Path::new("/home/someone/x")), "/home/someone/x");
}

/// 真實呼叫冒煙測試（會用到 Claude Pro 額度）。
/// 執行：`cargo test claude_smoke_real_call -- --ignored --nocapture`；也可交叉編譯成 Windows 測試執行檔，在 /mnt/c 底下執行。
#[tokio::test]
#[ignore = "真實呼叫 claude（wsl.exe），會用到 Pro 額度"]
async fn claude_smoke_real_call() {
    let schema = r#"{"type":"object","properties":{"features":{"type":"string"},"specs":{"type":"string"},"description":{"type":"string"}},"required":["features","specs","description"],"additionalProperties":false}"#;
    let prompt = format!(
        "把以下三個資料區段翻成台灣繁體中文，分別放進 features、specs、description。\n{}\n{}\n{}",
        super::super::prompt::wrap_source("features", "製造日から賞味期間5.5年長期保存可能"),
        super::super::prompt::wrap_source("specs", "型番：SO-50"),
        super::super::prompt::wrap_source("description", "常温でそのまま食べられる")
    );
    let config = CliConfig::wsl_default();
    let cwd = std::env::current_dir().unwrap();
    println!("cwd: {}  tmp_root: {}", cwd.display(), std::path::absolute(&config.tmp_root).unwrap().display());
    let started = std::time::Instant::now();
    let ok = call(&config, &prompt, Some(schema), parse_text_output).await.expect("真實呼叫應成功");
    println!("attempts: {}  cost_usd: {}  elapsed_ms: {}", ok.attempts, ok.cost_usd, started.elapsed().as_millis());
    println!("value: {:?}", ok.value);
    let report = crate::translate::validate::validate_text("製造日から賞味期間5.5年長期保存可能 型番：SO-50", &format!("{} {}", ok.value.features, ok.value.specs));
    println!("validate: {:?}", report);
    let left: Vec<_> = fs::read_dir(&config.tmp_root).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    println!("translate_tmp 剩餘：{:?}", left);
    assert!(left.is_empty());
}

/// 列出 WSL 內由翻譯呼叫啟動的 claude（只有翻譯呼叫帶 `--no-session-persistence`）
fn translate_claude_processes(config: &CliConfig) -> String {
    let pattern = "^[^ ]*claude .*--no-session-persistence";
    let out = match &config.launcher {
        Launcher::Wsl { wsl_exe, .. } => std::process::Command::new(wsl_exe).args(["-e", "pgrep", "-fa", pattern]).output(),
        Launcher::Direct { .. } => std::process::Command::new("pgrep").args(["-fa", pattern]).output(),
    };
    out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_else(|e| format!("pgrep 失敗：{}", e))
}

/// P3 質詢 1：逾時時 WSL 內的 claude 是否一併結束（會用到少量 Pro 額度）。
/// 執行：Windows 測試執行檔 `p3_timeout_real_call_kills_claude --ignored --nocapture`
#[tokio::test]
#[ignore = "真實呼叫 claude（wsl.exe），讓它逾時"]
async fn p3_timeout_real_call_kills_claude() {
    let mut config = CliConfig::wsl_default();
    // 真實呼叫約 5～7 秒：4 秒逾時時 claude 一定已經啟動、還沒結束；2.5 秒時先查一次當對照組（證明 pgrep 抓得到）
    config.timeout = Duration::from_secs(4);
    config.retries = 0;
    println!("呼叫前：[{}]", translate_claude_processes(&config));
    let started = std::time::Instant::now();
    let probe_config = config.clone();
    let during = async {
        tokio::time::sleep(Duration::from_millis(2500)).await;
        tokio::task::spawn_blocking(move || translate_claude_processes(&probe_config)).await.unwrap()
    };
    let (result, during) = tokio::join!(
        // 要求長文（正常要 20 秒以上），逾時後 claude 若很快消失，就是被結束而不是自己跑完
        call(&config, "Write a 2000-word product description for a water filter pitcher.", None, |t| Ok::<_, Finding>(t.to_owned())),
        during
    );
    println!("呼叫中 2.5 秒：[{}]", during);
    assert!(!during.is_empty(), "對照組：呼叫進行中應該查得到 claude");
    let err = result.expect_err("4 秒內不會完成，應逾時");
    println!("結果：{:?} {} attempts={} elapsed_ms={}", err.kind, err.message, err.attempts, started.elapsed().as_millis());
    assert_eq!(err.kind, ErrorKind::Timeout);
    let mut last = String::new();
    let mut waited = 0;
    for checkpoint in [0u64, 1, 3, 10, 30] {
        tokio::time::sleep(Duration::from_secs(checkpoint - waited)).await;
        waited = checkpoint;
        last = translate_claude_processes(&config);
        println!("逾時後 {} 秒：[{}]", checkpoint, last);
    }
    assert!(last.is_empty(), "逾時 30 秒後 WSL 內仍有翻譯用 claude：{}", last);
}
