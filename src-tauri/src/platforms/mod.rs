//! Everything that differs between platforms. A new platform needs its own file here, a
//! `Platform` variant, one line in `Platform::adapter`, and an entry in `src/platforms.ts`.

mod instagram;
pub mod patreon;
mod twitter;
pub mod web;
mod youtube;

use crate::models::{OutputFormat, Platform};
use serde_json::Value;
use url::Url;

pub trait PlatformAdapter: Sync {
    fn supported_outputs(&self) -> &'static [OutputFormat];

    /// Rejects unsupported links and removes the parts that do not identify the media.
    /// The scheme and the absence of credentials are already checked.
    fn canonicalize(&self, url: Url) -> Result<Url, String>;

    /// Explains lowercase engine output; `None` falls back to the shared messages.
    fn explain_error(&self, _text: &str, _has_source_page: bool) -> Option<String> {
        None
    }

    /// How to read gallery-dl metadata. Platforms without it use yt-dlp.
    fn gallery(&self) -> Option<&'static GalleryFields> {
        None
    }
}

pub struct GalleryFields {
    pub name: &'static str,
    pub slug: &'static str,
    pub title: fn(&Value) -> Option<String>,
    pub uploader: fn(&Value) -> Option<String>,
    pub item_id: fn(&Value) -> Option<String>,
    pub error: fn(&Value) -> Option<String>,
}

impl Platform {
    pub fn adapter(self) -> &'static dyn PlatformAdapter {
        match self {
            Self::Youtube => &youtube::Youtube,
            Self::Instagram => &instagram::Instagram,
            Self::Patreon => &patreon::Patreon,
            Self::Twitter => &twitter::Twitter,
            Self::Web => &web::Web,
        }
    }

    pub fn uses_gallery(self) -> bool {
        self.adapter().gallery().is_some()
    }
}

/// Web mode also accepts links that belong to a dedicated platform.
pub fn platform_for_url(platform: Platform, url: &Url) -> Platform {
    if platform == Platform::Web && patreon::post_id(url).is_some() {
        Platform::Patreon
    } else {
        platform
    }
}

/// Lowercase host without `www.`.
fn bare_host(url: &Url) -> &str {
    url.host_str().unwrap_or_default().trim_start_matches("www.")
}

fn segments(url: &Url) -> Vec<&str> {
    url.path_segments()
        .into_iter()
        .flatten()
        .filter(|segment| !segment.is_empty())
        .collect()
}

fn mentions(text: &str, reasons: &[&str]) -> bool {
    reasons.iter().any(|reason| text.contains(reason))
}

/// Points the link at `https://host/path` and drops the query and fragment.
fn rewrite(mut url: Url, host: &str, path: &str) -> Result<Url, String> {
    const INVALID: &str = "網址格式不正確。";
    url.set_scheme("https").map_err(|_| INVALID)?;
    url.set_host(Some(host)).map_err(|_| INVALID)?;
    url.set_path(path);
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

pub fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

pub fn first_text(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| text(value, key))
}
