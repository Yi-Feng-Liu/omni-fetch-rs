import { Globe2, Instagram, PlaySquare, Twitter, Youtube } from "lucide-react";
import type { Platform } from "./types";

// The backend rules of each platform are in src-tauri/src/platforms.
export const platformModes = {
  instagram: { label: "Instagram", icon: Instagram, placeholder: "貼上 Instagram 貼文或 Reels 網址…", description: "PHOTOS · CAROUSELS · REELS" },
  youtube: { label: "YouTube", icon: Youtube, placeholder: "貼上 YouTube 影片或 Shorts 網址…", description: "VIDEOS · SHORTS · MP3" },
  patreon: { label: "Patreon", icon: PlaySquare, placeholder: "貼上 Patreon 影片貼文網址…", description: "" },
  twitter: { label: "X (Twitter)", icon: Twitter, placeholder: "貼上 X (Twitter) 貼文網址…", description: "PHOTOS · VIDEOS · GIFS" },
  web: { label: "一般網頁", icon: Globe2, placeholder: "貼上影片網頁或 .m3u8 網址…", description: "WEB VIDEO · HLS · M3U8" },
} satisfies Record<Platform, { label: string; icon: typeof Instagram; placeholder: string; description: string }>;
