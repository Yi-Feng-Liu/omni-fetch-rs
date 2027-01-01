import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { vi } from "vitest";
import App from "./App";

const { analyze, enqueue, retry, clearFinished, onTaskChanged } = vi.hoisted(() => ({
  analyze: vi.fn(), enqueue: vi.fn(), retry: vi.fn(), clearFinished: vi.fn(),
  onTaskChanged: vi.fn().mockResolvedValue(() => undefined),
}));
const { checkUpdate, installUpdate } = vi.hoisted(() => ({ checkUpdate: vi.fn(), installUpdate: vi.fn() }));
const logins = vi.hoisted(() => ({
  instagram: { browserSource: "cookiesFile", cookieFilePath: "C:\\ig_cookies.txt" },
  patreon: { browserSource: "cookiesFile", cookieFilePath: "C:\\patreon_cookies.txt" },
  twitter: { browserSource: "cookiesFile", cookieFilePath: "C:\\x_cookies.txt" },
}));

vi.mock("./api", () => ({ api: {
  settings: vi.fn().mockResolvedValue({ outputDirectory: "C:\\Downloads", platformMode: "instagram", logins, noticeAccepted: true }),
  engineInfo: vi.fn().mockResolvedValue({ ytDlpVersion: "2026.08.19", galleryDlVersion: "1.32.12-dev", ffmpegVersion: "ffmpeg 9.0.1", source: "bundled" }),
  analyze,
  enqueue,
  saveSettings: vi.fn((value) => Promise.resolve(value)),
  onTaskChanged,
  onProgress: vi.fn().mockResolvedValue(() => undefined),
  cancel: vi.fn(), retry, clearFinished, openFolder: vi.fn(), checkUpdate, installUpdate,
} }));

vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

const media = {
  url: "https://youtu.be/demo", platform: "youtube", title: "Demo video", uploader: "Creator",
  thumbnail: undefined, durationSeconds: 20, isCarousel: false,
  items: [{ index: 1, id: "demo", title: "Demo video", mediaType: "video" }],
  qualities: [{ height: 720, label: "720p" }, { height: 1080, label: "1080p" }],
  supportedOutputs: ["mp4", "mp3", "original"],
};

const webMedia = {
  url: "https://cdn.example.com/video/master.m3u8", platform: "web", title: "Web video",
  thumbnail: undefined, durationSeconds: 20, isCarousel: false,
  items: [{ index: 1, id: "web-video", title: "Web video", mediaType: "video" }],
  qualities: [], supportedOutputs: ["mp4", "mp3", "original"],
};

describe("App", () => {
  beforeEach(() => { analyze.mockReset(); enqueue.mockReset(); });

  it("disables analysis until a URL is entered", async () => {
    render(<App />);
    await act(async () => undefined);
    expect(screen.getByRole("button", { name: /分析連結/ })).toBeDisabled();
    fireEvent.change(screen.getByLabelText("媒體網址"), { target: { value: "https://youtu.be/demo" } });
    expect(screen.getByRole("button", { name: /分析連結/ })).toBeEnabled();
  });

  it("shows analyzed format and quality choices", async () => {
    analyze.mockResolvedValue(media);
    render(<App />);
    fireEvent.change(screen.getByLabelText("媒體網址"), { target: { value: media.url } });
    fireEvent.click(screen.getByRole("button", { name: /分析連結/ }));
    expect(await screen.findByText("Demo video")).toBeInTheDocument();
    expect(screen.getByText("1080p")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /加入下載佇列/ })).toBeEnabled();
  });

  it("surfaces backend analysis errors", async () => {
    analyze.mockRejectedValue("目前只支援 Instagram 與 YouTube 網址。");
    render(<App />);
    fireEvent.change(screen.getByLabelText("媒體網址"), { target: { value: "https://example.com" } });
    fireEvent.click(screen.getByRole("button", { name: /分析連結/ }));
    await waitFor(() => expect(screen.getByRole("status")).toHaveTextContent("目前只支援"));
  });

  it("offers cookies.txt as an authentication source", async () => {
    render(<App />);
    await act(async () => undefined);
    fireEvent.click(screen.getByRole("button", { name: "設定" }));
    expect(screen.getByRole("option", { name: /cookies\.txt/ })).toBeInTheDocument();
  });

  it("uses and remembers a separate login for each platform", async () => {
    analyze.mockRejectedValue("stop");
    render(<App />);
    await act(async () => undefined);
    const analyzeUrl = async (value: string) => {
      fireEvent.change(screen.getByLabelText("媒體網址"), { target: { value } });
      await act(async () => { fireEvent.click(screen.getByRole("button", { name: /分析連結/ })); });
    };
    await analyzeUrl("https://www.instagram.com/p/demo/");
    expect(analyze).toHaveBeenLastCalledWith(expect.objectContaining(logins.instagram));

    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "YouTube" })); });
    await analyzeUrl("https://youtu.be/demo");
    expect(analyze).toHaveBeenLastCalledWith(expect.objectContaining({ browserSource: "none" }));
    expect(analyze.mock.lastCall?.[0].cookieFilePath).toBeUndefined();
    fireEvent.click(screen.getByRole("button", { name: "設定" }));
    await act(async () => { fireEvent.change(screen.getByLabelText("YouTube 登入來源"), { target: { value: "edge" } }); });

    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Instagram" })); });
    expect(screen.getByLabelText("Instagram 登入來源")).toHaveValue("cookiesFile");
    expect(screen.getByText("ig_cookies.txt")).toBeInTheDocument();
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "YouTube" })); });
    expect(screen.getByLabelText("YouTube 登入來源")).toHaveValue("edge");
  });

  it("uses the Patreon login for Patreon posts in web mode", async () => {
    analyze.mockRejectedValue("stop");
    render(<App />);
    await act(async () => undefined);
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "一般網頁" })); });
    fireEvent.change(screen.getByLabelText("媒體網址"), { target: { value: "https://www.patreon.com/posts/demo-123" } });
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: /分析連結/ })); });
    expect(analyze).toHaveBeenLastCalledWith(expect.objectContaining({ platform: "web", ...logins.patreon }));
  });

  it("switches between Instagram and YouTube modes", async () => {
    render(<App />);
    await act(async () => undefined);
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "YouTube" }));
    });
    expect(screen.getByPlaceholderText(/YouTube 影片/)).toBeInTheDocument();
  });

  async function analyzeCarousel() {
    const share = "https://www.instagram.com/share/p/demo/";
    analyze.mockResolvedValue({
      ...media, url: share, platform: "instagram", title: "Carousel", isCarousel: true, qualities: [],
      supportedOutputs: ["original"],
      items: [1, 2, 3].map((index) => ({ index, id: "post", title: "Carousel", mediaType: index === 2 ? "video" : "image" })),
    });
    enqueue.mockResolvedValue({
      id: "task-ig", request: { outputFormat: "original" }, title: "Carousel", platform: "instagram",
      status: "queued", percent: 0, outputs: [], existingOutputs: 0,
    });
    render(<App />);
    await act(async () => undefined);
    fireEvent.change(screen.getByLabelText("媒體網址"), { target: { value: share } });
    fireEvent.click(screen.getByRole("button", { name: /分析連結/ }));
    await screen.findByText("已選 3 / 3");
  }

  it("downloads only the checked carousel items", async () => {
    await analyzeCarousel();
    fireEvent.click(screen.getByRole("checkbox", { name: "項目 2 · 影片" }));
    expect(screen.getByText("已選 2 / 3")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /加入下載佇列/ }));
    await waitFor(() => expect(enqueue).toHaveBeenCalledWith(expect.objectContaining({ itemCount: 3, selectedItems: [1, 3] })));
    await act(async () => undefined);
  });

  it("sends no selection when every item is checked and blocks an empty one", async () => {
    await analyzeCarousel();
    fireEvent.click(screen.getByRole("button", { name: "全不選" }));
    expect(screen.getByRole("button", { name: /加入下載佇列/ })).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "全選" }));
    fireEvent.click(screen.getByRole("button", { name: /加入下載佇列/ }));
    await waitFor(() => expect(enqueue).toHaveBeenCalledWith(expect.objectContaining({ selectedItems: undefined })));
    await act(async () => undefined);
  });

  it("shows the optional source page only in web mode", async () => {
    render(<App />);
    await act(async () => undefined);
    expect(screen.queryByLabelText("來源頁網址")).not.toBeInTheDocument();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "一般網頁" }));
    });
    expect(screen.getByPlaceholderText(/\.m3u8/)).toBeInTheDocument();
    expect(screen.getByLabelText("來源頁網址")).toBeInTheDocument();
  });

  it("shows the Patreon preview duration and queues the selected version by post URL", async () => {
    const post = "https://www.patreon.com/creator/posts/my-video-123";
    analyze.mockResolvedValue({
      ...webMedia, url: post, platform: "patreon", title: "Patreon clip",
      patreonVersion: "preview", durationSeconds: 30, supportedOutputs: ["mp4"],
    });
    enqueue.mockResolvedValue({
      id: "task-patreon", request: { outputFormat: "mp4", patreonVersion: "preview" },
      title: "Patreon clip", platform: "patreon", status: "queued", percent: 0, outputs: [], existingOutputs: 0,
    });
    render(<App />);
    await act(async () => undefined);
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "Patreon" })); });
    expect(screen.getByPlaceholderText(/Patreon 影片貼文/)).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("媒體網址"), { target: { value: post } });
    fireEvent.click(screen.getByRole("button", { name: /分析連結/ }));
    expect(await screen.findByText(/預覽 · 30 秒/)).toBeInTheDocument();
    expect(analyze).toHaveBeenCalledWith(expect.objectContaining({ url: post, platform: "patreon" }));
    fireEvent.click(screen.getByRole("button", { name: /加入下載佇列/ }));
    await waitFor(() => expect(enqueue).toHaveBeenCalledWith(expect.objectContaining({
      url: post, platform: "patreon", patreonVersion: "preview", outputFormat: "mp4",
    })));
  });

  it.each([
    [["video"], "影片"], [["image", "image"], "圖片"], [["image", "video"], "圖片與影片"],
  ])("detects the content of an X post and downloads the original files (%j)", async (types, label) => {
    const post = "https://x.com/creator/status/123";
    analyze.mockResolvedValue({
      ...media, url: post, platform: "twitter", title: "X post", isCarousel: types.length > 1, qualities: [],
      supportedOutputs: ["original"],
      items: types.map((mediaType, position) => ({ index: position + 1, id: "123", title: "X post", mediaType })),
    });
    enqueue.mockResolvedValue({
      id: "task-x", request: { outputFormat: "original" }, title: "X post", platform: "twitter",
      status: "queued", percent: 0, outputs: [], existingOutputs: 0,
    });
    render(<App />);
    await act(async () => undefined);
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "X (Twitter)" })); });
    fireEvent.change(screen.getByLabelText("媒體網址"), { target: { value: `${post}?s=20` } });
    fireEvent.click(screen.getByRole("button", { name: /分析連結/ }));
    expect(await screen.findByText(new RegExp(`^X \\(TWITTER\\) · ${label}( · \\d 個項目)?$`))).toBeInTheDocument();
    expect(screen.queryByText("影片畫質")).not.toBeInTheDocument();
    expect(analyze).toHaveBeenCalledWith(expect.objectContaining({ platform: "twitter", ...logins.twitter }));
    fireEvent.click(screen.getByRole("button", { name: /加入下載佇列/ }));
    await waitFor(() => expect(enqueue).toHaveBeenCalledWith(expect.objectContaining({
      url: post, platform: "twitter", outputFormat: "original", qualityHeight: undefined, ...logins.twitter,
    })));
    await act(async () => undefined);
  });

  it("marks existing files, reports retry errors and clears ended tasks", async () => {
    const task = { request: { outputFormat: "mp4" }, platform: "youtube", percent: 100, outputs: [], existingOutputs: 0 };
    retry.mockRejectedValue("找不到指定的下載任務。");
    clearFinished.mockResolvedValue(["done", "failed"]);
    render(<App />);
    await act(async () => undefined);
    const publish = onTaskChanged.mock.lastCall![0];
    act(() => {
      publish({ ...task, id: "done", title: "Done", status: "completed", outputs: ["C:\\a.mp4"], existingOutputs: 1 });
      publish({ ...task, id: "failed", title: "Failed", status: "failed" });
      publish({ ...task, id: "waiting", title: "Waiting", status: "queued" });
    });
    expect(screen.getByText("檔案已存在，未重新下載")).toBeInTheDocument();
    await act(async () => { fireEvent.click(screen.getByTitle("重試")); });
    expect(screen.getByRole("status")).toHaveTextContent("找不到指定的下載任務");
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "清除已結束" })); });
    expect(screen.queryByText("Done")).not.toBeInTheDocument();
    expect(screen.queryByText("Failed")).not.toBeInTheDocument();
    expect(screen.getByText("Waiting")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "清除已結束" })).not.toBeInTheDocument();
  });

  it("updates each engine even when another one fails", async () => {
    checkUpdate.mockImplementation((engine) => engine === "ytDlp"
      ? Promise.reject("無法連線至 GitHub 檢查更新。")
      : Promise.resolve({ currentVersion: "1.33.0-dev:2027.01.01", latestVersion: "2027.01.02", updateAvailable: true }));
    installUpdate.mockResolvedValue({ ytDlpVersion: "2026.12.12", galleryDlVersion: "1.33.0-dev:2027.01.02", ffmpegVersion: "9", source: "bundled" });
    render(<App />);
    await act(async () => undefined);
    fireEvent.click(screen.getByRole("button", { name: "設定" }));
    await act(async () => { fireEvent.click(screen.getByRole("button", { name: "檢查引擎更新" })); });
    expect(installUpdate.mock.calls).toEqual([["galleryDl"]]);
    expect(screen.getByRole("status")).toHaveTextContent("yt-dlp 更新失敗：無法連線至 GitHub 檢查更新。 gallery-dl 已更新至 2027.01.02");
    expect(screen.getByText("1.33.0-dev:2027.01.02")).toBeInTheDocument();
  });

  it("passes the source page through analysis and download", async () => {
    analyze.mockResolvedValue(webMedia);
    enqueue.mockResolvedValue({
      id: "task-web", request: { outputFormat: "mp4" }, title: "Web video", platform: "web", status: "queued",
      percent: 0, outputs: [], existingOutputs: 0,
    });
    render(<App />);
    await act(async () => undefined);
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "一般網頁" }));
    });
    fireEvent.change(screen.getByLabelText("媒體網址"), { target: { value: webMedia.url } });
    fireEvent.change(screen.getByLabelText("來源頁網址"), { target: { value: "https://example.com/watch/123" } });
    fireEvent.click(screen.getByRole("button", { name: /分析連結/ }));
    expect(await screen.findByText("Web video")).toBeInTheDocument();
    expect(screen.queryByText("影片畫質")).not.toBeInTheDocument();
    expect(screen.getByLabelText("儲存檔名")).toHaveValue("Web video");
    expect(analyze).toHaveBeenCalledWith(expect.objectContaining({
      platform: "web",
      sourcePageUrl: "https://example.com/watch/123",
    }));
    fireEvent.change(screen.getByLabelText("儲存檔名"), { target: { value: "My clip.mp4" } });
    fireEvent.click(screen.getByRole("button", { name: /加入下載佇列/ }));
    await waitFor(() => expect(enqueue).toHaveBeenCalledWith(expect.objectContaining({
      platform: "web",
      sourcePageUrl: "https://example.com/watch/123",
      outputFilename: "My clip.mp4",
      qualityHeight: undefined,
    })));
    expect(await screen.findByText(/等待下載資料/)).toBeInTheDocument();
  });
});
