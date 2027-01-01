use super::{bare_host, mentions, PlatformAdapter};
use crate::models::OutputFormat;
use std::net::{IpAddr, Ipv4Addr};
use url::{Host, Url};

pub struct Web;

/// A media URL and the page to send as its referer.
type Resolved = (Url, String);

/// Sites whose page or manifest address follows a known pattern.
const SITE_RULES: &[fn(&Url) -> Option<Resolved>] = &[numbered_page, numbered_manifest];

impl PlatformAdapter for Web {
    fn supported_outputs(&self) -> &'static [OutputFormat] {
        &[OutputFormat::Mp4, OutputFormat::Mp3, OutputFormat::Original]
    }

    fn canonicalize(&self, url: Url) -> Result<Url, String> {
        match url.host() {
            Some(Host::Domain(name)) => {
                let name = name.trim_end_matches('.');
                if name.is_empty() || name == "localhost" || name.ends_with(".localhost") {
                    return Err("一般網頁模式只接受公開的 http 或 https 網址。".into());
                }
            }
            Some(Host::Ipv4(ip)) if is_private_address(ip.into()) => return Err(PRIVATE.into()),
            Some(Host::Ipv6(ip)) if is_private_address(ip.into()) => return Err(PRIVATE.into()),
            Some(_) => {}
            None => return Err("一般網頁模式只接受公開的 http 或 https 網址。".into()),
        }
        if url.path().to_ascii_lowercase().ends_with(".ts") {
            return Err("這是單一影片片段；請改貼影片網頁或 .m3u8 播放清單網址。".into());
        }
        Ok(url)
    }

    fn explain_error(&self, text: &str, has_source_page: bool) -> Option<String> {
        if mentions(text, &["403", "forbidden", "cloudflare anti-bot"]) {
            return Some(if has_source_page {
                "網站仍拒絕存取。請確認來源頁網址與 Cookie 有效，或改用瀏覽器匯出的 cookies.txt。".into()
            } else {
                "網站拒絕直接存取。請在「來源頁網址」填入實際播放影片的網頁後重試。".into()
            });
        }
        mentions(text, &["unsupported url", "no suitable extractor"])
            .then(|| "無法從這個網頁找出影片；請改貼播放器使用的 .m3u8 播放清單網址。".into())
    }
}

const PRIVATE: &str = "一般網頁模式不接受本機或私人網路位址。";

fn is_private_address(address: IpAddr) -> bool {
    let private_v4 = |ip: Ipv4Addr| {
        ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified()
    };
    match address {
        IpAddr::V4(ip) => private_v4(ip),
        IpAddr::V6(ip) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
                || ip.to_ipv4_mapped().is_some_and(private_v4)
        }
    }
}

/// Applies the site rules; a source page given by the user always wins.
pub fn resolve_media_url(media_url: Url, source_page_url: Option<String>) -> (Url, Option<String>) {
    match SITE_RULES.iter().find_map(|rule| rule(&media_url)) {
        Some((resolved, referer)) => (resolved, source_page_url.or(Some(referer))),
        None => (media_url, source_page_url),
    }
}

fn is_number(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit())
}

fn numbered_page(url: &Url) -> Option<Resolved> {
    if bare_host(url) != "18porn.cc" {
        return None;
    }
    let id = url.path().strip_prefix("/video/")?.strip_suffix(".html")?;
    if !is_number(id) {
        return None;
    }
    let manifest = Url::parse(&format!("https://cdn.18porn.cc/videos/{id}/{id}.m3u8")).ok()?;
    Some((manifest, url.to_string()))
}

fn numbered_manifest(url: &Url) -> Option<Resolved> {
    if bare_host(url) != "cdn.18porn.cc" {
        return None;
    }
    let segments: Vec<_> = url.path_segments()?.collect();
    let ["videos", id, filename] = segments.as_slice() else {
        return None;
    };
    (is_number(id) && filename.eq_ignore_ascii_case(&format!("{id}.m3u8")))
        .then(|| (url.clone(), format!("https://18porn.cc/video/{id}.html")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_every_spelling_of_a_local_address() {
        for link in [
            "http://[::1]/a", "http://[fe80::1]/a", "http://[fd00::1]/a", "http://[::ffff:127.0.0.1]/a",
            "http://127.1/a", "http://10.0.0.1/a", "http://localhost/a", "http://localhost./a", "http://app.localhost/a",
        ] {
            assert!(Web.canonicalize(Url::parse(link).unwrap()).is_err(), "{link}");
        }
        for link in ["http://[2606:4700::1111]/a", "http://1.1.1.1/a", "https://example.com/a"] {
            assert!(Web.canonicalize(Url::parse(link).unwrap()).is_ok(), "{link}");
        }
    }
}
