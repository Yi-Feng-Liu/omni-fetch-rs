use super::{bare_host, PlatformAdapter};
use crate::models::OutputFormat;
use url::Url;

pub struct Youtube;

impl PlatformAdapter for Youtube {
    fn supported_outputs(&self) -> &'static [OutputFormat] {
        &[OutputFormat::Mp4, OutputFormat::Mp3, OutputFormat::Original]
    }

    fn canonicalize(&self, url: Url) -> Result<Url, String> {
        if !matches!(
            bare_host(&url),
            "youtube.com" | "m.youtube.com" | "music.youtube.com" | "youtu.be"
        ) {
            return Err("目前是 YouTube 模式，請貼上 YouTube 影片或 Shorts 網址。".into());
        }
        let path = url.path().to_ascii_lowercase();
        if path.starts_with("/playlist") {
            return Err("第一版不支援 YouTube 播放清單。".into());
        }
        if path.starts_with("/live/") {
            return Err("第一版不支援直播下載。".into());
        }
        Ok(url)
    }
}
