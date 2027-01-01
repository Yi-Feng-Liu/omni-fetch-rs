use super::{bare_host, first_text, mentions, rewrite, segments, text, GalleryFields, PlatformAdapter};
use crate::{errors::is_cookie_problem, models::OutputFormat};
use serde_json::Value;
use url::Url;

pub struct Twitter;

static GALLERY: GalleryFields = GalleryFields {
    name: "X",
    slug: "twitter",
    title: |value| text(value, "content"),
    uploader: |value| first_text(value.get("author")?, &["nick", "name"]),
    item_id: |value| value.get("tweet_id").and_then(Value::as_u64).map(|id| id.to_string()),
    // The message alone can be as vague as "'result'".
    error: |value| {
        let parts: Vec<_> = ["error", "message"].iter().filter_map(|key| text(value, key)).collect();
        Some(parts.join(": "))
    },
};

impl PlatformAdapter for Twitter {
    fn supported_outputs(&self) -> &'static [OutputFormat] {
        &[OutputFormat::Original]
    }

    fn canonicalize(&self, url: Url) -> Result<Url, String> {
        if !matches!(
            bare_host(&url),
            "x.com" | "twitter.com" | "mobile.x.com" | "mobile.twitter.com"
        ) || url.port().is_some()
        {
            return Err("目前是 X (Twitter) 模式，請貼上 x.com 或 twitter.com 的貼文網址。".into());
        }
        let path = status_path(&url)
            .ok_or("這個網址不是單篇 X 貼文。請貼上像 x.com/帳號/status/數字 的貼文連結。")?;
        rewrite(url, "x.com", &path)
    }

    fn explain_error(&self, text: &str, _has_source_page: bool) -> Option<String> {
        // Post IDs can contain any digits, so status codes only count with their reason text.
        if mentions(text, &["rate limit", "too many requests"]) {
            return Some("X 暫時限制了存取次數，請稍候幾分鐘再試，或在設定中選擇登入來源。".into());
        }
        if is_cookie_problem(text) {
            return None;
        }
        // A logged-in session starts with scripts of the X website, which an old engine cannot find.
        if mentions(text, &["ondemand.s", "client transaction", "abs.twimg.com"]) {
            return Some("X 網站已改版，目前的下載引擎無法使用 X 登入。請更新 Omni Fetch；公開貼文可先在設定中改為不使用登入。".into());
        }
        // X answers the same for sensitive media without a login and for posts that are gone.
        if mentions(text, &["'unavailable'"]) {
            return Some("X 沒有提供這則貼文的內容。貼文可能含有敏感內容，請在設定中選擇已登入 X 的登入來源；若已登入，貼文可能已刪除，或目前帳號沒有權限。".into());
        }
        if mentions(text, &[
            "authrequired", "authenticationerror", "authorizationerror", "authenticated cookies",
            "401 unauthorized", "403 forbidden", "login", "log in", "protected", "nsfw", "age-restricted",
        ]) {
            return Some("這則 X 貼文需要登入才能觀看，或目前帳號沒有權限。請在設定中選擇已登入 X 的登入來源。".into());
        }
        (mentions(text, &["keyerror", "notfounderror", "not found", "unavailable", "suspended", "deleted"])
            && !text.contains("ffmpeg"))
        .then(|| "無法讀取這則 X 貼文。它可能已刪除、不存在或需要登入。".into())
    }

    fn gallery(&self) -> Option<&'static GalleryFields> {
        Some(&GALLERY)
    }
}

/// Drops suffixes such as `/photo/1`, so a link to one image still covers the whole post.
fn status_path(url: &Url) -> Option<String> {
    let segments = segments(url);
    let (account, id) = match segments.as_slice() {
        ["i", "web", "status", id, ..] => ("i/web", *id),
        [account, "status", id, ..] => (*account, *id),
        _ => return None,
    };
    id.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| format!("/{account}/status/{id}"))
}
