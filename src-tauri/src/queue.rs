use crate::{
    errors::friendly_error_for_request,
    models::{
        BrowserSource, DownloadRequest, DownloadTask, OutputFormat, PatreonVersion, Platform,
        ProgressEvent, TaskStatus,
    },
    patreon,
    progress::{parse_item, parse_output, parse_progress, ParsedProgress},
    tools,
    validation::{
        patreon_post_id, platform_for_url, resolve_web_media_url, safe_title, validate_cookie_file,
        validate_media_url, validate_output_directory, validate_output_filename, validate_source_page_url,
    },
};
use std::{collections::HashMap, path::PathBuf, process::Stdio, sync::Arc};
use tauri::{AppHandle, Emitter};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    sync::{mpsc, RwLock},
};
use tokio_util::sync::CancellationToken;
use url::Url;
use uuid::Uuid;

#[derive(Clone)]
pub struct AppState {
    pub tasks: Arc<RwLock<HashMap<String, DownloadTask>>>,
    requests: Arc<RwLock<HashMap<String, DownloadRequest>>>,
    cancellations: Arc<RwLock<HashMap<String, CancellationToken>>>,
    sender: mpsc::Sender<Job>,
}

pub(crate) struct Job {
    id: String,
    request: DownloadRequest,
    token: CancellationToken,
}
enum ProcessLine {
    Stdout(String),
    Stderr(String),
}

pub fn create() -> (AppState, mpsc::Receiver<Job>) {
    let (sender, receiver) = mpsc::channel(256);
    (
        AppState {
            tasks: Arc::new(RwLock::new(HashMap::new())),
            requests: Arc::new(RwLock::new(HashMap::new())),
            cancellations: Arc::new(RwLock::new(HashMap::new())),
            sender,
        },
        receiver,
    )
}

fn new_task(id: String, request: DownloadRequest, platform: Platform) -> DownloadTask {
    DownloadTask {
        id,
        title: request
            .output_filename
            .clone()
            .unwrap_or_else(|| safe_title(request.title.as_deref().unwrap_or("未命名媒體"))),
        request,
        platform,
        status: TaskStatus::Queued,
        percent: 0.0,
        downloaded_bytes: None,
        total_bytes: None,
        speed: None,
        eta: None,
        current_item: None,
        outputs: Vec::new(),
        error: None,
    }
}

fn normalize_selection(
    selected: Option<Vec<usize>>,
    item_count: Option<usize>,
) -> Result<Option<Vec<usize>>, String> {
    let Some(mut selected) = selected else {
        return Ok(None);
    };
    selected.sort_unstable();
    selected.dedup();
    let (Some(&first), Some(&last)) = (selected.first(), selected.last()) else {
        return Err("請至少選擇一個要下載的項目。".into());
    };
    if first == 0 || item_count.is_some_and(|count| last > count) {
        return Err("選擇的項目無效，請重新分析後再試。".into());
    }
    Ok(Some(selected))
}

fn selection_range(request: &DownloadRequest) -> Option<String> {
    request.selected_items.as_ref().map(|items| {
        items
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(",")
    })
}

pub async fn enqueue(
    state: &AppState,
    mut request: DownloadRequest,
) -> Result<DownloadTask, String> {
    let mut canonical_url = validate_media_url(&request.url, request.platform)?;
    let platform = platform_for_url(request.platform, &canonical_url);
    if platform == Platform::Patreon {
        canonical_url = validate_media_url(&request.url, platform)?;
        if request.patreon_version.is_none() {
            return Err("請先分析 Patreon 貼文，再加入下載佇列。".into());
        }
        if request.output_format != OutputFormat::Mp4 {
            return Err("Patreon 影片支援 MP4 輸出。".into());
        }
    } else {
        request.patreon_version = None;
    }
    request.platform = platform;
    if platform == Platform::Web {
        let source_page_url = validate_source_page_url(request.source_page_url.as_deref())?;
        let (media_url, source_page_url) = resolve_web_media_url(canonical_url, source_page_url)?;
        request.url = media_url.to_string();
        request.source_page_url = source_page_url;
    } else {
        request.url = canonical_url.to_string();
        request.source_page_url = None;
    }
    request.output_filename = if platform == Platform::Web {
        request
            .output_filename
            .as_deref()
            .map(validate_output_filename)
            .transpose()?
    } else {
        None
    };
    validate_output_directory(&request.output_directory)?;
    if request.browser_source == crate::models::BrowserSource::CookiesFile {
        let path = request
            .cookie_file_path
            .as_deref()
            .ok_or("請先選擇 cookies.txt 檔案。")?;
        request.cookie_file_path = Some(validate_cookie_file(path)?.to_string_lossy().to_string());
    }
    if platform.uses_gallery() && request.output_format != OutputFormat::Original {
        return Err("Instagram 與 X 內容僅支援原始格式。".into());
    }
    if let Some(height) = request.quality_height {
        if !(144..=4320).contains(&height) {
            return Err("選擇的影片畫質無效。".into());
        }
    }
    request.selected_items = normalize_selection(request.selected_items, request.item_count)?;
    let id = Uuid::new_v4().to_string();
    let token = CancellationToken::new();
    let task = new_task(id.clone(), request.clone(), platform);
    state.tasks.write().await.insert(id.clone(), task.clone());
    state
        .requests
        .write()
        .await
        .insert(id.clone(), request.clone());
    state
        .cancellations
        .write()
        .await
        .insert(id.clone(), token.clone());
    state
        .sender
        .send(Job { id, request, token })
        .await
        .map_err(|_| "下載佇列目前無法使用。")?;
    Ok(task)
}

pub async fn cancel(state: &AppState, id: &str) -> Result<(), String> {
    let token = state
        .cancellations
        .read()
        .await
        .get(id)
        .cloned()
        .ok_or("找不到指定的下載任務。")?;
    token.cancel();
    Ok(())
}

pub async fn retry(state: &AppState, id: &str) -> Result<DownloadTask, String> {
    let task = state
        .tasks
        .read()
        .await
        .get(id)
        .cloned()
        .ok_or("找不到指定的下載任務。")?;
    if !matches!(task.status, TaskStatus::Failed | TaskStatus::Cancelled) {
        return Err("只有失敗或已取消的任務可以重試。".into());
    }
    enqueue(state, task.request).await
}

async fn publish(
    app: &AppHandle,
    state: &AppState,
    id: &str,
    mutate: impl FnOnce(&mut DownloadTask),
) {
    let snapshot = {
        let mut tasks = state.tasks.write().await;
        let Some(task) = tasks.get_mut(id) else {
            return;
        };
        mutate(task);
        task.clone()
    };
    let _ = app.emit("download://state-changed", snapshot);
}

pub fn start_worker(app: AppHandle, state: AppState, mut receiver: mpsc::Receiver<Job>) {
    tauri::async_runtime::spawn(async move {
        while let Some(job) = receiver.recv().await {
            if job.token.is_cancelled() {
                publish(&app, &state, &job.id, |task| {
                    task.status = TaskStatus::Cancelled
                })
                .await;
                continue;
            }
            run_job(&app, &state, job).await;
        }
    });
}

fn ytdlp_download_args(
    request: &DownloadRequest,
    preview_manifest: Option<&Url>,
) -> Result<Vec<String>, String> {
    let output_dir = validate_output_directory(&request.output_directory)?;
    let template: PathBuf = if request.platform == Platform::Web {
        request
            .output_filename
            .as_deref()
            .map(validate_output_filename)
            .transpose()?
            .map(|filename| output_dir.join(format!("{filename}.%(ext)s")))
            .unwrap_or_else(|| output_dir.join("%(title).120B [%(id)s].%(ext)s"))
    } else if preview_manifest.is_some() {
        let post = validate_media_url(&request.url, Platform::Patreon)?;
        let id = patreon_post_id(&post).ok_or("Patreon 網址缺少有效的貼文識別碼。")?;
        let title = safe_title(request.title.as_deref().unwrap_or("Patreon 貼文")).replace('%', "%%");
        output_dir.join(format!("{title} [{id}]-preview.%(ext)s"))
    } else {
        output_dir.join("%(title).120B [%(id)s].%(ext)s")
    };
    let mut args = vec![
        "--newline".into(), "--progress".into(), "--progress-delta".into(), "0.5".into(), "--continue".into(), "--windows-filenames".into(), "--trim-filenames".into(), "180".into(),
        "--progress-template".into(), "download:OF_PROGRESS|%(progress._percent_str)s|%(progress.downloaded_bytes)s|%(progress.total_bytes_estimate)s|%(progress._speed_str)s|%(progress._eta_str)s".into(),
        "--print".into(), "before_dl:OF_ITEM|%(playlist_index)s/%(playlist_count)s".into(),
        "--print".into(), "after_move:OF_FILE|%(filepath)s".into(),
        "--output".into(), template.to_string_lossy().to_string(),
    ];
    if preview_manifest.is_some() {
        args.extend(["--referer".into(), patreon::REFERER.into()]);
    } else if request.platform == Platform::Web {
        if let Some(source_page_url) = validate_source_page_url(request.source_page_url.as_deref())?
        {
            args.push("--referer".into());
            args.push(source_page_url);
        }
    }
    args.push("--no-playlist".into());
    if let Some(range) = selection_range(request) {
        args.extend(["--playlist-items".into(), range]);
    }
    match request.output_format {
        OutputFormat::Mp4 => {
            let mut selector = request
                .quality_height
                .map(|height| format!("bv*[height<={height}]+ba/b[height<={height}]"))
                .unwrap_or_else(|| "bv*+ba/b".into());
            if request.platform == Platform::Patreon {
                let video_only = request.quality_height
                    .map(|height| format!("/bv[height<={height}]"))
                    .unwrap_or_else(|| "/bv".into());
                selector.push_str(&video_only);
            }
            args.extend([
                "--format".into(),
                selector,
                "--merge-output-format".into(),
                "mp4".into(),
            ]);
            if request.platform == Platform::Patreon {
                args.extend(["--remux-video".into(), "mp4".into()]);
            }
        }
        OutputFormat::Mp3 => args.extend([
            "--extract-audio".into(),
            "--audio-format".into(),
            "mp3".into(),
            "--audio-quality".into(),
            "0".into(),
        ]),
        OutputFormat::Original => {}
    }
    args.push(preview_manifest.map(Url::as_str).unwrap_or(&request.url).to_owned());
    Ok(args)
}

fn gallery_download_args(request: &DownloadRequest) -> Result<Vec<String>, String> {
    let output_dir = validate_output_directory(&request.output_directory)?;
    let mut args = vec![
        "--config-ignore".into(),
        "--no-input".into(),
        "--no-colors".into(),
        "--windows-filenames".into(),
        "--directory".into(),
        output_dir.to_string_lossy().to_string(),
        "--Print".into(),
        "after:OF_FILE|{_path}".into(),
    ];
    if let Some(range) = selection_range(request) {
        args.extend(["--range".into(), range]);
    }
    args.push(request.url.clone());
    Ok(args)
}

async fn prepare_download(
    app: &AppHandle,
    request: &DownloadRequest,
    url: &Url,
) -> Result<(Command, Vec<String>), String> {
    if request.platform.uses_gallery() {
        let command = tools::gallery_command(
            app, request.browser_source, request.cookie_file_path.as_deref(),
        )?;
        return Ok((command, gallery_download_args(request)?));
    }
    let mut browser = request.browser_source;
    let mut cookies = request.cookie_file_path.as_deref();
    let preview = match request.patreon_version {
        Some(PatreonVersion::Full) => {
            patreon::probe_full(app, url, browser, cookies).await?;
            None
        }
        Some(PatreonVersion::Preview) => {
            browser = BrowserSource::None;
            cookies = None;
            Some(patreon::fetch_preview(url).await?.ok_or(patreon::NO_PREVIEW)?)
        }
        None => None,
    };
    let command = tools::ytdlp_command(app, browser, cookies)?;
    let args = ytdlp_download_args(request, preview.as_ref().map(|preview| &preview.manifest))?;
    Ok((command, args))
}

async fn run_job(app: &AppHandle, state: &AppState, job: Job) {
    let platform = job.request.platform;
    publish(app, state, &job.id, |task| {
        task.status = TaskStatus::Analyzing
    })
    .await;
    let command_and_args = tokio::select! {
        biased;
        _ = job.token.cancelled() => {
            publish(app, state, &job.id, |task| task.status = TaskStatus::Cancelled).await;
            state.cancellations.write().await.remove(&job.id);
            return;
        }
        prepared = async {
            let url = validate_media_url(&job.request.url, platform)?;
            prepare_download(app, &job.request, &url).await
        } => prepared,
    };
    let (mut command, args) = match command_and_args {
        Ok(value) => value,
        Err(error) => {
            publish(app, state, &job.id, |task| {
                task.status = TaskStatus::Failed;
                task.error = Some(error);
            })
            .await;
            state.cancellations.write().await.remove(&job.id);
            return;
        }
    };
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(_) => {
            publish(app, state, &job.id, |task| {
                task.status = TaskStatus::Failed;
                task.error = Some("無法啟動下載引擎，請執行工具準備腳本或重新安裝。".into());
            })
            .await;
            return;
        }
    };
    let pid = child.id();
    let (line_tx, mut line_rx) = mpsc::channel(128);
    if let Some(stdout) = child.stdout.take() {
        let tx = line_tx.clone();
        tauri::async_runtime::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if tx.send(ProcessLine::Stdout(line)).await.is_err() {
                    break;
                }
            }
        });
    }
    if let Some(stderr) = child.stderr.take() {
        let tx = line_tx.clone();
        tauri::async_runtime::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                if tx.send(ProcessLine::Stderr(line)).await.is_err() {
                    break;
                }
            }
        });
    }
    drop(line_tx);
    publish(app, state, &job.id, |task| {
        task.status = TaskStatus::Downloading
    })
    .await;
    let mut stderr_log = String::new();
    let mut cancelled = false;
    loop {
        tokio::select! {
            _ = job.token.cancelled() => { cancelled = true; terminate_tree(&mut child, pid).await; break; }
            line = line_rx.recv() => match line {
                Some(ProcessLine::Stdout(line)) => {
                    if let Some(progress) = parse_progress(&line) {
                        report_progress(app, state, &job.id, progress).await;
                    } else if let Some(path) = parse_output(&line) {
                        let expected = job.request.selected_items.as_ref().map(Vec::len)
                            .or(job.request.item_count).unwrap_or(1).max(1);
                        publish(app, state, &job.id, |task| {
                            if !task.outputs.contains(&path) { task.outputs.push(path); }
                            if platform.uses_gallery() {
                                task.percent = (task.outputs.len() as f64 / expected as f64 * 100.0).min(99.0);
                            }
                        }).await;
                    } else if let Some(item) = parse_item(&line) {
                        publish(app, state, &job.id, |task| task.current_item = Some(item)).await;
                    }
                }
                Some(ProcessLine::Stderr(line)) => {
                    if let Some(progress) = parse_progress(&line) {
                        report_progress(app, state, &job.id, progress).await;
                    } else {
                        if line.contains("[ExtractAudio]") || line.contains("[Merger]") || line.contains("[VideoConvertor]") {
                            publish(app, state, &job.id, |task| task.status = TaskStatus::Converting).await;
                        }
                        if stderr_log.len() < 65_536 { stderr_log.push_str(&line); stderr_log.push('\n'); }
                    }
                }
                None => break,
            }
        }
    }
    let status = child.wait().await.ok();
    if cancelled || job.token.is_cancelled() {
        publish(app, state, &job.id, |task| {
            task.status = TaskStatus::Cancelled;
            task.speed = None;
            task.eta = None;
        })
        .await;
    } else if status.is_some_and(|s| s.success()) {
        publish(app, state, &job.id, |task| {
            task.status = TaskStatus::Completed;
            task.percent = 100.0;
            task.speed = None;
            task.eta = None;
        })
        .await;
    } else {
        let error = friendly_error_for_request(
            &stderr_log,
            platform,
            job.request.source_page_url.is_some(),
        );
        publish(app, state, &job.id, |task| {
            task.status = TaskStatus::Failed;
            task.error = Some(error);
            task.speed = None;
            task.eta = None;
        })
        .await;
    }
    state.cancellations.write().await.remove(&job.id);
}

async fn report_progress(
    app: &AppHandle,
    state: &AppState,
    task_id: &str,
    progress: ParsedProgress,
) {
    let event = ProgressEvent {
        task_id: task_id.to_string(),
        percent: progress.percent,
        downloaded_bytes: progress.downloaded_bytes,
        total_bytes: progress.total_bytes,
        speed: progress.speed.clone(),
        eta: progress.eta.clone(),
        current_item: None,
    };
    publish(app, state, task_id, |task| {
        task.percent = progress.percent;
        task.downloaded_bytes = progress.downloaded_bytes;
        task.total_bytes = progress.total_bytes;
        task.speed = progress.speed;
        task.eta = progress.eta;
    })
    .await;
    let _ = app.emit("download://progress", event);
}

async fn terminate_tree(child: &mut Child, pid: Option<u32>) {
    #[cfg(windows)]
    if let Some(pid) = pid {
        let mut command = tokio::process::Command::new("taskkill");
        tools::hide_window(&mut command);
        let _ = command
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .output()
            .await;
    }
    let _ = child.kill().await;
}

#[cfg(test)]
mod tests {
    use super::*;
    fn request(format: OutputFormat) -> DownloadRequest {
        DownloadRequest {
            url: "https://youtu.be/test".into(),
            platform: Platform::Youtube,
            patreon_version: None,
            source_page_url: None,
            output_filename: None,
            browser_source: Default::default(),
            cookie_file_path: None,
            output_format: format,
            quality_height: Some(1080),
            output_directory: std::env::temp_dir().display().to_string(),
            title: None,
            item_count: Some(1),
            selected_items: None,
        }
    }
    #[test]
    fn builds_mp4_arguments_without_shell_text() {
        let args = ytdlp_download_args(&request(OutputFormat::Mp4), None).unwrap();
        assert!(args.contains(&"--progress".to_string()));
        assert!(args.contains(&"--progress-delta".to_string()));
        assert!(args.contains(&"bv*[height<=1080]+ba/b[height<=1080]".to_string()));
        assert_eq!(args.last().unwrap(), "https://youtu.be/test");
    }
    #[test]
    fn builds_mp3_arguments() {
        let args = ytdlp_download_args(&request(OutputFormat::Mp3), None).unwrap();
        assert!(args.contains(&"--extract-audio".to_string()));
        assert!(args.contains(&"--audio-quality".to_string()));
    }
    #[test]
    fn builds_instagram_gallery_arguments() {
        let mut value = request(OutputFormat::Original);
        value.url = "https://www.instagram.com/p/demo/".into();
        value.platform = Platform::Instagram;
        let args = gallery_download_args(&value).unwrap();
        assert!(args.contains(&"--directory".to_string()));
        assert!(args.contains(&"after:OF_FILE|{_path}".to_string()));
        assert!(!args.contains(&"--range".to_string()));

        value.selected_items = Some(vec![1, 3]);
        let args = gallery_download_args(&value).unwrap();
        assert!(args.windows(2).any(|pair| pair == ["--range", "1,3"]));
        assert_eq!(args.last(), Some(&value.url));
    }

    #[test]
    fn limits_ytdlp_playlists_to_the_selected_items() {
        let mut value = request(OutputFormat::Mp4);
        let args = ytdlp_download_args(&value, None).unwrap();
        assert!(!args.contains(&"--playlist-items".to_string()));
        value.selected_items = Some(vec![2, 5]);
        let args = ytdlp_download_args(&value, None).unwrap();
        assert!(args.windows(2).any(|pair| pair == ["--playlist-items", "2,5"]));
    }

    #[test]
    fn normalizes_and_rejects_invalid_selections() {
        assert_eq!(normalize_selection(None, Some(3)).unwrap(), None);
        assert_eq!(
            normalize_selection(Some(vec![3, 1, 3]), Some(3)).unwrap(),
            Some(vec![1, 3])
        );
        for invalid in [vec![], vec![0, 1], vec![4]] {
            assert!(normalize_selection(Some(invalid), Some(3)).is_err());
        }
    }

    #[tokio::test]
    async fn a_retry_keeps_the_selected_items() {
        let (state, mut receiver) = create();
        let mut value = request(OutputFormat::Original);
        value.url = "https://www.instagram.com/share/p/demo/".into();
        value.platform = Platform::Instagram;
        value.item_count = Some(5);
        value.selected_items = Some(vec![5, 2]);
        let task = enqueue(&state, value).await.unwrap();
        receiver.recv().await.unwrap();
        state.tasks.write().await.get_mut(&task.id).unwrap().status = TaskStatus::Failed;
        let retried = retry(&state, &task.id).await.unwrap();
        assert_eq!(retried.request.selected_items, Some(vec![2, 5]));
    }

    #[tokio::test]
    async fn twitter_downloads_only_accept_the_original_format() {
        let (state, mut receiver) = create();
        let mut value = request(OutputFormat::Mp4);
        value.url = "https://x.com/user/status/123?s=20".into();
        value.platform = Platform::Twitter;
        assert!(enqueue(&state, value.clone()).await.is_err());
        value.output_format = OutputFormat::Original;
        enqueue(&state, value).await.unwrap();
        let job = receiver.recv().await.unwrap();
        assert_eq!(job.request.url, "https://x.com/user/status/123");
    }

    #[tokio::test]
    #[ignore = "requires network access and prepared sidecars"]
    async fn downloads_live_twitter_posts() {
        let binaries = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("binaries");
        for (link, selected, extension, count) in [
            ("https://x.com/binabinai/status/2138649278939811987", None, "mp4", 1),
            ("https://x.com/callmeAm_T/status/2138801729307300065", None, "jpg", 3),
            ("https://x.com/callmeAm_T/status/2138801729307300065", Some(vec![1, 3]), "jpg", 2),
        ] {
            let output = tempfile::tempdir().unwrap();
            let mut value = request(OutputFormat::Original);
            value.platform = Platform::Twitter;
            value.url = link.into();
            value.selected_items = selected;
            value.output_directory = output.path().display().to_string();
            let result = Command::new(binaries.join("gallery-dl.exe"))
                .args(gallery_download_args(&value).unwrap())
                .output().await.unwrap();
            assert!(result.status.success(), "gallery-dl exited with {}", result.status);
            let reported = String::from_utf8_lossy(&result.stdout).lines().filter_map(parse_output).count();
            assert_eq!(reported, count);
            let files: Vec<_> = std::fs::read_dir(output.path()).unwrap().map(|file| file.unwrap().path()).collect();
            assert_eq!(files.len(), count);
            assert!(files.iter().all(|file| file.extension().is_some_and(|value| value == extension)));
            if extension == "mp4" {
                let probe = Command::new(binaries.join("ffprobe.exe"))
                    .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "stream=width,height", "-of", "csv=p=0"])
                    .arg(&files[0]).output().await.unwrap();
                assert_eq!(String::from_utf8_lossy(&probe.stdout).trim(), "1280,720");
            }
        }
    }

    #[test]
    fn adds_web_referer_as_separate_arguments() {
        let mut value = request(OutputFormat::Mp4);
        value.url = "https://cdn.example.com/video/master.m3u8".into();
        value.platform = Platform::Web;
        value.source_page_url = Some("https://example.com/watch/123".into());
        let args = ytdlp_download_args(&value, None).unwrap();
        let position = args.iter().position(|arg| arg == "--referer").unwrap();
        assert_eq!(args[position + 1], "https://example.com/watch/123");
        assert_eq!(args.last().unwrap(), &value.url);
    }

    #[test]
    fn uses_custom_filename_only_for_web_downloads() {
        let mut value = request(OutputFormat::Mp4);
        value.url = "https://cdn.example.com/video/master.m3u8".into();
        value.platform = Platform::Web;
        value.output_filename = Some("My video.mp4".into());
        let args = ytdlp_download_args(&value, None).unwrap();
        let position = args.iter().position(|arg| arg == "--output").unwrap();
        assert!(args[position + 1].ends_with("My video.%(ext)s"));

        value.platform = Platform::Youtube;
        let args = ytdlp_download_args(&value, None).unwrap();
        let position = args.iter().position(|arg| arg == "--output").unwrap();
        assert!(args[position + 1].contains("%(title).120B"));
    }

    #[test]
    fn patreon_download_uses_the_selected_source() {
        let mut value = request(OutputFormat::Mp4);
        value.url = "https://www.patreon.com/creator/posts/my-post-123".into();
        value.platform = Platform::Patreon;
        value.title = Some("100% clip".into());
        value.patreon_version = Some(PatreonVersion::Preview);
        for token in ["first", "renewed"] {
            let manifest = Url::parse(&format!("https://stream.mux.com/demo.m3u8?token={token}")).unwrap();
            let args = ytdlp_download_args(&value, Some(&manifest)).unwrap();
            assert!(args.iter().any(|arg| arg.ends_with("100%% clip [123]-preview.%(ext)s")));
            assert!(args.windows(2).any(|pair| pair == ["--referer", patreon::REFERER]));
            assert!(args.windows(2).any(|pair| pair == ["--remux-video", "mp4"]));
            assert_eq!(args.last().unwrap(), manifest.as_str());
        }
        value.patreon_version = Some(PatreonVersion::Full);
        let args = ytdlp_download_args(&value, None).unwrap();
        assert!(!args.iter().any(|arg| arg.contains("-preview")));
        assert_eq!(args.last(), Some(&value.url));
    }

    #[tokio::test]
    async fn a_patreon_retry_keeps_the_post_url_and_preview_choice() {
        let (state, mut receiver) = create();
        let mut value = request(OutputFormat::Mp4);
        value.url = "https://www.patreon.com/creator/posts/my-post-123".into();
        value.platform = Platform::Web;
        value.patreon_version = Some(PatreonVersion::Preview);
        let task = enqueue(&state, value.clone()).await.unwrap();
        assert_eq!(task.platform, Platform::Patreon);
        let original = receiver.recv().await.unwrap();
        assert_eq!(original.request.url, value.url);
        state.tasks.write().await.get_mut(&task.id).unwrap().status = TaskStatus::Failed;
        let retried = retry(&state, &task.id).await.unwrap();
        assert_eq!(retried.request.url, value.url);
        assert_eq!(retried.request.patreon_version, Some(PatreonVersion::Preview));
    }

    #[tokio::test]
    #[ignore = "requires network access, prepared sidecars and a Patreon post with a public preview"]
    async fn downloads_live_patreon_preview() {
        let input = std::env::var("OMNI_FETCH_PATREON_SMOKE_URL").expect("set the smoke-test post URL");
        let post = validate_media_url(&input, Platform::Patreon).unwrap();
        let preview = patreon::fetch_preview(&post).await.unwrap().expect("post offers a preview");
        let output = tempfile::tempdir().unwrap();
        let binaries = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("binaries");
        let mut value = request(OutputFormat::Mp4);
        value.platform = Platform::Patreon;
        value.patreon_version = Some(PatreonVersion::Preview);
        value.url = post.to_string();
        value.output_directory = output.path().display().to_string();
        let result = Command::new(binaries.join("yt-dlp.exe"))
            .args(["--ignore-config", "--no-update", "--socket-timeout", "15", "--retries", "0", "--ffmpeg-location"])
            .arg(&binaries)
            .args(ytdlp_download_args(&value, Some(&preview.manifest)).unwrap())
            .output().await.unwrap();
        assert!(result.status.success(), "yt-dlp exited with {}", result.status);
        let file = std::fs::read_dir(output.path()).unwrap().next().unwrap().unwrap().path();
        assert!(file.to_string_lossy().ends_with("-preview.mp4"));
        let probe = Command::new(binaries.join("ffprobe.exe"))
            .args(["-v", "error", "-show_entries", "format=duration", "-of", "default=nw=1:nk=1"])
            .arg(file).output().await.unwrap();
        assert!(probe.status.success());
        let duration: f64 = String::from_utf8(probe.stdout).unwrap().trim().parse().unwrap();
        assert!((duration - preview.duration.expect("preview metadata duration")).abs() < 1.0, "MP4 duration was {duration}s");
    }
}
