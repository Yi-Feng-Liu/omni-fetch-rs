use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Youtube,
    Instagram,
    Patreon,
    Twitter,
    Web,
}

impl Platform {
    /// Platforms handled by gallery-dl; the others use yt-dlp.
    pub fn uses_gallery(self) -> bool {
        matches!(self, Self::Instagram | Self::Twitter)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum PatreonVersion {
    Full,
    Preview,
}

impl Default for Platform {
    fn default() -> Self {
        Self::Instagram
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum BrowserSource {
    #[default]
    None,
    Chrome,
    Edge,
    CookiesFile,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    Mp4,
    Mp3,
    Original,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TaskStatus {
    Queued,
    Analyzing,
    Downloading,
    Converting,
    Completed,
    Failed,
    Cancelled,
}

impl TaskStatus {
    pub fn is_active(self) -> bool {
        !matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzeRequest {
    pub url: String,
    pub platform: Platform,
    #[serde(default)]
    pub source_page_url: Option<String>,
    pub browser_source: BrowserSource,
    pub cookie_file_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QualityOption {
    pub height: u32,
    pub label: String,
    pub estimated_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaItem {
    /// 1-based position in the download engine's own ordering.
    pub index: usize,
    pub id: String,
    pub title: String,
    pub media_type: String,
    pub thumbnail: Option<String>,
    pub duration_seconds: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaAnalysis {
    pub url: String,
    pub platform: Platform,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub patreon_version: Option<PatreonVersion>,
    pub title: String,
    pub thumbnail: Option<String>,
    pub uploader: Option<String>,
    pub duration_seconds: Option<f64>,
    pub is_carousel: bool,
    pub items: Vec<MediaItem>,
    pub qualities: Vec<QualityOption>,
    pub supported_outputs: Vec<OutputFormat>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadRequest {
    pub url: String,
    pub platform: Platform,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub patreon_version: Option<PatreonVersion>,
    #[serde(default)]
    pub source_page_url: Option<String>,
    #[serde(default)]
    pub output_filename: Option<String>,
    pub browser_source: BrowserSource,
    pub cookie_file_path: Option<String>,
    pub output_format: OutputFormat,
    pub quality_height: Option<u32>,
    pub output_directory: String,
    pub title: Option<String>,
    /// Number of items in the whole post, regardless of the selection.
    pub item_count: Option<usize>,
    /// `MediaItem::index` values to download; `None` downloads everything.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_items: Option<Vec<usize>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTask {
    pub id: String,
    pub request: DownloadRequest,
    pub title: String,
    pub platform: Platform,
    pub status: TaskStatus,
    pub percent: f64,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed: Option<String>,
    pub eta: Option<String>,
    pub current_item: Option<String>,
    pub outputs: Vec<String>,
    /// How many of `outputs` were already on disk and were not downloaded again.
    pub existing_outputs: usize,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LoginSource {
    pub browser_source: BrowserSource,
    pub cookie_file_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub output_directory: String,
    #[serde(default)]
    pub platform_mode: Platform,
    /// Login chosen for each platform; a missing platform uses no login.
    #[serde(default)]
    pub logins: BTreeMap<Platform, LoginSource>,
    pub notice_accepted: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfo {
    pub yt_dlp_version: String,
    pub gallery_dl_version: String,
    pub ffmpeg_version: String,
    pub source: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineUpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressEvent {
    pub task_id: String,
    pub percent: f64,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed: Option<String>,
    pub eta: Option<String>,
    pub current_item: Option<String>,
}
