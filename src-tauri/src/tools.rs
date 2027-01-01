use crate::{
    engines,
    models::{BrowserSource, Engine, EngineInfo},
    validation::validate_cookie_file,
};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};
use tauri::{AppHandle, Manager};
use tokio::process::Command;

pub const NOT_INSTALLED: &str = "未安裝";

pub struct ToolPaths {
    pub ytdlp: PathBuf,
    pub gallerydl: PathBuf,
    pub ffmpeg_dir: Option<PathBuf>,
    pub source: String,
}

pub fn binary_name(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.into()
    }
}

/// Looks beside the executable, then in the resources, then (debug only) in `binaries`.
pub fn bundled_tool(app: &AppHandle, name: &str) -> Option<PathBuf> {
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

pub fn paths(app: &AppHandle) -> Result<ToolPaths, String> {
    let (ytdlp, source) = engines::locate(app, Engine::YtDlp)?;
    Ok(ToolPaths {
        ytdlp,
        gallerydl: engines::locate(app, Engine::GalleryDl)?.0,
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
    let config = Some(engines::directory(app)?.join("yt-dlp.conf")).filter(|path| path.is_file());
    command.args(js_runtime_args(config.is_some(), bundled_tool(app, "qjs").as_deref()));
    if let Some(config) = config.filter(|_| tools.source == "bundled") {
        command.arg("--config-locations").arg(config);
    }
    command.args(authentication_args(browser, cookie_file_path)?);
    Ok(command)
}

pub async fn command_version(path: &Path, arg: &str) -> String {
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
        .unwrap_or_else(|| NOT_INSTALLED.into())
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
