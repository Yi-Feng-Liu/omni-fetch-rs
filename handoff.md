# YouTube 年齡限制影片排查交接

## 症狀與原因

使用者以符合年齡資格的帳號在 YouTube 網頁上可以播放影片 `Lqq9H2Cz32M`。Omni Fetch 已選取該帳號匯出的 `cookies.txt`，更新 yt-dlp 至 `2026.11.23` 後，分析仍回報 `Sorry, this content is age-restricted. This video is age-restricted and only available on YouTube`。

使用同一引擎版本及同一份 Cookie 進行對照測試。yt-dlp 能辨識 YouTube 帳號 Cookie。原本的分析指令結束碼為 `1`。加上 `--js-runtimes node` 並使用本機 Node.js `v24.19.0` 後，結束碼為 `0`，分析結果包含 39 種格式。yt-dlp 支援 Node.js 22 及以上版本，使用 Node 時須明確啟用。 [yt-dlp EJS 文件](https://github.com/yt-dlp/yt-dlp/wiki/EJS#node)

## 已套用的本機修正

在 Omni Fetch 更新版 `yt-dlp.exe` 的同一目錄建立 `yt-dlp.conf`。Windows 上的目錄為 `%LOCALAPPDATA%\app.omnifetch.desktop\engine\`。設定內容如下，其他電腦請依實際的 Node 安裝位置調整路徑。

```text
--js-runtimes "node:C:/Program Files/nodejs/node.exe"
```

已確認 yt-dlp 自動讀取該設定。用 Omni Fetch 相同的分析參數重測，即使命令列未另外指定執行環境，也能取得 39 種格式。測試使用 Cookie 暫存副本，結束後已移除副本，原始 Cookie 檔保持原樣。 [yt-dlp 設定檔文件](https://github.com/yt-dlp/yt-dlp#configuration)

## 驗證範圍

- 已驗證 yt-dlp 的影片分析。完整下載尚未驗證。
- 修正目前位於該台電腦的引擎目錄。若要讓安裝包支援此行為，可從 `src-tauri/src/tools.rs` 的 `ytdlp_command` 著手，該函式同時供分析與下載使用。整合時需確認有可用 Node.js 和未安裝 Node.js 的電腦都能正常使用各自支援的下載流程。
