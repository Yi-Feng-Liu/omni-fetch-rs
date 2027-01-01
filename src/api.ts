import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  AnalyzeRequest, AppSettings, DownloadRequest, DownloadTask, Engine, EngineInfo,
  EngineUpdateInfo, MediaAnalysis, ProgressEvent,
} from "./types";

export const api = {
  analyze: (request: AnalyzeRequest) => invoke<MediaAnalysis>("analyze_url", { request }),
  enqueue: (request: DownloadRequest) => invoke<DownloadTask>("enqueue_download", { request }),
  cancel: (taskId: string) => invoke<void>("cancel_task", { taskId }),
  retry: (taskId: string) => invoke<void>("retry_task", { taskId }),
  clearFinished: () => invoke<string[]>("clear_finished_tasks"),
  settings: () => invoke<AppSettings>("get_settings"),
  saveSettings: (settings: AppSettings) => invoke<AppSettings>("save_settings", { settings }),
  engineInfo: () => invoke<EngineInfo>("get_engine_info"),
  checkUpdate: (engine: Engine) => invoke<EngineUpdateInfo>("check_engine_update", { engine }),
  installUpdate: (engine: Engine) => invoke<EngineInfo>("install_engine_update", { engine }),
  openFolder: (path: string) => invoke<void>("open_output_folder", { path }),
  onProgress: (handler: (event: ProgressEvent) => void): Promise<UnlistenFn> =>
    listen<ProgressEvent>("download://progress", ({ payload }) => handler(payload)),
  onTaskChanged: (handler: (task: DownloadTask) => void): Promise<UnlistenFn> =>
    listen<DownloadTask>("download://state-changed", ({ payload }) => handler(payload)),
};

