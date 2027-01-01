import { useEffect, useMemo, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import {
  CircleAlert, Download, FolderOpen, Image, LoaderCircle, Settings2, ShieldCheck, Video,
} from "lucide-react";
import { api } from "./api";
import { bytes } from "./format";
import { platformModes } from "./platforms";
import { SettingsPanel } from "./SettingsPanel";
import { TaskList, taskIsActive } from "./TaskList";
import type {
  AppSettings, BrowserSource, DownloadTask, Engine, EngineInfo, LoginSource, MediaAnalysis, MediaItem, OutputFormat, Platform,
  ProgressEvent,
} from "./types";

const initialSettings: AppSettings = {
  outputDirectory: "",
  platformMode: "instagram",
  logins: {},
  noticeAccepted: true,
};

const engines: { id: Engine; name: string }[] = [
  { id: "ytDlp", name: "yt-dlp" }, { id: "galleryDl", name: "gallery-dl" },
];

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

  async function updateEngines() {
    setUpdating(true);
    const results: string[] = [];
    for (const { id, name } of engines) {
      const show = (text: string) => setMessage([...results, `${name} ${text}`].join("\n"));
      // A problem with one engine must not keep the other from being updated.
      try {
        show("檢查中…");
        const update = await api.checkUpdate(id);
        if (update.updateAvailable) {
          show(`正在安裝 ${update.latestVersion}…`);
          setEngine(await api.installUpdate(id));
          results.push(`${name} 已更新至 ${update.latestVersion}`);
        } else results.push(`${name} 已是最新版（${update.currentVersion}）`);
      } catch (error) { results.push(`${name} 更新失敗：${errorText(error)}`); }
    }
    setMessage(results.join("\n"));
    setUpdating(false);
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

        {message && !showSettings && <div className="message" role="status"><CircleAlert size={18} />{message}<button onClick={() => setMessage("")}>×</button></div>}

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
          <TaskList tasks={tasks} run={run} />
        </section>
      </main>

      {showSettings && <SettingsPanel platformLabel={mode.label} login={login} outputDirectory={settings.outputDirectory}
        engine={engine} updating={updating} message={message} onBrowserSource={changeBrowserSource} onCookieFile={chooseCookieFile}
        onDirectory={chooseDirectory} onUpdateEngines={updateEngines} onClose={() => setShowSettings(false)} />}

      {showNotice && <div className="overlay"><aside className="modal notice"><ShieldCheck size={36} /><span>BEFORE YOU START</span><h2>尊重內容，也保護自己。</h2><p>Omni Fetch 僅供下載你擁有、已獲授權，或平台允許下載的內容。請遵守著作權、服務條款與所在地法律。</p><button className="primary full" onClick={() => void acceptNotice()}>我了解並同意</button></aside></div>}
    </div>
  );
}
