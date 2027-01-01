use crate::{
    errors::friendly_error_for_request,
    models::{
        AnalyzeRequest, BrowserSource, MediaAnalysis, MediaItem, OutputFormat, Platform, QualityOption,
    },
    patreon, tools,
    validation::{
        platform_for_url, resolve_web_media_url, validate_media_url, validate_source_page_url,
    },
};
use serde_json::Value;
use std::collections::BTreeMap;
use tauri::AppHandle;
use tokio::time::{timeout, Duration};

pub async fn analyze(app: &AppHandle, request: AnalyzeRequest) -> Result<MediaAnalysis, String> {
    let parsed = validate_media_url(&request.url, request.platform)?;
    let platform = platform_for_url(request.platform, &parsed);
    if platform.uses_gallery() {
        return analyze_gallery(app, platform, request, parsed.to_string()).await;
    }
    if platform == Platform::Patreon {
        let post = validate_media_url(&request.url, platform)?;
        let (version, json) = patreon::analyze(app, &post, &request).await?;
        let mut result = from_json(post.to_string(), platform, &json)?;
        result.patreon_version = Some(version);
        return Ok(result);
    }
    let (media_url, source_page_url) = if platform == Platform::Web {
        let source_page_url = validate_source_page_url(request.source_page_url.as_deref())?;
        resolve_web_media_url(parsed, source_page_url)?
    } else {
        (parsed, None)
    };
    let json = probe_video(
        app,
        platform,
        media_url.as_str(),
        source_page_url.as_deref(),
        request.browser_source,
        request.cookie_file_path.as_deref(),
    )
    .await?;
    from_json(media_url.to_string(), platform, &json)
}

pub(crate) async fn probe_video(
    app: &AppHandle,
    platform: Platform,
    url: &str,
    source_page_url: Option<&str>,
    browser_source: BrowserSource,
    cookie_file_path: Option<&str>,
) -> Result<Value, String> {
    let mut command = tools::ytdlp_command(app, browser_source, cookie_file_path)?;
    if let Some(source_page_url) = source_page_url {
        command.arg("--referer").arg(source_page_url);
    }
    command.args(["--dump-single-json", "--skip-download", "--no-warnings"]);
    command.arg("--no-playlist");
    command.arg(url);
    let output = timeout(Duration::from_secs(90), command.output())
        .await
        .map_err(|_| "分析逾時，請確認網路連線後重試。")?
        .map_err(|_| "找不到下載引擎。請執行工具準備腳本或重新安裝 Omni Fetch。")?;
    if !output.status.success() {
        return Err(friendly_error_for_request(
            &String::from_utf8_lossy(&output.stderr),
            platform,
            source_page_url.is_some(),
        ));
    }
    let json: Value =
        serde_json::from_slice(&output.stdout).map_err(|_| "下載引擎回傳了無法辨識的媒體資訊。")?;
    if json
        .get("has_drm")
        .or_else(|| json.get("_has_drm"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return Err("此影片受到 DRM 保護，Omni Fetch 不支援下載或繞過保護。".into());
    }
    if json
        .get("is_live")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || json
            .get("live_status")
            .and_then(Value::as_str)
            .is_some_and(|s| s != "not_live")
    {
        return Err("第一版不支援直播下載。".into());
    }
    Ok(json)
}

async fn analyze_gallery(
    app: &AppHandle,
    platform: Platform,
    request: AnalyzeRequest,
    url: String,
) -> Result<MediaAnalysis, String> {
    let mut command = tools::gallery_command(
        app,
        request.browser_source,
        request.cookie_file_path.as_deref(),
    )?;
    command.args([
        "--config-ignore",
        "--no-input",
        "--no-colors",
        "--dump-json",
        "--simulate",
        &url,
    ]);
    let output = timeout(Duration::from_secs(90), command.output())
        .await
        .map_err(|_| "分析逾時，請確認網路連線後重試。")?
        .map_err(|_| "找不到圖片下載引擎，請重新安裝 Omni Fetch。")?;
    if !output.status.success() {
        return Err(friendly_error_for_request(
            &String::from_utf8_lossy(&output.stderr),
            platform,
            false,
        ));
    }
    let json: Value = serde_json::from_slice(&output.stdout)
        .map_err(|_| "圖片下載引擎回傳了無法辨識的媒體資訊。")?;
    from_gallery_json(url, platform, &json)
}

fn gallery_title(value: &Value, platform: Platform) -> Option<String> {
    match platform {
        Platform::Twitter => gallery_string(value, &["content"]),
        _ => gallery_string(value, &["description", "caption", "title"]),
    }
}

fn gallery_uploader(value: &Value, platform: Platform) -> Option<String> {
    match platform {
        Platform::Twitter => value
            .get("author")
            .and_then(|author| gallery_string(author, &["nick", "name"])),
        _ => gallery_string(value, &["username", "owner_username", "user"]),
    }
}

fn gallery_item_id(value: &Value, platform: Platform) -> Option<String> {
    match platform {
        Platform::Twitter => value
            .get("tweet_id")
            .and_then(Value::as_u64)
            .map(|id| id.to_string()),
        _ => gallery_string(
            value,
            &["post_shortcode", "shortcode", "post_id", "media_id", "id"],
        ),
    }
}

fn gallery_string(value: &Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| string(value, key))
}

fn extension_from_url(url: &str) -> String {
    url.split('?')
        .next()
        .and_then(|path| path.rsplit('.').next())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn from_gallery_json(
    url: String,
    platform: Platform,
    json: &Value,
) -> Result<MediaAnalysis, String> {
    let (name, slug) = match platform {
        Platform::Twitter => ("X", "twitter"),
        _ => ("Instagram", "instagram"),
    };
    let records = json.as_array().ok_or("圖片下載引擎回傳格式不正確。")?;
    let mut gallery_metadata: Option<&Value> = None;
    let mut items = Vec::new();
    let mut engine_error = None;
    let mut index = 0;

    for record in records.iter().filter_map(Value::as_array) {
        let kind = record.first().and_then(Value::as_i64).unwrap_or_default();
        let metadata = record.get(2).or_else(|| record.get(1));
        match kind {
            -1 => {
                engine_error = metadata.and_then(|value| match platform {
                    // The message alone can be as vague as "'result'".
                    Platform::Twitter => Some(
                        ["error", "message"]
                            .iter()
                            .filter_map(|key| string(value, key))
                            .collect::<Vec<_>>()
                            .join(": "),
                    ),
                    _ => gallery_string(value, &["message", "error"]),
                });
            }
            2 => gallery_metadata = metadata,
            3 => {
                index += 1;
                let Some(media_url) = record.get(1).and_then(Value::as_str) else {
                    continue;
                };
                let metadata = record.get(2).unwrap_or(json);
                let extension = gallery_string(metadata, &["extension", "ext"])
                    .unwrap_or_else(|| extension_from_url(media_url));
                let media_type =
                    if matches!(extension.as_str(), "mp4" | "webm" | "mov" | "m4v" | "mkv") {
                        "video"
                    } else {
                        "image"
                    };
                let id = gallery_item_id(metadata, platform)
                    .unwrap_or_else(|| format!("{slug}-{index}"));
                let title = gallery_title(metadata, platform)
                    .unwrap_or_else(|| format!("{name} 媒體 {index}"));
                let thumbnail = if media_type == "image" {
                    Some(media_url.to_string())
                } else {
                    gallery_string(metadata, &["thumbnail", "display_url"])
                };
                items.push(MediaItem {
                    index,
                    id,
                    title,
                    media_type: media_type.into(),
                    thumbnail,
                    duration_seconds: metadata.get("duration").and_then(Value::as_f64),
                });
            }
            _ => {}
        }
    }

    if items.is_empty() {
        return Err(engine_error
            .map(|message| friendly_error_for_request(&message, platform, false))
            .unwrap_or_else(|| format!("這個 {name} 網址沒有可下載的圖片或影片。")));
    }
    let metadata = gallery_metadata.unwrap_or(json);
    let title = gallery_title(metadata, platform)
        .or_else(|| items.first().map(|item| item.title.clone()))
        .unwrap_or_else(|| format!("{name} 貼文"));
    let uploader = gallery_uploader(metadata, platform);
    let thumbnail = items.first().and_then(|item| item.thumbnail.clone());
    Ok(MediaAnalysis {
        url,
        platform,
        patreon_version: None,
        title,
        thumbnail,
        uploader,
        duration_seconds: None,
        is_carousel: items.len() > 1,
        items,
        qualities: Vec::new(),
        supported_outputs: vec![OutputFormat::Original],
    })
}

fn string(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn media_item(index: usize, value: &Value) -> MediaItem {
    let ext = string(value, "ext").unwrap_or_default();
    let media_type = if matches!(ext.as_str(), "jpg" | "jpeg" | "png" | "webp") {
        "image"
    } else if value
        .get("vcodec")
        .and_then(Value::as_str)
        .is_some_and(|v| v != "none")
        || value.get("duration").is_some()
    {
        "video"
    } else {
        "image"
    };
    MediaItem {
        index,
        id: string(value, "id").unwrap_or_else(|| "media".into()),
        title: string(value, "title").unwrap_or_else(|| "未命名媒體".into()),
        media_type: media_type.into(),
        thumbnail: string(value, "thumbnail"),
        duration_seconds: value.get("duration").and_then(Value::as_f64),
    }
}

fn collect_qualities(value: &Value, result: &mut BTreeMap<u32, Option<u64>>) {
    let Some(formats) = value.get("formats").and_then(Value::as_array) else {
        return;
    };
    for format in formats {
        let Some(height) = format
            .get("height")
            .and_then(Value::as_u64)
            .filter(|h| *h > 0)
        else {
            continue;
        };
        let has_video = format
            .get("vcodec")
            .and_then(Value::as_str)
            .is_some_and(|v| v != "none");
        if !has_video {
            continue;
        }
        let size = format
            .get("filesize")
            .or_else(|| format.get("filesize_approx"))
            .and_then(Value::as_u64);
        result
            .entry(height as u32)
            .and_modify(|current| {
                if current.is_none() {
                    *current = size;
                }
            })
            .or_insert(size);
    }
}

fn from_json(url: String, platform: Platform, json: &Value) -> Result<MediaAnalysis, String> {
    let entries = json.get("entries").and_then(Value::as_array);
    let items: Vec<_> = entries
        .map(|values| {
            values
                .iter()
                .enumerate()
                .filter(|(_, v)| !v.is_null())
                .map(|(position, v)| media_item(position + 1, v))
                .collect()
        })
        .unwrap_or_else(|| vec![media_item(1, json)]);
    if items.is_empty() {
        return Err("這個網址沒有可下載的媒體。".into());
    }
    let mut quality_map = BTreeMap::new();
    collect_qualities(json, &mut quality_map);
    if let Some(values) = entries {
        for value in values {
            collect_qualities(value, &mut quality_map);
        }
    }
    let qualities = quality_map
        .into_iter()
        .map(|(height, estimated_bytes)| QualityOption {
            height,
            label: format!("{height}p"),
            estimated_bytes,
        })
        .collect();
    let title = string(json, "title")
        .or_else(|| items.first().map(|i| i.title.clone()))
        .unwrap_or_else(|| "未命名媒體".into());
    Ok(MediaAnalysis {
        url,
        platform,
        patreon_version: None,
        title,
        thumbnail: string(json, "thumbnail")
            .or_else(|| items.first().and_then(|i| i.thumbnail.clone())),
        uploader: string(json, "uploader").or_else(|| string(json, "channel")),
        duration_seconds: json.get("duration").and_then(Value::as_f64),
        is_carousel: items.len() > 1,
        items,
        qualities,
        supported_outputs: match platform {
            Platform::Patreon => vec![OutputFormat::Mp4],
            Platform::Youtube | Platform::Web => {
                vec![OutputFormat::Mp4, OutputFormat::Mp3, OutputFormat::Original]
            }
            Platform::Instagram | Platform::Twitter => vec![OutputFormat::Original],
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn maps_video_and_qualities() {
        let json: Value = serde_json::json!({"id":"x","title":"Demo","duration":10.0,"formats":[
            {"height":720,"vcodec":"avc1","filesize":1000}, {"height":1080,"vcodec":"av01"}, {"acodec":"opus","vcodec":"none"}
        ]});
        let result = from_json("https://youtu.be/x".into(), Platform::Youtube, &json).unwrap();
        assert_eq!(result.qualities.len(), 2);
        assert_eq!(result.items[0].media_type, "video");
        assert_eq!(result.supported_outputs.len(), 3);
    }
    #[test]
    fn maps_carousel() {
        let json = serde_json::json!({"title":"Post","entries":[{"id":"1","ext":"jpg"},{"id":"2","ext":"mp4","duration":2}]});
        let result = from_json(
            "https://instagram.com/p/x".into(),
            Platform::Instagram,
            &json,
        )
        .unwrap();
        assert!(result.is_carousel);
        assert_eq!(result.items.len(), 2);
    }

    #[test]
    fn keeps_engine_positions_when_an_entry_is_unavailable() {
        let json = serde_json::json!({"title":"Post","entries":[{"id":"1","ext":"mp4"},null,{"id":"3","ext":"mp4"}]});
        let result = from_json("https://example.com/x".into(), Platform::Web, &json).unwrap();
        let indexes: Vec<_> = result.items.iter().map(|item| item.index).collect();
        assert_eq!(indexes, [1, 3]);
    }

    #[test]
    fn maps_web_video_outputs() {
        let json: Value =
            serde_json::json!({"id":"5378","title":"5378","duration":354.0,"ext":"mp4"});
        let result = from_json(
            "https://cdn.example.com/videos/5378/5378.m3u8".into(),
            Platform::Web,
            &json,
        )
        .unwrap();
        assert_eq!(
            result.supported_outputs,
            vec![OutputFormat::Mp4, OutputFormat::Mp3, OutputFormat::Original]
        );
        assert_eq!(result.items[0].media_type, "video");
    }

    #[test]
    fn maps_gallery_images_and_videos() {
        let json = serde_json::json!([
            [2, null, {"description":"Demo post","username":"creator"}],
            [3, "https://cdn.example/one.jpg", {"extension":"jpg","post_id":"1"}],
            [3, "https://cdn.example/two.mp4", {"extension":"mp4","post_id":"2","thumbnail":"https://cdn.example/two.jpg"}]
        ]);
        let result = from_gallery_json("https://instagram.com/p/demo/".into(), Platform::Instagram, &json).unwrap();
        assert!(result.is_carousel);
        assert_eq!(result.items[0].media_type, "image");
        assert_eq!(result.items[1].media_type, "video");
        assert_eq!((result.items[0].index, result.items[1].index), (1, 2));
        assert_eq!(result.uploader.as_deref(), Some("creator"));
    }

    #[test]
    fn maps_twitter_images_and_videos() {
        let author = serde_json::json!({"name":"creator","nick":"Creator Name"});
        let json = serde_json::json!([
            [2, {"content":"Demo post","author":author,"tweet_id":2138801729307300065u64}],
            [3, "https://pbs.twimg.com/media/abc?format=jpg&name=orig", {"extension":"jpg","content":"Demo post","description":"alt text","tweet_id":2138801729307300065u64}],
            [3, "https://video.twimg.com/vid/1280x720/a.mp4?tag=29", {"extension":"mp4","duration":9.259,"tweet_id":2138801729307300065u64}]
        ]);
        let result = from_gallery_json("https://x.com/creator/status/1".into(), Platform::Twitter, &json).unwrap();
        assert_eq!(result.platform, Platform::Twitter);
        assert_eq!(result.title, "Demo post");
        assert_eq!(result.uploader.as_deref(), Some("Creator Name"));
        assert_eq!(result.supported_outputs, [OutputFormat::Original]);
        assert_eq!(result.items[0].media_type, "image");
        assert_eq!(result.items[0].title, "Demo post");
        assert_eq!(result.items[0].id, "2138801729307300065");
        assert_eq!(result.items[1].media_type, "video");
        assert_eq!(result.items[1].duration_seconds, Some(9.259));
        assert_eq!(result.items[1].title, "X 媒體 2");
    }

    #[test]
    fn explains_twitter_posts_without_media() {
        let analyze = |json| {
            from_gallery_json("https://x.com/jack/status/20".into(), Platform::Twitter, &json).unwrap_err()
        };
        assert!(analyze(serde_json::json!([[2, {"content":"text only"}]])).contains("沒有可下載"));
        assert!(analyze(serde_json::json!([[-1, {"error":"KeyError","message":"'result'"}]])).contains("無法讀取"));
        assert!(analyze(serde_json::json!([[-1, {"error":"AuthRequired","message":"authenticated cookies needed"}]])).contains("登入"));
    }

    #[test]
    fn maps_gallery_login_errors() {
        let json = serde_json::json!([[-1, {"error":"AbortExtraction","message":"HTTP redirect to login page"}]]);
        assert!(
            from_gallery_json("https://instagram.com/p/demo/".into(), Platform::Instagram, &json)
                .unwrap_err()
                .contains("登入")
        );
    }
}
