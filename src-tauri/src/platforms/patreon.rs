use super::{mentions, PlatformAdapter};
use crate::{
    analysis::probe_video,
    errors::is_cookie_problem,
    models::{AnalyzeRequest, BrowserSource, OutputFormat, PatreonVersion, Platform},
};
use serde_json::Value;
use std::time::Duration;
use tauri::AppHandle;
use url::Url;

pub(crate) const REFERER: &str = "https://www.patreon.com/";
const NO_VIDEO: &str = "這篇 Patreon 貼文沒有可解析的影片。";
pub(crate) const NO_PREVIEW: &str = "這篇 Patreon 貼文目前沒有可播放的影片預覽，請重新分析。";

pub struct Patreon;

impl PlatformAdapter for Patreon {
    fn supported_outputs(&self) -> &'static [OutputFormat] {
        &[OutputFormat::Mp4]
    }

    fn canonicalize(&self, mut url: Url) -> Result<Url, String> {
        if post_id(&url).is_none() {
            return Err("請貼上單篇 Patreon 影片貼文的網址。".into());
        }
        let _ = url.set_scheme("https");
        url.set_fragment(None);
        Ok(url)
    }

    fn explain_error(&self, text: &str, _has_source_page: bool) -> Option<String> {
        if is_cookie_problem(text) {
            return None;
        }
        let message = if mentions(text, &[
            "does not have access", "do not have access", "login required", "401",
            "authenticationerror", "redirect to login", "patron-only", "sign in",
        ]) {
            "這篇 Patreon 貼文需要觀看權限。請在設定中選擇已登入且可觀看該貼文的登入來源。"
        } else if mentions(text, &[
            "no supported media found", "no video formats", "unsupported url", "no suitable extractor",
        ]) {
            NO_VIDEO
        } else if mentions(text, &["403", "forbidden", "cloudflare"]) {
            "Patreon 或影片伺服器拒絕存取。請確認登入來源後重新分析。"
        } else {
            "無法讀取 Patreon 影片。請確認網路連線，或更新下載引擎後再試。"
        };
        Some(message.into())
    }
}

pub fn post_id(url: &Url) -> Option<&str> {
    if !matches!(url.host_str(), Some("patreon.com" | "www.patreon.com")) || url.port().is_some() {
        return None;
    }
    let segments: Vec<_> = url.path().strip_prefix('/')?.trim_end_matches('/').split('/').collect();
    let slug = match segments.as_slice() {
        ["posts", slug] => *slug,
        [creator, "posts", slug] if !creator.is_empty() => *slug,
        _ => return None,
    };
    if !slug.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-')) {
        return None;
    }
    let id = slug.rsplit('-').next()?;
    (!id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())).then_some(id)
}

pub(crate) struct Preview {
    pub manifest: Url,
    title: String,
    pub(crate) duration: Option<f64>,
}

pub(crate) async fn probe_full(
    app: &AppHandle,
    post: &Url,
    browser: BrowserSource,
    cookies: Option<&str>,
) -> Result<Value, String> {
    let info = probe_video(
        app,
        Platform::Patreon,
        post.as_str(),
        None,
        browser,
        cookies,
    )
    .await?;
    if contains_video(&info) {
        Ok(info)
    } else {
        Err(NO_VIDEO.into())
    }
}

pub(crate) async fn analyze(
    app: &AppHandle,
    post: &Url,
    request: &AnalyzeRequest,
) -> Result<(PatreonVersion, Value), String> {
    let full_error = match probe_full(
        app,
        post,
        request.browser_source,
        request.cookie_file_path.as_deref(),
    )
    .await
    {
        Ok(info) => return Ok((PatreonVersion::Full, info)),
        Err(error) => error,
    };
    let Some(preview) = fetch_preview(post).await? else {
        return Err(full_error);
    };
    let mut info = probe_video(
        app,
        Platform::Patreon,
        preview.manifest.as_str(),
        Some(REFERER),
        BrowserSource::None,
        None,
    )
    .await?;
    if !contains_video(&info) {
        return Err(NO_PREVIEW.into());
    }
    let metadata = info.as_object_mut().ok_or(NO_PREVIEW)?;
    metadata.insert("title".into(), preview.title.into());
    if let Some(duration) = preview.duration {
        metadata.insert("duration".into(), duration.into());
    }
    Ok((PatreonVersion::Preview, info))
}

fn contains_video(info: &Value) -> bool {
    let is_video = match info.get("vcodec").and_then(Value::as_str) {
        Some(codec) => codec != "none",
        None => matches!(
            info.get("ext").and_then(Value::as_str),
            Some("mp4" | "mov" | "webm" | "mkv" | "m4v")
        ),
    };
    is_video
        || ["formats", "entries"].iter().any(|key| {
            info.get(key)
                .and_then(Value::as_array)
                .is_some_and(|items| items.iter().any(contains_video))
        })
}

pub(crate) async fn fetch_preview(post: &Url) -> Result<Option<Preview>, String> {
    let id = post_id(post).ok_or("Patreon 網址缺少有效的貼文識別碼。")?;
    let endpoint = format!("{REFERER}api/posts/{id}");
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|_| "無法初始化 Patreon 預覽連線。")?;
    let response = client
        .get(endpoint)
        .query(&[
            ("fields[post]", "title,video_preview"),
            ("json-api-version", "1.0"),
        ])
        .send()
        .await
        .map_err(|_| "無法連線取得 Patreon 預覽，請稍後重試。")?;
    if matches!(response.status().as_u16(), 401 | 403 | 404) {
        return Ok(None);
    }
    let data = response
        .error_for_status()
        .map_err(|_| "Patreon 暫時無法提供預覽資料，請稍後重試。")?
        .json::<Value>()
        .await
        .map_err(|_| "無法讀取 Patreon 預覽資料。")?;
    Ok(preview_from_response(&data, id))
}

fn preview_from_response(response: &Value, id: &str) -> Option<Preview> {
    let post = response.get("data")?;
    if post.get("id")?.as_str()? != id || post.get("type")?.as_str()? != "post" {
        return None;
    }
    let attributes = post.get("attributes")?;
    let preview = attributes.get("video_preview")?;
    let manifest = [
        preview.pointer("/viewer_playback_data/url"),
        preview.get("url"),
    ]
    .into_iter()
    .flatten()
    .filter_map(Value::as_str)
    .filter_map(|raw| Url::parse(raw).ok())
    .find(|url| {
        url.scheme() == "https"
            && url.host_str() == Some("stream.mux.com")
            && url.username().is_empty()
            && url.password().is_none()
            && url.port().is_none()
            && url.path().ends_with(".m3u8")
    })?;
    let title = attributes
        .get("title")
        .and_then(Value::as_str)
        .filter(|title| !title.trim().is_empty())
        .unwrap_or("Patreon 貼文")
        .to_owned();
    let duration = preview
        .get("duration")
        .and_then(Value::as_f64)
        .filter(|value| *value > 0.0);
    Some(Preview {
        manifest,
        title,
        duration,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn uses_only_the_official_preview_of_the_requested_post() {
        let mut data = json!({"data": {"id": "123", "type": "post", "attributes": {
            "title": "Demo post",
            "post_file": {"url": "https://stream.mux.com/full.m3u8"},
            "video_preview": {
                "duration": 30,
                "full_content_duration": 172.7,
                "url": "https://stream.mux.com/legacy-preview.m3u8?token=old",
                "viewer_playback_data": {"url": "https://stream.mux.com/preview.m3u8?token=abc&other=def"}
            }
        }}});
        let preview = preview_from_response(&data, "123").unwrap();
        assert_eq!(preview.title, "Demo post");
        assert_eq!(preview.duration, Some(30.0));
        assert_eq!(
            preview.manifest.as_str(),
            "https://stream.mux.com/preview.m3u8?token=abc&other=def"
        );
        assert!(preview_from_response(&data, "456").is_none());
        data["data"]["attributes"]["video_preview"]["viewer_playback_data"]["url"] =
            json!("https://stream.mux.com.example.org/preview.m3u8");
        assert_eq!(
            preview_from_response(&data, "123").unwrap().manifest.path(),
            "/legacy-preview.m3u8"
        );
        data["data"]["attributes"]["video_preview"] = Value::Null;
        assert!(preview_from_response(&data, "123").is_none());
    }

    #[test]
    fn audio_and_images_do_not_count_as_full_video() {
        assert!(!contains_video(&json!({"duration": 30, "vcodec": "none"})));
        assert!(!contains_video(&json!({"ext": "jpg"})));
        assert!(contains_video(&json!({"ext": "mp4"})));
        assert!(!contains_video(&json!({"ext": "mp4", "vcodec": "none"})));
        assert!(contains_video(
            &json!({"entries": [{"formats": [{"vcodec": "avc1.4d0028"}]}]})
        ));
    }
}
