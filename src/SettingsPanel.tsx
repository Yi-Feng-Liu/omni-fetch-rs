import { FolderOpen, LoaderCircle, RefreshCw, ShieldCheck } from "lucide-react";
import type { BrowserSource, EngineInfo, LoginSource } from "./types";

interface Props {
  platformLabel: string;
  login: LoginSource;
  outputDirectory: string;
  engine?: EngineInfo;
  updating: boolean;
  /** Shown here because the panel covers the main view. */
  message: string;
  onBrowserSource: (source: BrowserSource) => Promise<void>;
  onCookieFile: () => Promise<void>;
  onDirectory: () => Promise<void>;
  onUpdateEngines: () => Promise<void>;
  onClose: () => void;
}

export function SettingsPanel({
  platformLabel, login, outputDirectory, engine, updating, message,
  onBrowserSource, onCookieFile, onDirectory, onUpdateEngines, onClose,
}: Props) {
  return <div className="overlay" onMouseDown={onClose}><aside className="modal" onMouseDown={(e) => e.stopPropagation()}>
    <div className="modal-title"><div><span>SETTINGS</span><h2>設定</h2></div><button onClick={onClose}>×</button></div>
    <label>{platformLabel} 登入來源<select aria-label={`${platformLabel} 登入來源`} value={login.browserSource} onChange={(e) => void onBrowserSource(e.target.value as BrowserSource)}>
      <option value="none">不使用登入</option><option value="cookiesFile">cookies.txt（建議使用）</option><option value="chrome">Google Chrome</option><option value="edge">Microsoft Edge</option>
    </select><small>每個平台分開記住登入來源；要設定其他平台，請先在主畫面切換。Chrome／Edge 在新版 Windows 上可能因 DPAPI 無法解密；cookies.txt 較穩定。</small></label>
    {login.browserSource === "cookiesFile" && <label>Cookie 檔案
      <button className="folder-picker" onClick={() => void onCookieFile()}><ShieldCheck size={17} /><span>{login.cookieFilePath?.split(/[\\/]/).at(-1) || "選擇 cookies.txt"}</span></button>
      <small>只保存檔案路徑，不複製或顯示 Cookie 內容。登出該網站後 Cookie 可能失效。</small>
    </label>}
    <label>預設儲存位置<button className="folder-picker" onClick={() => void onDirectory()}><FolderOpen size={17} /><span>{outputDirectory || "選擇資料夾"}</span></button></label>
    <div className="engine-box"><div><b>yt-dlp（YouTube）</b><span>{engine?.ytDlpVersion || "偵測中…"}</span></div><div><b>gallery-dl（Instagram／X）</b><span>{engine?.galleryDlVersion || "偵測中…"}</span></div><div><b>FFmpeg</b><span>{engine?.ffmpegVersion || "偵測中…"}</span></div><button disabled={updating} onClick={() => void onUpdateEngines()}>{updating ? <LoaderCircle className="spin" /> : <RefreshCw />}檢查引擎更新</button></div>
    {message && <div className="message" role="status">{message}</div>}
    <button className="primary full" onClick={onClose}>完成</button>
  </aside></div>;
}
