mod analysis;
mod errors;
mod models;
mod platforms;
mod progress;
mod queue;
mod settings;
mod tools;
mod validation;

use models::{
    AnalyzeRequest, AppSettings, DownloadRequest, DownloadTask, EngineInfo, EngineUpdateInfo,
    MediaAnalysis,
};
use queue::AppState;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State};
use tauri_plugin_opener::OpenerExt;

fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(app
        .path()
        .app_config_dir()
        .map_err(|_| "無法取得應用程式設定路徑。")?
        .join("settings.json"))
}

#[tauri::command]
async fn analyze_url(
    app: AppHandle,
    state: State<'_, AppState>,
    request: AnalyzeRequest,
) -> Result<MediaAnalysis, String> {
    let _engines = state.engines.read().await;
    analysis::analyze(&app, request).await
}

#[tauri::command]
async fn enqueue_download(
    state: State<'_, AppState>,
    request: DownloadRequest,
) -> Result<DownloadTask, String> {
    queue::enqueue(&state, request).await
}

#[tauri::command]
async fn cancel_task(app: AppHandle, state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    queue::notify(&app, &queue::cancel(&state, &task_id).await?);
    Ok(())
}

#[tauri::command]
async fn retry_task(app: AppHandle, state: State<'_, AppState>, task_id: String) -> Result<(), String> {
    queue::notify(&app, &queue::retry(&state, &task_id).await?);
    Ok(())
}

#[tauri::command]
async fn clear_finished_tasks(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    Ok(queue::clear_finished(&state).await)
}

#[tauri::command]
async fn get_settings(app: AppHandle) -> Result<AppSettings, String> {
    Ok(settings::load(&settings_path(&app)?))
}

#[tauri::command]
async fn save_settings(app: AppHandle, mut settings: AppSettings) -> Result<AppSettings, String> {
    crate::validation::validate_output_directory(&settings.output_directory)?;
    let path = settings_path(&app)?;
    crate::settings::validate_logins(&crate::settings::load(&path), &mut settings)?;
    crate::settings::save(&path, &settings)?;
    Ok(settings)
}

#[tauri::command]
async fn get_engine_info(app: AppHandle) -> Result<EngineInfo, String> {
    tools::engine_info(&app).await
}

#[tauri::command]
async fn check_engine_update(app: AppHandle) -> Result<EngineUpdateInfo, String> {
    tools::check_update(&app).await
}

#[tauri::command]
async fn install_engine_update(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<EngineInfo, String> {
    let _engines = state
        .engines
        .try_write()
        .map_err(|_| "請等待目前的分析、下載或更新完成後再更新引擎。")?;
    let _ = app.emit(
        "engine://update-state",
        serde_json::json!({ "status": "downloading" }),
    );
    let result = tools::install_update(&app).await;
    let payload = match &result {
        Ok(info) => serde_json::json!({ "status": "completed", "version": info.yt_dlp_version }),
        Err(message) => serde_json::json!({ "status": "failed", "message": message }),
    };
    let _ = app.emit("engine://update-state", payload);
    result
}

#[tauri::command]
async fn open_output_folder(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<(), String> {
    let requested = Path::new(&path);
    let folder = if requested.is_file() {
        requested.parent().unwrap_or(requested)
    } else {
        requested
    };
    let canonical = folder.canonicalize().map_err(|_| "輸出資料夾不存在。")?;
    let task_dirs: Vec<_> = state
        .tasks
        .read()
        .await
        .values()
        .map(|entry| PathBuf::from(&entry.task.request.output_directory))
        .collect();
    let allowed = task_dirs
        .iter()
        .filter_map(|dir| dir.canonicalize().ok())
        .any(|dir| canonical.starts_with(dir));
    if !allowed {
        return Err("只能開啟目前下載任務的輸出資料夾。".into());
    }
    app.opener()
        .open_path(canonical.to_string_lossy().to_string(), None::<&str>)
        .map_err(|_| "無法開啟輸出資料夾。".into())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let (state, receiver) = queue::create();
    let worker_state = state.clone();
    tauri::Builder::default()
        // Two instances could write the same partial files and settings.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(state)
        .setup(move |app| {
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                {
                    let _engines = worker_state.engines.write().await;
                    let _ = tools::record_engine_version(&handle).await;
                }
                queue::start_worker(handle, worker_state, receiver);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            analyze_url,
            enqueue_download,
            cancel_task,
            retry_task,
            clear_finished_tasks,
            get_settings,
            save_settings,
            get_engine_info,
            check_engine_update,
            install_engine_update,
            open_output_folder,
        ])
        .build(tauri::generate_context!())
        .expect("failed to run Omni Fetch")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                app.state::<AppState>().stop_all();
            }
        });
}
