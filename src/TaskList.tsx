import { CheckCircle2, ExternalLink, FolderOpen, Music2, RotateCcw, Square, Video } from "lucide-react";
import { api } from "./api";
import { bytes } from "./format";
import type { DownloadTask } from "./types";

const statusText: Record<DownloadTask["status"], string> = {
  queued: "等待中", analyzing: "分析中", downloading: "下載中", converting: "轉檔中",
  completed: "已完成", failed: "失敗", cancelled: "已取消",
};

export function taskIsActive(task: DownloadTask) {
  return ["queued", "analyzing", "downloading", "converting"].includes(task.status);
}

function taskHasMeasuredProgress(task: DownloadTask) {
  return task.percent > 0 || task.downloadedBytes !== undefined || Boolean(task.speed);
}

interface Props {
  tasks: DownloadTask[];
  /** Runs an action and shows its error. */
  run: (action: Promise<unknown>) => Promise<void>;
}

export function TaskList({ tasks, run }: Props) {
  return tasks.length === 0 ? <div className="empty card"><div><Music2 /></div><h3>還沒有下載項目</h3><p>在上方貼上連結，分析後即可開始。</p></div> :
            <div className="task-list">{tasks.map((task) => <article className="task card" key={task.id}>
              <div className={`task-icon ${task.status}`}>{task.status === "completed" ? <CheckCircle2 /> : task.request.outputFormat === "mp3" ? <Music2 /> : <Video />}</div>
              <div className="task-content">
                <div className="task-title"><strong>{task.title}</strong><span className={task.status}>{statusText[task.status]}</span></div>
                <div className="task-meta">{task.request.outputFormat.toUpperCase()}{task.request.patreonVersion === "preview" && " · 預覽"} · {bytes(task.downloadedBytes)}{task.totalBytes ? ` / ${bytes(task.totalBytes)}` : ""}{task.speed ? ` · ${task.speed}` : ""}{task.eta ? ` · 剩餘 ${task.eta}` : ""}{taskIsActive(task) && !taskHasMeasuredProgress(task) ? " · 等待下載資料…" : ""}</div>
                {task.error && <div className="task-error">{task.error}</div>}
                {taskIsActive(task) && <div className={`progress ${taskHasMeasuredProgress(task) ? "" : "indeterminate"}`}><i style={{ width: `${Math.max(2, task.percent)}%` }} /></div>}
                {task.existingOutputs > 0 && <div className="task-note">{task.existingOutputs === task.outputs.length ? "檔案已存在，未重新下載" : `${task.existingOutputs} 個檔案已存在，未重新下載`}</div>}
                {task.outputs.length > 0 && <div className="outputs">{task.outputs.map((item) => <button key={item} onClick={() => void run(api.openFolder(item))}><ExternalLink size={13} />{item.split(/[\\/]/).at(-1)}</button>)}</div>}
              </div>
              <div className="task-actions">
                {taskIsActive(task) && <button title="取消" onClick={() => void run(api.cancel(task.id))}><Square size={16} /></button>}
                {(task.status === "failed" || task.status === "cancelled") && <button title="重試" onClick={() => void run(api.retry(task.id))}><RotateCcw size={16} /></button>}
                {task.status === "completed" && <button title="開啟資料夾" onClick={() => void run(api.openFolder(task.request.outputDirectory))}><FolderOpen size={16} /></button>}
              </div>
            </article>)}</div>;
}
