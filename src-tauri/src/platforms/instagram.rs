use super::{bare_host, first_text, mentions, rewrite, segments, GalleryFields, PlatformAdapter};
use crate::models::OutputFormat;
use url::Url;

pub struct Instagram;

static GALLERY: GalleryFields = GalleryFields {
    name: "Instagram",
    slug: "instagram",
    title: |value| first_text(value, &["description", "caption", "title"]),
    uploader: |value| first_text(value, &["username", "owner_username", "user"]),
    item_id: |value| {
        first_text(value, &["post_shortcode", "shortcode", "post_id", "media_id", "id"])
    },
    error: |value| first_text(value, &["message", "error"]),
};

impl PlatformAdapter for Instagram {
    fn supported_outputs(&self) -> &'static [OutputFormat] {
        &[OutputFormat::Original]
    }

    fn canonicalize(&self, url: Url) -> Result<Url, String> {
        if !matches!(bare_host(&url), "instagram.com" | "m.instagram.com") {
            return Err("目前是 Instagram 模式，請貼上 Instagram 貼文或 Reels 網址。".into());
        }
        if url.path().to_ascii_lowercase().starts_with("/stories/") {
            return Err("第一版不支援 Instagram Stories。".into());
        }
        let path = post_path(&url).ok_or(
            "這個網址不是單篇 Instagram 貼文（與登入或 Cookie 無關）。請貼上貼文、Reels 或分享連結，例如 instagram.com/p/…、/reel/… 或 /share/…。",
        )?;
        rewrite(url, "www.instagram.com", &path)
    }

    fn explain_error(&self, text: &str, _has_source_page: bool) -> Option<String> {
        mentions(text, &["redirect to login", "authenticationerror", "401 unauthorized"])
            .then(|| "Instagram 需要有效登入。請在設定中選擇最新匯出的 cookies.txt。".into())
    }

    fn gallery(&self) -> Option<&'static GalleryFields> {
        Some(&GALLERY)
    }
}

/// Share codes differ from post shortcodes, so `/share/` paths are kept for gallery-dl to resolve.
fn post_path(url: &Url) -> Option<String> {
    let is_kind = |segment: &str| {
        ["p", "reel", "reels", "tv"]
            .iter()
            .any(|kind| segment.eq_ignore_ascii_case(kind))
    };
    match segments(url).as_slice() {
        [kind, code, ..] if is_kind(kind) => {
            Some(format!("/{}/{code}/", kind.to_ascii_lowercase()))
        }
        [share, kind, code, ..] if share.eq_ignore_ascii_case("share") && is_kind(kind) => {
            Some(format!("/share/{}/{code}/", kind.to_ascii_lowercase()))
        }
        [share, code] if share.eq_ignore_ascii_case("share") && !is_kind(code) => {
            Some(format!("/share/{code}/"))
        }
        [_account, kind, code, ..] if is_kind(kind) => {
            Some(format!("/{}/{code}/", kind.to_ascii_lowercase()))
        }
        _ => None,
    }
}
