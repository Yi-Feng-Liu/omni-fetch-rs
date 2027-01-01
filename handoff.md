# YouTube 年齡限制影片：已於 0.2.7 修正

## 症狀與原因

帳號符合年齡資格、`cookies.txt` 也有效，分析影片 `Lqq9H2Cz32M` 仍然失敗。YouTube 要求執行 JavaScript 才提供影片網址，而 yt-dlp 預設只會使用 Deno；Omni Fetch 過去沒有附帶執行環境，也沒有啟用電腦上的 Node.js。 [yt-dlp EJS 文件](https://github.com/yt-dlp/yt-dlp/wiki/EJS)

內建的 yt-dlp 2026.08.19 即使有執行環境，也解不開 2027-01-01 當時的驗證，因此一併升級到 2026.12.12。

## 修正內容

- `src-tauri/src/tools.rs` 的 `js_runtime_args` 提供 Node.js 與內建 QuickJS。yt-dlp 自行檢查版本，依 Deno、Node.js 22 以上、QuickJS 的順序選用。分析與下載共用此設定。
- 安裝檔附帶 QuickJS-NG 0.19.0，版本與雜湊記錄在 `tools-manifest.json`。
- 先前在 `%LOCALAPPDATA%\app.omnifetch.desktop\engine\` 手動建立的 `yt-dlp.conf` 不再需要。檔案存在時仍會讀取，且不會覆蓋其中的 Node.js 路徑。

## 驗證結果

使用 yt-dlp 2026.12.12 與同一份有效 Cookie 的副本：

| 執行環境 | 結果 | 時間 |
|---|---|---|
| 無 | 失敗，只有圖片 | 3 秒 |
| Node.js 24.19.0 | 39 種格式，最高 2160p | 5 秒 |
| QuickJS-NG 0.19.0 | 39 種格式，最高 2160p | 20 秒 |

在 PATH 沒有 Node.js 的情況下，App 以 QuickJS 完成該影片的 144p MP4 下載。Deno 未實測。

## 再次失敗時

1. 出現「需要登入」時，先檢查 `cookies.txt` 是否含有 `LOGIN_INFO`；沒有就重新匯出。
2. Cookie 有效但仍無法分析時，先更新 yt-dlp。YouTube 的驗證會改變，舊版可能無法處理。
