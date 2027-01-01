use crate::models::Platform;

pub fn friendly_error_for_request(
    stderr: &str,
    platform: Platform,
    has_source_page: bool,
) -> String {
    let text = stderr.to_ascii_lowercase();
    if text.contains("drm") {
        return "此影片受到 DRM 保護，Omni Fetch 不支援下載或繞過保護。".into();
    }
    if platform == Platform::Patreon {
        if text.contains("cookie")
            && [
                "decrypt",
                "could not copy",
                "permission",
                "invalid",
                "failed to load",
                "does not look like",
            ]
            .iter()
            .any(|reason| text.contains(reason))
        {
            return friendly_error(stderr);
        }
        if text.contains("does not have access")
            || text.contains("do not have access")
            || [
                "login required",
                "401",
                "authenticationerror",
                "redirect to login",
                "patron-only",
                "sign in",
            ]
            .iter()
            .any(|reason| text.contains(reason))
        {
            return "這篇 Patreon 貼文需要觀看權限。請在設定中選擇已登入且可觀看該貼文的登入來源。"
                .into();
        }
        if [
            "no supported media found",
            "no video formats",
            "unsupported url",
            "no suitable extractor",
        ]
        .iter()
        .any(|reason| text.contains(reason))
        {
            return "這篇 Patreon 貼文沒有可解析的影片。".into();
        }
        if ["403", "forbidden", "cloudflare"]
            .iter()
            .any(|reason| text.contains(reason))
        {
            return "Patreon 或影片伺服器拒絕存取。請確認登入來源後重新分析。".into();
        }
        return "無法讀取 Patreon 影片。請確認網路連線，或更新下載引擎後再試。".into();
    }
    if platform == Platform::Twitter {
        let mentions = |reasons: &[&str]| reasons.iter().any(|reason| text.contains(reason));
        // Post IDs can contain any digits, so status codes only count with their reason text.
        if mentions(&["rate limit", "too many requests"]) {
            return "X 暫時限制了存取次數，請稍候幾分鐘再試，或在設定中選擇登入來源。".into();
        }
        let cookie_file_problem = text.contains("cookie")
            && mentions(&["decrypt", "could not copy", "permission", "invalid", "failed to load", "does not look like"]);
        if !cookie_file_problem {
            if mentions(&[
                "authrequired", "authenticationerror", "authorizationerror", "authenticated cookies",
                "401 unauthorized", "403 forbidden", "login", "log in", "protected", "nsfw", "age-restricted",
            ]) {
                return "這則 X 貼文需要登入才能觀看，或目前帳號沒有權限。請在設定中選擇已登入 X 的登入來源。"
                    .into();
            }
            if mentions(&["keyerror", "notfounderror", "not found", "unavailable", "suspended", "deleted"])
                && !text.contains("ffmpeg")
            {
                return "無法讀取這則 X 貼文。它可能已刪除、不存在或需要登入。".into();
            }
        }
    }
    if platform == Platform::Web
        && (text.contains("403")
            || text.contains("forbidden")
            || text.contains("cloudflare anti-bot"))
    {
        return if has_source_page {
            "網站仍拒絕存取。請確認來源頁網址與 Cookie 有效，或改用瀏覽器匯出的 cookies.txt。"
                .into()
        } else {
            "網站拒絕直接存取。請在「來源頁網址」填入實際播放影片的網頁後重試。".into()
        };
    }
    if platform == Platform::Web
        && (text.contains("unsupported url") || text.contains("no suitable extractor"))
    {
        return "無法從這個網頁找出影片；請改貼播放器使用的 .m3u8 播放清單網址。".into();
    }
    friendly_error(stderr)
}

pub fn friendly_error(stderr: &str) -> String {
    let text = stderr.to_ascii_lowercase();
    if text.contains("redirect to login")
        || text.contains("authenticationerror")
        || text.contains("401 unauthorized")
    {
        "Instagram 需要有效登入。請在設定中選擇最新匯出的 cookies.txt。".into()
    } else if text.contains("cookie")
        && (text.contains("decrypt")
            || text.contains("could not copy")
            || text.contains("permission"))
    {
        "Chrome／Edge Cookie 解密失敗。請改在設定中選擇由瀏覽器擴充功能匯出的 cookies.txt。".into()
    } else if text.contains("cookie")
        && (text.contains("invalid")
            || text.contains("failed to load")
            || text.contains("does not look like"))
    {
        "無法載入 cookies.txt；請重新匯出 Netscape 格式的 Cookie 檔案。".into()
    } else if text.contains("login required")
        || text.contains("private")
        || text.contains("sign in")
    {
        "這個內容需要登入、Cookie 已失效，或目前帳號沒有存取權。請選擇有效的 cookies.txt。".into()
    } else if text.contains("unsupported url") || text.contains("no suitable extractor") {
        "這個網址或內容類型目前不受支援。".into()
    } else if text.contains("not available")
        || text.contains("video unavailable")
        || text.contains("media is not available")
    {
        "內容不存在、已刪除，或目前無法觀看。".into()
    } else if text.contains("geo") || text.contains("country") || text.contains("region") {
        "這個內容受到地區限制，無法在目前位置下載。".into()
    } else if text.contains("no space left")
        || text.contains("disk full")
        || text.contains("not enough space")
    {
        "磁碟空間不足，請釋放空間或改用其他儲存位置。".into()
    } else if text.contains("ffmpeg") && (text.contains("not found") || text.contains("error")) {
        "FFmpeg 轉檔失敗或工具遺失，請重新安裝 Omni Fetch。".into()
    } else if text.contains("timed out")
        || text.contains("network")
        || text.contains("connection")
        || text.contains("http error")
    {
        "網路連線失敗。請確認連線後重試。".into()
    } else {
        let useful = stderr
            .lines()
            .rev()
            .find(|line| line.to_ascii_lowercase().contains("error:"));
        useful
            .map(|line| line.trim_start_matches("ERROR:").trim().to_string())
            .filter(|line| !line.is_empty())
            .unwrap_or_else(|| "下載工具執行失敗，請稍後重試或更新下載引擎。".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_patreon_login_from_missing_media() {
        let login = friendly_error_for_request(
            "You do not have access to this post",
            Platform::Patreon,
            false,
        );
        assert!(login.contains("觀看權限"));
        let missing = friendly_error_for_request(
            "No supported media found in this post",
            Platform::Patreon,
            false,
        );
        assert!(missing.contains("沒有可解析的影片"));
        let denied = friendly_error_for_request(
            "403 https://stream.mux.com/demo.m3u8?token=secret",
            Platform::Patreon,
            true,
        );
        assert!(!denied.contains("secret"));
    }
    #[test]
    fn explains_twitter_failures_without_naming_instagram() {
        let explain = |text| friendly_error_for_request(text, Platform::Twitter, false);
        assert!(explain("AuthorizationError: NSFW Tweet").contains("X 貼文需要登入"));
        assert!(explain("AuthenticationError: 401 Unauthorized").contains("X 貼文需要登入"));
        assert!(explain("NotFoundError: Requested tweet could not be found").contains("無法讀取"));
        assert!(!explain("timed out: https://x.com/user/status/4294034011").contains("登入"));
        assert!(explain("429 Too Many Requests").contains("稍候"));
        assert!(explain("could not copy Chrome cookie database").contains("Cookie"));
    }
    #[test]
    fn maps_cookie_failure() {
        assert!(friendly_error("ERROR: could not copy Chrome cookie database").contains("Cookie"));
    }
    #[test]
    fn maps_disk_failure() {
        assert!(friendly_error("No space left on device").contains("磁碟"));
    }
    #[test]
    fn does_not_expose_empty_output() {
        assert!(!friendly_error("").is_empty());
    }

    #[test]
    fn maps_web_access_and_extractor_failures() {
        assert!(
            friendly_error_for_request("HTTP Error 403: Forbidden", Platform::Web, false)
                .contains("來源頁網址")
        );
        assert!(
            friendly_error_for_request("Unsupported URL", Platform::Web, false).contains(".m3u8")
        );
        assert!(
            friendly_error_for_request("This video is DRM protected", Platform::Web, true)
                .contains("DRM")
        );
    }
}
