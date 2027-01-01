# Omni Fetch

Omni Fetch 是一個 Windows 10/11 x64 桌面下載器，以 Rust、Tauri 2、React 與 TypeScript 製作。Instagram 與 X (Twitter) 由 gallery-dl 處理圖片與影片。YouTube、Patreon 和一般網頁使用 yt-dlp 處理媒體。

> 僅可下載你擁有、已獲授權或平台允許取得的內容。Omni Fetch 不繞過 DRM、付費牆或平台存取控制。

## 開發環境

- Rust 1.88 或更新版本，MSVC target
- Node.js 22 或更新版本
- pnpm 11
- Tauri 2 的 Windows prerequisites（WebView2 與 Microsoft C++ Build Tools）

```powershell
pnpm install
pnpm test
cargo test --manifest-path src-tauri/Cargo.toml
```

若 PATH 已有 `yt-dlp` 與 `ffmpeg`，開發模式可直接使用。若要準備可封裝且已驗證的 sidecar：

```powershell
.\scripts\prepare-tools.ps1
pnpm tauri build
```

`prepare-tools.ps1` 只接受 HTTPS 上游檔案，並依官方校驗清單驗證 SHA-256。工具已符合 `tools-manifest.json` 時會略過下載。安裝檔包含 yt-dlp、gallery-dl、QuickJS 與 ffmpeg；ffprobe 只供開發測試。產生的執行檔位於 `src-tauri/binaries` 且不納入版本控制。

## 架構

- React 僅呼叫 `src/api.ts` 中的 Tauri commands，不具有任意 shell 執行權限。
- Rust 驗證平台、URL、格式、畫質與輸出路徑後才生成 yt-dlp 參數。
- 每個平台的網址規則、輸出格式、gallery-dl 欄位與錯誤說明集中在 `src-tauri/src/platforms/`，前端文字與圖示在 `src/platforms.ts`。新增平台時，加入一個 adapter 檔、在 `Platform` 註冊，再補上前端的型別與設定。
- 單一背景 worker 依序執行任務；狀態透過 `download://progress` 與 `download://state-changed` 推送。
- 下載時顯示即時百分比、速度與剩餘時間；下載引擎尚未提供可量測進度時會顯示持續動畫。
- 可選擇不登入、Chrome、Edge，或由瀏覽器擴充功能匯出的 Netscape `cookies.txt`。每個平台分開記住登入來源，切換平台時自動套用；0.2.3 及更早版本共用的設定會歸給 Instagram。
- Instagram 接受單篇貼文、Reels 與分享連結（`/p/`、`/reel/`、`/tv/`、`/share/`，以及含帳號名稱的貼文網址）；不接受個人主頁。
- X (Twitter) 接受 `x.com` 與 `twitter.com` 的單篇貼文網址（`/帳號/status/數字`），自動判斷圖片或影片。圖片下載原圖，影片直接下載最高畫質的 MP4。公開貼文不需登入；受保護或敏感內容需要設定 X 登入來源；帳號也必須能在 X 網站上看到該內容。
- 含多個項目的貼文可在分析後勾選要下載的圖片或影片，預設全選。
- 一般網頁模式接受影片頁面或直接的 `.m3u8`；若 CDN 驗證 Referer，可在「來源頁網址」填入實際播放影片的網頁。
- 在 Patreon 或一般網頁模式貼上單篇 Patreon 影片貼文。能觀看完整版時優先下載完整版，只有公開預覽時可下載標有「預覽」的 MP4。會員影片使用設定中選擇的 Patreon 登入來源。
- 已知的 `18porn.cc/video/{id}.html` 網址會先自動轉成對應 CDN `.m3u8`，並自動補上原影片頁 Referer；不符合規則時才交由通用解析器處理。
- 一般網頁分析完成後可自訂儲存檔名；副檔名依 MP4、MP3 或原始格式自動決定。
- MP4 檔名會加上實際畫質，例如 `標題 [id] 1080p.mp4`，不同畫質各自存檔；自訂檔名與 Patreon 預覽除外。檔案已存在時不會重新下載，任務會標示「檔案已存在」。
- 相同的下載在進行中只會排入一次。重試沿用原任務，已結束的任務可從佇列清除，檔案會保留。
- App 一次只開啟一個視窗，關閉時會停止進行中的下載。
- App 使用 `cookies.txt` 時只保存檔案路徑，不複製、顯示或記錄 Cookie 內容。
- YouTube 需要 JavaScript 執行環境。yt-dlp 會優先使用電腦上的 Deno 2.3 或 Node.js 22 以上版本，都沒有時使用內建的 QuickJS，分析會多花約 10 秒。
- 設定中的「檢查引擎更新」會分別更新 yt-dlp 與 gallery-dl。更新檔來自與內建版本相同的 GitHub 發布頁，安裝前會以 GitHub 提供的 SHA-256 驗證並試跑。更新後的引擎儲存在 App Local Data；內建引擎永遠保留為回退版本，新版 App 內建的引擎較新時會改用內建版。

## 第一版限制

- 不支援媒體播放清單批次、直播、Instagram Stories、帳號整批下載或跨平台安裝包。
- 一般網頁模式不攔截瀏覽器 Network；yt-dlp 無法辨識頁面時，需自行提供 `.m3u8`。單一 `.ts` 片段不代表完整影片。
- 不支援 DRM、付費牆或其他存取控制繞過。
- 任務與下載歷史只保留在記憶體；`.part` 檔會保留供重新加入同一 URL 時續傳。
- 新版 Windows 上 Chrome／Edge Cookie 可能因 DPAPI／App-Bound Encryption 無法解密；Instagram 建議改選 `cookies.txt`。
- Cookie 檔案等同登入憑證，請勿分享或上傳；登出 Instagram 後通常需要重新匯出。
