use crate::{
    models::{AppSettings, BrowserSource, LoginSource, Platform},
    validation::validate_cookie_file,
};
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

pub fn default_settings() -> AppSettings {
    AppSettings {
        output_directory: dirs::download_dir()
            .unwrap_or_else(|| PathBuf::from("."))
            .to_string_lossy()
            .to_string(),
        platform_mode: Default::default(),
        logins: Default::default(),
        notice_accepted: false,
    }
}

pub fn load(path: &Path) -> AppSettings {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .and_then(parse)
        .unwrap_or_else(default_settings)
}

/// Up to 0.2.3 all platforms shared one login, which the app recommended for Instagram.
fn parse(value: Value) -> Option<AppSettings> {
    let shared_login = value
        .get("logins")
        .is_none()
        .then(|| serde_json::from_value::<LoginSource>(value.clone()).ok())
        .flatten();
    let mut settings: AppSettings = serde_json::from_value(value).ok()?;
    if let Some(login) = shared_login {
        settings.logins.insert(Platform::Instagram, login);
    }
    Some(settings)
}

/// Checks only logins that changed, so a cookie file deleted for one platform
/// does not block saving the settings of another.
pub fn validate_logins(previous: &AppSettings, next: &mut AppSettings) -> Result<(), String> {
    for (platform, login) in &mut next.logins {
        if login.browser_source != BrowserSource::CookiesFile
            || previous.logins.get(platform) == Some(login)
        {
            continue;
        }
        let path = login
            .cookie_file_path
            .as_deref()
            .ok_or("請先選擇 cookies.txt 檔案。")?;
        login.cookie_file_path = Some(validate_cookie_file(path)?.to_string_lossy().to_string());
    }
    Ok(())
}

pub fn save(path: &Path, settings: &AppSettings) -> Result<(), String> {
    if settings.output_directory.is_empty() || !Path::new(&settings.output_directory).is_dir() {
        return Err("預設儲存資料夾不存在或無法存取。".into());
    }
    let parent = path.parent().ok_or("設定檔路徑無效。")?;
    fs::create_dir_all(parent).map_err(|_| "無法建立設定資料夾。")?;
    let temp = path.with_extension("json.tmp");
    let mut value = serde_json::to_value(settings).map_err(|_| "無法序列化設定。")?;
    // 0.2.3 and earlier require these fields and would otherwise reset every setting.
    let shared = settings.logins.get(&Platform::Instagram).cloned().unwrap_or_default();
    value["browserSource"] = serde_json::json!(shared.browser_source);
    value["cookieFilePath"] = serde_json::json!(shared.cookie_file_path);
    let data = serde_json::to_vec_pretty(&value).map_err(|_| "無法序列化設定。")?;
    fs::write(&temp, data).map_err(|_| "無法寫入設定檔。")?;
    fs::rename(temp, path).map_err(|_| "無法儲存設定檔。".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cookies(path: &Path) -> LoginSource {
        LoginSource {
            browser_source: BrowserSource::CookiesFile,
            cookie_file_path: Some(path.display().to_string()),
        }
    }

    #[test]
    fn round_trips_a_login_per_platform() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut value = default_settings();
        value.output_directory = dir.path().display().to_string();
        value.notice_accepted = true;
        value.logins.insert(Platform::Instagram, cookies(Path::new("ig.txt")));
        value.logins.insert(Platform::Youtube, cookies(Path::new("yt.txt")));
        save(&path, &value).unwrap();
        let loaded = load(&path);
        assert!(loaded.notice_accepted);
        assert_eq!(loaded.logins, value.logins);
        let raw: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(raw["browserSource"], "cookiesFile");
        assert_eq!(raw["cookieFilePath"], "ig.txt");
    }

    #[test]
    fn moves_the_shared_login_to_instagram_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"outputDirectory":"D:\\out","platformMode":"web","browserSource":"cookiesFile","cookieFilePath":"ig.txt","noticeAccepted":true}"#).unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.output_directory, "D:\\out");
        assert_eq!(loaded.platform_mode, Platform::Web);
        assert_eq!(loaded.logins.len(), 1);
        assert_eq!(loaded.logins[&Platform::Instagram], cookies(Path::new("ig.txt")));
    }

    #[test]
    fn keeps_known_settings_next_to_unknown_platforms() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"outputDirectory":"D:\\out","platformMode":"future","logins":{"future":{"browserSource":"oauth"},"youtube":{"browserSource":"cookiesFile","cookieFilePath":"yt.txt"}},"noticeAccepted":true}"#).unwrap();
        let loaded = load(&path);
        assert_eq!(loaded.output_directory, "D:\\out");
        assert!(loaded.notice_accepted);
        assert_eq!(loaded.platform_mode, Platform::default());
        assert_eq!(loaded.logins.into_iter().collect::<Vec<_>>(), [(Platform::Youtube, cookies(Path::new("yt.txt")))]);
    }

    #[test]
    fn a_missing_cookie_file_only_blocks_its_own_change() {
        let dir = tempfile::tempdir().unwrap();
        let missing = cookies(&dir.path().join("gone.txt"));
        let mut previous = default_settings();
        previous.logins.insert(Platform::Instagram, missing.clone());
        let mut next = previous.clone();
        next.platform_mode = Platform::Youtube;
        assert!(validate_logins(&previous, &mut next).is_ok());
        next.logins.insert(Platform::Youtube, missing);
        assert!(validate_logins(&previous, &mut next).is_err());
    }
}
