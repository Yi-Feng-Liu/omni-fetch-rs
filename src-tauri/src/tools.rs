use crate::{
    models::{BrowserSource, EngineInfo, EngineUpdateInfo},
    validation::validate_cookie_file,
};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::LazyLock,
};
use tauri::{AppHandle, Manager};
use tokio::{fs, process::Command};

const LATEST_RELEASE_API: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const VERSION_FILE: &str = "version.txt";
const RELEASES_URL: &str = "https://github.com/yt-dlp/yt-dlp/releases/download";

/// Version of the yt-dlp bundled with this build.
static BUNDLED_YTDLP: LazyLock<String> = LazyLock::new(|| {
    serde_json::from_str::<Value>(include_str!("../../tools-manifest.json"))
        .ok()
        .and_then(|manifest| manifest.pointer("/ytDlp/version")?.as_str().map(str::to_string))
        .unwrap_or_default()
});

#[derive(Deserialize)]
struct Release {
    tag_name: String,
}

pub struct ToolPaths {
    pub ytdlp: PathBuf,
    pub gallerydl: PathBuf,
    pub ffmpeg_dir: Option<PathBuf>,
    pub source: String,
}

fn binary_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.into()
    }
}

/// Looks beside the executable, then in the resources, then (debug only) in `binaries`.
fn bundled_tool(app: &AppHandle, name: &str) -> Option<PathBuf> {
    let executable_dir = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf));
    let directories = [executable_dir, app.path().resource_dir().ok()];
    #[cfg(debug_assertions)]
    let directories = directories
        .into_iter()
        .chain([Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("binaries"))]);
    directories
        .into_iter()
        .flatten()
        .map(|dir| dir.join(binary_name(name)))
        .find(|path| path.is_file())
}

fn engine_dir(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(|_| "無法取得 App Data 路徑。")?
        .join("engine"))
}

/// Compares dotted version numbers; anything else counts as the oldest version.
fn is_newer(version: &str, than: &str) -> bool {
    let numbers = |text: &str| {
        text.trim()
            .split('.')
            .map(|part| part.parse::<u64>().ok())
            .collect::<Option<Vec<_>>>()
            .unwrap_or_default()
    };
    numbers(version) > numbers(than)
}

/// An engine from an update stays in use until the app bundles a newer one.
fn use_updated(updated_version: Option<&str>, bundled_version: &str) -> bool {
    !updated_version.is_some_and(|version| is_newer(bundled_version, version))
}

pub fn paths(app: &AppHandle) -> Result<ToolPaths, String> {
    let dir = engine_dir(app)?;
    let updated = dir.join(binary_name("yt-dlp"));
    let bundled = bundled_tool(app, "yt-dlp");
    let version = std::fs::read_to_string(dir.join(VERSION_FILE)).ok();
    let (ytdlp, source) = match bundled {
        Some(path) if !updated.is_file() || !use_updated(version.as_deref(), &BUNDLED_YTDLP) => {
            (path, "bundled")
        }
        _ if updated.is_file() => (updated, "updated"),
        _ => (PathBuf::from(binary_name("yt-dlp")), "system"),
    };
    Ok(ToolPaths {
        ytdlp,
        gallerydl: bundled_tool(app, "gallery-dl")
            .unwrap_or_else(|| PathBuf::from(binary_name("gallery-dl"))),
        ffmpeg_dir: bundled_tool(app, "ffmpeg").and_then(|path| path.parent().map(Path::to_path_buf)),
        source: source.into(),
    })
}

pub fn gallery_command(
    app: &AppHandle,
    browser: BrowserSource,
    cookie_file_path: Option<&str>,
) -> Result<Command, String> {
    let tools = paths(app)?;
    let mut command = Command::new(&tools.gallerydl);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .creation_flags_no_window()
        .args(authentication_args(browser, cookie_file_path)?);
    Ok(command)
}

fn authentication_args(
    browser: BrowserSource,
    cookie_file_path: Option<&str>,
) -> Result<Vec<String>, String> {
    match browser {
        BrowserSource::Chrome => Ok(vec!["--cookies-from-browser".into(), "chrome".into()]),
        BrowserSource::Edge => Ok(vec!["--cookies-from-browser".into(), "edge".into()]),
        BrowserSource::CookiesFile => {
            let path = cookie_file_path.ok_or("請先選擇 cookies.txt 檔案。")?;
            let canonical = validate_cookie_file(path)?;
            Ok(vec![
                "--cookies".into(),
                canonical.to_string_lossy().to_string(),
            ])
        }
        BrowserSource::None => Ok(Vec::new()),
    }
}

/// YouTube needs a JavaScript runtime. yt-dlp takes the best usable one: Deno (enabled by
/// default), then Node.js 22 or newer, then the slower QuickJS that comes with the app.
fn js_runtime_args(has_config: bool, quickjs: Option<&Path>) -> Vec<String> {
    let mut args = Vec::new();
    // A configuration may name the location of Node.js, which this would override.
    if !has_config {
        args.extend(["--js-runtimes".into(), "node".into()]);
    }
    if let Some(path) = quickjs {
        args.extend(["--js-runtimes".into(), format!("quickjs:{}", path.display())]);
    }
    args
}

pub fn ytdlp_command(
    app: &AppHandle,
    browser: BrowserSource,
    cookie_file_path: Option<&str>,
) -> Result<Command, String> {
    let tools = paths(app)?;
    let mut command = Command::new(&tools.ytdlp);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .creation_flags_no_window();
    if let Some(dir) = tools.ffmpeg_dir {
        command.arg("--ffmpeg-location").arg(dir);
    }
    // yt-dlp only reads the configuration beside itself, so keep using the one of an updated
    // engine after the app returns to the bundled engine.
    let config = Some(engine_dir(app)?.join("yt-dlp.conf")).filter(|path| path.is_file());
    command.args(js_runtime_args(config.is_some(), bundled_tool(app, "qjs").as_deref()));
    if let Some(config) = config.filter(|_| tools.source == "bundled") {
        command.arg("--config-locations").arg(config);
    }
    command.args(authentication_args(browser, cookie_file_path)?);
    Ok(command)
}

/// Updates up to app version 0.2.5 did not record which version they installed.
pub async fn record_engine_version(app: &AppHandle) -> Result<(), String> {
    let dir = engine_dir(app)?;
    let engine = dir.join(binary_name("yt-dlp"));
    if engine.is_file() && !dir.join(VERSION_FILE).exists() {
        let version = command_version(&engine, "--version").await;
        if is_newer(&version, "") {
            let _ = fs::write(dir.join(VERSION_FILE), version).await;
        }
    }
    Ok(())
}

async fn command_version(path: &Path, arg: &str) -> String {
    Command::new(path)
        .arg(arg)
        .creation_flags_no_window()
        .output()
        .await
        .ok()
        .filter(|out| out.status.success())
        .map(|out| {
            String::from_utf8_lossy(&out.stdout)
                .lines()
                .next()
                .unwrap_or("未知")
                .trim()
                .to_string()
        })
        .unwrap_or_else(|| "未安裝".into())
}

pub async fn engine_info(app: &AppHandle) -> Result<EngineInfo, String> {
    let tools = paths(app)?;
    let yt_dlp_version = command_version(&tools.ytdlp, "--version").await;
    let gallery_dl_version = command_version(&tools.gallerydl, "--version").await;
    let ffmpeg_path = tools
        .ffmpeg_dir
        .as_ref()
        .map(|dir| dir.join(binary_name("ffmpeg")))
        .unwrap_or_else(|| PathBuf::from(binary_name("ffmpeg")));
    let ffmpeg_version = command_version(&ffmpeg_path, "-version")
        .await
        .split_whitespace()
        .take(3)
        .collect::<Vec<_>>()
        .join(" ");
    Ok(EngineInfo {
        yt_dlp_version,
        gallery_dl_version,
        ffmpeg_version,
        source: tools.source,
    })
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("Omni-Fetch/0.1")
        .build()
        .map_err(|_| "無法建立安全網路連線。".into())
}

pub async fn check_update(app: &AppHandle) -> Result<EngineUpdateInfo, String> {
    let current = engine_info(app).await?.yt_dlp_version;
    let release: Release = client()?
        .get(LATEST_RELEASE_API)
        .send()
        .await
        .map_err(|_| "無法連線至 GitHub 檢查更新。")?
        .error_for_status()
        .map_err(|_| "GitHub 暫時無法提供更新資訊。")?
        .json()
        .await
        .map_err(|_| "更新資訊格式不正確。")?;
    let latest = release.tag_name.trim_start_matches('v').to_string();
    Ok(EngineUpdateInfo {
        update_available: is_newer(&latest, &current),
        current_version: current,
        latest_version: latest,
    })
}

pub async fn install_update(app: &AppHandle) -> Result<EngineInfo, String> {
    let update = check_update(app).await?;
    if !update.update_available {
        return engine_info(app).await;
    }
    let version = update.latest_version;
    let http = client()?;
    // Both files come from the same release, even if a newer one appears meanwhile.
    let (binary, sums) = tokio::try_join!(
        async {
            http.get(format!("{RELEASES_URL}/{version}/yt-dlp.exe"))
                .send()
                .await
                .map_err(|_| "下載 yt-dlp 更新失敗。")?
                .error_for_status()
                .map_err(|_| "找不到 yt-dlp 更新檔。")?
                .bytes()
                .await
                .map_err(|_| "讀取 yt-dlp 更新失敗。")
        },
        async {
            http.get(format!("{RELEASES_URL}/{version}/SHA2-256SUMS"))
                .send()
                .await
                .map_err(|_| "下載更新校驗碼失敗。")?
                .error_for_status()
                .map_err(|_| "找不到更新校驗碼。")?
                .text()
                .await
                .map_err(|_| "讀取更新校驗碼失敗。")
        }
    )?;
    let expected = sums
        .lines()
        .find(|line| line.trim_end().ends_with("yt-dlp.exe"))
        .and_then(|line| line.split_whitespace().next())
        .ok_or("官方校驗清單中找不到 yt-dlp.exe。")?;
    let actual = hex::encode(Sha256::digest(&binary));
    if !actual.eq_ignore_ascii_case(expected) {
        return Err("下載引擎校驗失敗，已拒絕安裝。".into());
    }

    let dir = engine_dir(app)?;
    fs::create_dir_all(&dir)
        .await
        .map_err(|_| "無法建立下載引擎資料夾。")?;
    let destination = dir.join(binary_name("yt-dlp"));
    let temporary = dir.join("yt-dlp.download.exe");
    fs::write(&temporary, &binary)
        .await
        .map_err(|_| "無法寫入下載引擎更新。")?;
    if command_version(&temporary, "--version").await == "未安裝" {
        let _ = fs::remove_file(&temporary).await;
        return Err("新版下載引擎健康檢查失敗。".into());
    }
    // Without this file the installed version is detected again at the next start.
    let _ = fs::remove_file(dir.join(VERSION_FILE)).await;
    let backup = dir.join("yt-dlp.previous.exe");
    if backup.exists() {
        let _ = fs::remove_file(&backup).await;
    }
    if destination.exists() {
        fs::rename(&destination, &backup)
            .await
            .map_err(|_| "下載引擎正在使用中，請等待任務完成後再更新。")?;
    }
    if fs::rename(&temporary, &destination).await.is_err() {
        if backup.exists() {
            let _ = fs::rename(&backup, &destination).await;
        }
        return Err("無法啟用新版下載引擎，已回復原版本。".into());
    }
    if backup.exists() {
        let _ = fs::remove_file(&backup).await;
    }
    let _ = fs::write(dir.join(VERSION_FILE), &version).await;
    engine_info(app).await
}

/// Ends a process and everything it started, waiting until that is done.
pub(crate) fn kill_tree(pid: u32) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .creation_flags(0x08000000)
            .output();
    }
    #[cfg(not(windows))]
    let _ = pid;
}

trait WindowsCommandExt {
    fn creation_flags_no_window(&mut self) -> &mut Self;
}

pub(crate) fn hide_window(command: &mut Command) {
    command.creation_flags_no_window();
}
impl WindowsCommandExt for Command {
    fn creation_flags_no_window(&mut self) -> &mut Self {
        #[cfg(windows)]
        {
            self.creation_flags(0x08000000);
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_the_newer_engine() {
        assert!(is_newer("2026.11.23", "2026.08.19"));
        assert!(is_newer("2026.11.23.1", "2026.11.23"));
        assert!(!is_newer("2026.08.19", "2026.08.19"));
        assert!(is_newer("2026.08.19", "未安裝"));
        assert!(use_updated(Some("2026.11.23\n"), "2026.08.19"));
        assert!(!use_updated(Some("2026.08.19"), "2027.01.01"));
        assert!(use_updated(None, "2027.01.01"));
        assert!(is_newer(&BUNDLED_YTDLP, ""), "the manifest names the bundled version");
    }

    #[test]
    fn offers_node_and_the_bundled_runtime() {
        let quickjs = Path::new("C:\\app\\qjs.exe");
        assert_eq!(
            js_runtime_args(false, Some(quickjs)),
            ["--js-runtimes", "node", "--js-runtimes", "quickjs:C:\\app\\qjs.exe"]
        );
        assert_eq!(js_runtime_args(true, Some(quickjs)), ["--js-runtimes", "quickjs:C:\\app\\qjs.exe"]);
        assert_eq!(js_runtime_args(false, None), ["--js-runtimes", "node"]);
    }

    #[test]
    fn builds_browser_authentication_arguments() {
        assert_eq!(
            authentication_args(BrowserSource::Chrome, None).unwrap(),
            ["--cookies-from-browser", "chrome"]
        );
        assert!(authentication_args(BrowserSource::CookiesFile, None).is_err());
    }

    #[test]
    fn builds_cookie_file_arguments() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("instagram cookies.txt");
        std::fs::write(
            &path,
            "# Netscape HTTP Cookie File\n.instagram.com\tTRUE\t/\tTRUE\t0\tsessionid\tsecret\n",
        )
        .unwrap();
        let args = authentication_args(BrowserSource::CookiesFile, path.to_str()).unwrap();
        assert_eq!(args[0], "--cookies");
        assert_eq!(Path::new(&args[1]), path.canonicalize().unwrap());
    }
}
