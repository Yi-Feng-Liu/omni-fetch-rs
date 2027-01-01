import { useEffect, useMemo, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  CheckCircle2, CircleAlert, Download, ExternalLink, FolderOpen, Image, Instagram, PlaySquare,
  Globe2, LoaderCircle, Music2, RefreshCw, RotateCcw, Settings2, ShieldCheck, Square,
  Twitter, Video, Youtube,
} from "lucide-react";
import { api } from "./api";
import type {
  AppSettings, BrowserSource, DownloadTask, EngineInfo, LoginSource, MediaAnalysis, MediaItem, OutputFormat, Platform,
  ProgressEvent,
} from "./types";

const initialSettings: AppSettings = {
  outputDirectory: "",
  platformMode: "instagram",
  logins: {},
  noticeAccepted: true,
};

const statusText: Record<DownloadTask["status"], string> = {
  queued: "等待中", analyzing: "分析中", downloading: "下載中", converting: "轉檔中",
  completed: "已完成", failed: "失敗", cancelled: "已取消",
};

const platformModes = {
  instagram: { label: "Instagram", icon: Instagram, placeholder: "貼上 Instagram 貼文或 Reels 網址…", description: "PHOTOS · CAROUSELS · REELS" },
  youtube: { label: "YouTube", icon: Youtube, placeholder: "貼上 YouTube 影片或 Shorts 網址…", description: "VIDEOS · SHORTS · MP3" },
  patreon: { label: "Patreon", icon: PlaySquare, placeholder: "貼上 Patreon 影片貼文網址…", description: "" },
  twitter: { label: "X (Twitter)", icon: Twitter, placeholder: "貼上 X (Twitter) 貼文網址…", description: "PHOTOS · VIDEOS · GIFS" },
  web: { label: "一般網頁", icon: Globe2, placeholder: "貼上影片網頁或 .m3u8 網址…", description: "WEB VIDEO · HLS · M3U8" },
} satisfies Record<Platform, { label: string; icon: typeof Instagram; placeholder: string; description: string }>;

const noLogin: LoginSource = { browserSource: "none" };

function isPatreonUrl(value: string) {
  try { return ["patreon.com", "www.patreon.com"].includes(new URL(value.trim()).hostname); }
  catch { return false; }
}

function errorText(error: unknown) {
  if (typeof error === "string") return error;
  if (error instanceof Error) return error.message;
  return "發生未預期的錯誤，請稍後再試。";
}

function bytes(value?: number) {
  if (!value) return "—";
  const units = ["B", "KB", "MB", "GB"];
  let amount = value;
  let index = 0;
  while (amount >= 1024 && index < units.length - 1) { amount /= 1024; index += 1; }
  return `${amount.toFixed(index > 1 ? 1 : 0)} ${units[index]}`;
}

function taskIsActive(task: DownloadTask) {
  return ["queued", "analyzing", "downloading", "converting"].includes(task.status);
}

function taskHasMeasuredProgress(task: DownloadTask) {
  return task.percent > 0 || task.downloadedBytes !== undefined || Boolean(task.speed);
}

function platformLabel(platform: MediaAnalysis["platform"]) {
  return platformModes[platform].label.toUpperCase();
}

function contentTypeLabel(items: MediaItem[]) {
  const hasImage = items.some((item) => item.mediaType === "image");
  const hasVideo = items.some((item) => item.mediaType === "video");
  return hasImage && hasVideo ? "圖片與影片" : hasImage ? "圖片" : "影片";
}

function ItemThumbnail({ item }: { item: MediaItem }) {
  const [failed, setFailed] = useState(false);
  if (item.thumbnail && !failed) return <img src={item.thumbnail} alt="" loading="lazy" onError={() => setFailed(true)} />;
  return <span className="item-placeholder">{item.mediaType === "image" ? <Image /> : <Video />}</span>;
}

export default function App() {
  const [url, setUrl] = useState("");
  const [sourcePageUrl, setSourcePageUrl] = useState("");
  const [outputFilename, setOutputFilename] = useState("");
  const [settings, setSettings] = useState<AppSettings>(initialSettings);
  const [analysis, setAnalysis] = useState<MediaAnalysis>();
  const [selectedItems, setSelectedItems] = useState<number[]>([]);
  const [format, setFormat] = useState<OutputFormat>("mp4");
  const [quality, setQuality] = useState<number>();
  const [tasks, setTasks] = useState<DownloadTask[]>([]);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState("");
  const [showSettings, setShowSettings] = useState(false);
  const [showNotice, setShowNotice] = useState(false);
  const [engine, setEngine] = useState<EngineInfo>();
  const [updating, setUpdating] = useState(false);
  const mode = platformModes[settings.platformMode];
  const login = settings.logins[settings.platformMode] ?? noLogin;

  useEffect(() => {
    Promise.all([api.settings(), api.engineInfo()])
      .then(([saved, info]) => {
        setSettings(saved);
        setShowNotice(!saved.noticeAccepted);
        setEngine(info);
      })
      .catch((error) => setMessage(errorText(error)));

    const unlisteners: Promise<() => void>[] = [
      api.onTaskChanged((task) => setTasks((current) => {
        const exists = current.some((item) => item.id === task.id);
        return exists ? current.map((item) => item.id === task.id ? task : item) : [task, ...current];
      })),
      api.onProgress((event) => updateProgress(event)),
    ];
    return () => { unlisteners.forEach((pending) => void pending.then((fn) => fn())); };
  }, []);

  const selectedQuality = useMemo(
    () => quality ?? analysis?.qualities.at(-1)?.height,
    [analysis, quality],
  );

  const allItemsSelected = selectedItems.length === analysis?.items.length;

  function toggleItem(index: number) {
    setSelectedItems((current) => current.includes(index) ? current.filter((value) => value !== index) : [...current, index].sort((a, b) => a - b));
  }

  function updateProgress(event: ProgressEvent) {
    setTasks((current) => current.map((task) => task.id === event.taskId ? {
      ...task,
      percent: event.percent,
      downloadedBytes: event.downloadedBytes,
      totalBytes: event.totalBytes,
      speed: event.speed,
      eta: event.eta,
      currentItem: event.currentItem,
    } : task));
  }

  // Web mode also accepts Patreon posts, which need the Patreon login.
  function loginFor(mediaUrl: string) {
    const platform = settings.platformMode === "web" && isPatreonUrl(mediaUrl) ? "patreon" : settings.platformMode;
    return settings.logins[platform] ?? noLogin;
  }

  async function analyze() {
    if (!url.trim()) return;
    setBusy(true); setMessage(""); setAnalysis(undefined); setOutputFilename("");
    try {
      const result = await api.analyze({
        url: url.trim(),
        platform: settings.platformMode,
        sourcePageUrl: settings.platformMode === "web" ? sourcePageUrl.trim() || undefined : undefined,
        ...loginFor(url),
      });
      setAnalysis(result);
      setSelectedItems(result.items.map((item) => item.index));
      setOutputFilename(result.platform === "web" ? result.title : "");
      setFormat(result.supportedOutputs.includes("mp4") ? "mp4" : "original");
      setQuality(result.qualities.at(-1)?.height);
    } catch (error) { setMessage(errorText(error)); }
    finally { setBusy(false); }
  }

  async function enqueue() {
    if (!analysis || !settings.outputDirectory) return;
    setBusy(true); setMessage("");
    try {
      const task = await api.enqueue({
        url: analysis.url,
        platform: analysis.platform,
        patreonVersion: analysis.patreonVersion,
        sourcePageUrl: analysis.platform === "web" ? sourcePageUrl.trim() || undefined : undefined,
        outputFilename: analysis.platform === "web" ? outputFilename.trim() || undefined : undefined,
        ...loginFor(analysis.url),
        outputFormat: format,
        qualityHeight: format === "mp4" ? selectedQuality : undefined,
        outputDirectory: settings.outputDirectory,
        title: analysis.title,
        itemCount: analysis.items.at(-1)?.index,
        selectedItems: allItemsSelected ? undefined : selectedItems,
      });
      // An event may already have delivered a newer state of this task.
      setTasks((current) => current.some((item) => item.id === task.id) ? current : [task, ...current]);
      setAnalysis(undefined); setUrl(""); setSourcePageUrl(""); setOutputFilename("");
    } catch (error) { setMessage(errorText(error)); }
    finally { setBusy(false); }
  }

  async function run(action: Promise<unknown>) {
    try { await action; }
    catch (error) { setMessage(errorText(error)); }
  }

  async function clearFinished() {
    const removed = await api.clearFinished();
    setTasks((current) => current.filter((task) => !removed.includes(task.id)));
  }

  async function chooseDirectory() {
    const selected = await open({ directory: true, multiple: false, defaultPath: settings.outputDirectory });
    if (typeof selected === "string") {
      const next = { ...settings, outputDirectory: selected };
      await persist(next);
    }
  }

  async function chooseCookieFile() {
    const selected = await open({
      directory: false,
      multiple: false,
      defaultPath: login.cookieFilePath,
      filters: [{ name: "Netscape cookies.txt", extensions: ["txt"] }],
    });
    if (typeof selected === "string") {
      await saveLogin({ browserSource: "cookiesFile", cookieFilePath: selected });
    }
  }

  async function changeBrowserSource(source: BrowserSource) {
    if (source === "cookiesFile") {
      await chooseCookieFile();
      return;
    }
    await saveLogin({ ...login, browserSource: source });
  }

  async function saveLogin(next: LoginSource) {
    await persist({ ...settings, logins: { ...settings.logins, [settings.platformMode]: next } });
  }

  async function changePlatformMode(platformMode: AppSettings["platformMode"]) {
    setAnalysis(undefined);
    setMessage("");
    setSourcePageUrl("");
    setOutputFilename("");
    await persist({ ...settings, platformMode });
  }

  async function persist(next: AppSettings) {
    const previous = settings;
    setSettings(next);
    try { setSettings(await api.saveSettings(next)); }
    catch (error) { setSettings(previous); setMessage(errorText(error)); }
  }

  async function acceptNotice() {
    await persist({ ...settings, noticeAccepted: true });
    setShowNotice(false);
  }

  async function updateEngine() {
    setUpdating(true); setMessage("");
    try {
      const update = await api.checkUpdate();
      if (!update.updateAvailable) setMessage(`下載引擎已是最新版（${update.currentVersion}）。`);
      else {
        setMessage(`正在安裝 yt-dlp ${update.latestVersion}…`);
        const info = await api.installUpdate();
        setEngine(info); setMessage(`下載引擎已更新至 ${info.ytDlpVersion}。`);
      }
    } catch (error) { setMessage(errorText(error)); }
    finally { setUpdating(false); }
  }

  return (
    <div className="app-shell">
      <header>
        <div className="brand"><div className="brand-mark"><Download size={22} /></div><div><b>Omni Fetch</b><span>MEDIA DOWNLOADER</span></div></div>
        <button className="icon-button" aria-label="設定" onClick={() => setShowSettings(true)}><Settings2 /></button>
      </header>

      <main>
        <section className="hero">
          <div className="mode-switch" aria-label="下載平台">
            {(Object.keys(platformModes) as Platform[]).map((id) => {
              const { label, icon: Icon } = platformModes[id];
              const active = settings.platformMode === id;
              return <button key={id} className={active ? "active" : ""} aria-pressed={active} onClick={() => void changePlatformMode(id)}><Icon size={17} />{label}</button>;
            })}
          </div>
          {mode.description && <div className="eyebrow">{mode.description}</div>}
          <h1>貼上連結，<em>帶走你要的內容。</em></h1>
          <p>下載圖片、影片或轉成高品質 MP3。簡單、快速，檔案留在你的電腦。</p>
          <div className="url-box">
            <input aria-label="媒體網址" value={url} onChange={(e) => setUrl(e.target.value)}
              onKeyDown={(e) => { if (e.key === "Enter") void analyze(); }}
              placeholder={mode.placeholder} />
            <button className="primary" disabled={busy || !url.trim()} onClick={() => void analyze()}>
              {busy ? <LoaderCircle className="spin" size={19} /> : <Download size={19} />} 分析連結
            </button>
          </div>
          {settings.platformMode === "web" && <label className="source-page-field">來源頁網址（選填）
            <input aria-label="來源頁網址" value={sourcePageUrl} onChange={(event) => setSourcePageUrl(event.target.value)} placeholder="例如：https://example.com/watch/123" />
            <small>已知網站會自動轉換；其他 CDN 若拒絕存取，請填入實際播放影片的網頁作為 Referer。</small>
          </label>}
          <div className="trust"><ShieldCheck size={15} /> 僅使用你選擇的登入來源；Omni Fetch 不保存帳號密碼或 Cookie 內容。</div>
        </section>

        {message && <div className="message" role="status"><CircleAlert size={18} />{message}<button onClick={() => setMessage("")}>×</button></div>}

        {analysis && <section className="analysis card">
          {analysis.thumbnail ? <img src={analysis.thumbnail} alt="媒體縮圖" /> : <div className="thumb-placeholder"><Video /></div>}
          <div className="analysis-body">
            <div className="platform">{platformLabel(analysis.platform)}{analysis.platform === "twitter" && ` · ${contentTypeLabel(analysis.items)}`}{analysis.patreonVersion === "preview" && ` · 預覽${analysis.durationSeconds ? ` · ${Math.round(analysis.durationSeconds)} 秒` : ""}`}{analysis.isCarousel && ` · ${analysis.items.length} 個項目`}</div>
            <h2>{analysis.title}</h2>
            {analysis.uploader && <p>{analysis.uploader}</p>}
            <div className="options">
              <label>輸出格式<select value={format} onChange={(e) => setFormat(e.target.value as OutputFormat)}>
                {analysis.supportedOutputs.map((value) => <option key={value} value={value}>{value === "original" ? "原始格式" : value.toUpperCase()}</option>)}
              </select></label>
              {format === "mp4" && analysis.qualities.length > 0 && <label>影片畫質<select value={selectedQuality} onChange={(e) => setQuality(Number(e.target.value))}>
                {analysis.qualities.map((item) => <option value={item.height} key={item.height}>{item.label}{item.estimatedBytes ? ` · ${bytes(item.estimatedBytes)}` : ""}</option>)}
              </select></label>}
              {analysis.platform === "web" && <label className="filename-label">儲存檔名（不含副檔名）
                <input aria-label="儲存檔名" value={outputFilename} maxLength={120} onChange={(event) => setOutputFilename(event.target.value)} />
                <small>Windows 不允許的字元會自動替換，副檔名由輸出格式決定。</small>
              </label>}
              <label className="folder-label">儲存位置<button className="folder-picker" onClick={() => void chooseDirectory()}><FolderOpen size={17} /><span>{settings.outputDirectory || "選擇資料夾"}</span></button></label>
            </div>
            {analysis.isCarousel && <fieldset className="item-picker">
              <legend>選擇要下載的項目</legend>
              <div className="item-toolbar"><span>已選 {selectedItems.length} / {analysis.items.length}</span>
                <button type="button" disabled={allItemsSelected} onClick={() => setSelectedItems(analysis.items.map((item) => item.index))}>全選</button>
                <button type="button" disabled={selectedItems.length === 0} onClick={() => setSelectedItems([])}>全不選</button>
              </div>
              <div className="item-grid">{analysis.items.map((item) => {
                const label = `${item.index} · ${item.mediaType === "image" ? "圖片" : "影片"}`;
                const checked = selectedItems.includes(item.index);
                return <label key={item.index} className={`item ${checked ? "checked" : ""}`} title={item.title}>
                  <ItemThumbnail item={item} />
                  <input type="checkbox" aria-label={`項目 ${label}`} checked={checked} onChange={() => toggleItem(item.index)} />
                  <span className="item-label">{label}</span>
                </label>;
              })}</div>
            </fieldset>}
            <button className="primary download-button" disabled={busy || selectedItems.length === 0 || !settings.outputDirectory || (analysis.platform === "web" && !outputFilename.trim())} onClick={() => void enqueue()}><Download size={18} />加入下載佇列</button>
          </div>
        </section>}

        <section className="queue-section">
          <div className="section-heading"><div><span>DOWNLOAD QUEUE</span><h2>下載佇列</h2></div>{tasks.length > 0 && <div className="queue-summary"><small>{tasks.filter(taskIsActive).length} 個進行中</small>{tasks.some((task) => !taskIsActive(task)) && <button onClick={() => void run(clearFinished())}>清除已結束</button>}</div>}</div>
          {tasks.length === 0 ? <div className="empty card"><div><Music2 /></div><h3>還沒有下載項目</h3><p>在上方貼上連結，分析後即可開始。</p></div> :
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
            </article>)}</div>}
        </section>
      </main>

      {showSettings && <div className="overlay" onMouseDown={() => setShowSettings(false)}><aside className="modal" onMouseDown={(e) => e.stopPropagation()}>
        <div className="modal-title"><div><span>SETTINGS</span><h2>設定</h2></div><button onClick={() => setShowSettings(false)}>×</button></div>
        <label>{mode.label} 登入來源<select aria-label={`${mode.label} 登入來源`} value={login.browserSource} onChange={(e) => void changeBrowserSource(e.target.value as BrowserSource)}>
          <option value="none">不使用登入</option><option value="cookiesFile">cookies.txt（建議使用）</option><option value="chrome">Google Chrome</option><option value="edge">Microsoft Edge</option>
        </select><small>每個平台分開記住登入來源；要設定其他平台，請先在主畫面切換。Chrome／Edge 在新版 Windows 上可能因 DPAPI 無法解密；cookies.txt 較穩定。</small></label>
        {login.browserSource === "cookiesFile" && <label>Cookie 檔案
          <button className="folder-picker" onClick={() => void chooseCookieFile()}><ShieldCheck size={17} /><span>{login.cookieFilePath?.split(/[\\/]/).at(-1) || "選擇 cookies.txt"}</span></button>
          <small>只保存檔案路徑，不複製或顯示 Cookie 內容。登出該網站後 Cookie 可能失效。</small>
        </label>}
        <label>預設儲存位置<button className="folder-picker" onClick={() => void chooseDirectory()}><FolderOpen size={17} /><span>{settings.outputDirectory || "選擇資料夾"}</span></button></label>
        <div className="engine-box"><div><b>yt-dlp（YouTube）</b><span>{engine?.ytDlpVersion || "偵測中…"}</span></div><div><b>gallery-dl（Instagram／X）</b><span>{engine?.galleryDlVersion || "偵測中…"}</span></div><div><b>FFmpeg</b><span>{engine?.ffmpegVersion || "偵測中…"}</span></div><button disabled={updating} onClick={() => void updateEngine()}>{updating ? <LoaderCircle className="spin" /> : <RefreshCw />}檢查 YouTube 引擎更新</button></div>
        <button className="primary full" onClick={() => setShowSettings(false)}>完成</button>
      </aside></div>}

      {showNotice && <div className="overlay"><aside className="modal notice"><ShieldCheck size={36} /><span>BEFORE YOU START</span><h2>尊重內容，也保護自己。</h2><p>Omni Fetch 僅供下載你擁有、已獲授權，或平台允許下載的內容。請遵守著作權、服務條款與所在地法律。</p><button className="primary full" onClick={() => void acceptNotice()}>我了解並同意</button></aside></div>}
    </div>
  );
}
