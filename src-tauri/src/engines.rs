//! Finds the download engines and replaces them with newer upstream releases.

use crate::{
    models::{Engine, EngineUpdateInfo},
    tools::{binary_name, bundled_tool, command_version, NOT_INSTALLED},
};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{path::PathBuf, sync::LazyLock};
use tauri::{AppHandle, Manager};
use tokio::fs;

static MANIFEST: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../tools-manifest.json")).unwrap_or_default()
});

impl Engine {
    pub const ALL: [Self; 2] = [Self::YtDlp, Self::GalleryDl];

    fn name(self) -> &'static str {
        match self {
            Self::YtDlp => "yt-dlp",
            Self::GalleryDl => "gallery-dl",
        }
    }

    /// The repository and release file the bundled engine also comes from.
    fn source(self) -> (&'static str, &'static str) {
        match self {
            Self::YtDlp => ("yt-dlp/yt-dlp", "yt-dlp.exe"),
            Self::GalleryDl => ("gdl-org/builds", "gallery-dl_windows.exe"),
        }
    }

    fn version_file(self) -> &'static str {
        match self {
            // The name app versions 0.2.6 to 0.2.8 use.
            Self::YtDlp => "version.txt",
            Self::GalleryDl => "gallery-dl-version.txt",
        }
    }

    fn bundled_version(self) -> &'static str {
        let key = match self {
            Self::YtDlp => "/ytDlp/version",
            Self::GalleryDl => "/galleryDl/version",
        };
        MANIFEST.pointer(key).and_then(Value::as_str).unwrap_or_default()
    }
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
}

pub fn directory(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_local_data_dir()
        .map_err(|_| "無法取得 App Data 路徑。")?
        .join("engine"))
}

/// The engine to run and where it comes from.
pub fn locate(app: &AppHandle, engine: Engine) -> Result<(PathBuf, &'static str), String> {
    let dir = directory(app)?;
    let updated = dir.join(binary_name(engine.name()));
    let version = std::fs::read_to_string(dir.join(engine.version_file())).ok();
    Ok(match bundled_tool(app, engine.name()) {
        Some(path)
            if !updated.is_file() || !use_updated(version.as_deref(), engine.bundled_version()) =>
        {
            (path, "bundled")
        }
        _ if updated.is_file() => (updated, "updated"),
        _ => (PathBuf::from(binary_name(engine.name())), "system"),
    })
}

/// Compares dotted version numbers; anything else counts as the oldest version. Development
/// builds such as `1.33.0-dev:2027.01.01` are released under the date after the colon.
fn is_newer(version: &str, than: &str) -> bool {
    let numbers = |text: &str| {
        text.trim()
            .rsplit(':')
            .next()
            .unwrap_or_default()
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

/// Detects versions that are not recorded, as with updates up to app version 0.2.5.
pub async fn record_versions(app: &AppHandle) -> Result<(), String> {
    let dir = directory(app)?;
    for engine in Engine::ALL {
        let path = dir.join(binary_name(engine.name()));
        let record = dir.join(engine.version_file());
        if path.is_file() && !record.exists() {
            let version = command_version(&path, "--version").await;
            if is_newer(&version, "") {
                let _ = fs::write(record, version).await;
            }
        }
    }
    Ok(())
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent("Omni-Fetch/0.1")
        .build()
        .map_err(|_| "無法建立安全網路連線。".into())
}

async fn latest(app: &AppHandle, engine: Engine) -> Result<(EngineUpdateInfo, Release), String> {
    let current = command_version(&locate(app, engine)?.0, "--version").await;
    let (repository, _) = engine.source();
    let release: Release = client()?
        .get(format!("https://api.github.com/repos/{repository}/releases/latest"))
        .send()
        .await
        .map_err(|_| "無法連線至 GitHub 檢查更新。")?
        .error_for_status()
        .map_err(|_| "GitHub 暫時無法提供更新資訊。")?
        .json()
        .await
        .map_err(|_| "更新資訊格式不正確。")?;
    let info = EngineUpdateInfo {
        update_available: is_newer(&release.tag_name, &current),
        current_version: current,
        latest_version: release.tag_name.clone(),
    };
    Ok((info, release))
}

pub async fn check_update(app: &AppHandle, engine: Engine) -> Result<EngineUpdateInfo, String> {
    Ok(latest(app, engine).await?.0)
}

/// The download address and SHA-256 of the engine in `release`.
fn download_source(release: &Release, engine: Engine) -> Result<(&str, &str), String> {
    let (_, file) = engine.source();
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == file)
        .ok_or("找不到下載引擎的更新檔。")?;
    let hash = asset
        .digest
        .as_deref()
        .and_then(|digest| digest.strip_prefix("sha256:"))
        .ok_or("這個版本沒有提供校驗碼，已拒絕安裝。")?;
    Ok((&asset.browser_download_url, hash))
}

/// The caller must make sure that no engine is running.
pub async fn install_update(app: &AppHandle, engine: Engine) -> Result<(), String> {
    let (update, release) = latest(app, engine).await?;
    if !update.update_available {
        return Ok(());
    }
    let (url, expected) = download_source(&release, engine)?;
    let binary = client()?
        .get(url)
        .send()
        .await
        .map_err(|_| "下載引擎更新失敗。")?
        .error_for_status()
        .map_err(|_| "找不到下載引擎的更新檔。")?
        .bytes()
        .await
        .map_err(|_| "讀取下載引擎更新失敗。")?;
    if !hex::encode(Sha256::digest(&binary)).eq_ignore_ascii_case(expected) {
        return Err("下載引擎校驗失敗，已拒絕安裝。".into());
    }

    let dir = directory(app)?;
    fs::create_dir_all(&dir)
        .await
        .map_err(|_| "無法建立下載引擎資料夾。")?;
    let name = engine.name();
    let destination = dir.join(binary_name(name));
    let temporary = dir.join(format!("{name}.download.exe"));
    let backup = dir.join(format!("{name}.previous.exe"));
    fs::write(&temporary, &binary)
        .await
        .map_err(|_| "無法寫入下載引擎更新。")?;
    if command_version(&temporary, "--version").await == NOT_INSTALLED {
        let _ = fs::remove_file(&temporary).await;
        return Err("新版下載引擎健康檢查失敗。".into());
    }
    // Without this file the installed version is detected again at the next start.
    let record = dir.join(engine.version_file());
    let _ = fs::remove_file(&record).await;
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
    let _ = fs::write(record, &release.tag_name).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_the_newer_engine() {
        assert!(is_newer("2026.11.23", "2026.08.19"));
        assert!(is_newer("2026.11.23.1", "2026.11.23"));
        assert!(!is_newer("2026.08.19", "2026.08.19"));
        assert!(is_newer("2026.08.19", NOT_INSTALLED));
        assert!(use_updated(Some("2026.11.23\n"), "2026.08.19"));
        assert!(!use_updated(Some("2026.08.19"), "2027.01.01"));
        assert!(use_updated(None, "2027.01.01"));
    }

    #[test]
    fn compares_gallery_builds_by_release_date() {
        assert!(is_newer("2027.01.02", "1.33.0-dev:2027.01.01"));
        assert!(!is_newer("2027.01.01", "1.33.0-dev:2027.01.01"));
        assert!(!use_updated(Some("2027.01.01"), "1.34.0-dev:2027.02.01"));
    }

    #[test]
    fn the_manifest_names_every_bundled_version() {
        for engine in Engine::ALL {
            assert!(is_newer(engine.bundled_version(), ""), "{}", engine.name());
        }
    }

    #[test]
    fn only_downloads_the_expected_file_with_a_checksum() {
        let release = |name: &str, digest: Value| -> Release {
            serde_json::from_value(serde_json::json!({"tag_name": "2027.01.02", "assets": [
                {"name": "other.exe", "browser_download_url": "https://example.com/other", "digest": "sha256:00"},
                {"name": name, "browser_download_url": "https://example.com/engine", "digest": digest},
            ]}))
            .unwrap()
        };
        let found = release("gallery-dl_windows.exe", "sha256:ab".into());
        assert_eq!(download_source(&found, Engine::GalleryDl), Ok(("https://example.com/engine", "ab")));
        assert!(download_source(&found, Engine::YtDlp).is_err());
        let unchecked = release("yt-dlp.exe", Value::Null);
        assert!(download_source(&unchecked, Engine::YtDlp).is_err());
    }
}
