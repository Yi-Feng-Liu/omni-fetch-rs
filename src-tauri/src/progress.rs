#[derive(Debug, PartialEq)]
pub struct ParsedProgress {
    pub percent: f64,
    pub downloaded_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub speed: Option<String>,
    pub eta: Option<String>,
}

fn optional_text(value: Option<&&str>) -> Option<String> {
    value
        .map(|v| v.trim())
        .filter(|v| !v.is_empty() && *v != "NA" && *v != "N/A")
        .map(str::to_string)
}

fn optional_number(value: Option<&&str>) -> Option<u64> {
    value
        .and_then(|v| v.trim().parse::<f64>().ok())
        .map(|v| v.max(0.0) as u64)
}

pub fn parse_progress(line: &str) -> Option<ParsedProgress> {
    let fields: Vec<_> = line.trim().split('|').collect();
    if fields.first()? != &"OF_PROGRESS" {
        return None;
    }
    let percent = fields
        .get(1)?
        .trim()
        .trim_end_matches('%')
        .trim()
        .parse::<f64>()
        .ok()?;
    Some(ParsedProgress {
        percent: percent.clamp(0.0, 100.0),
        downloaded_bytes: optional_number(fields.get(2)),
        total_bytes: optional_number(fields.get(3)),
        speed: optional_text(fields.get(4)),
        eta: optional_text(fields.get(5)),
    })
}

#[derive(Debug, PartialEq)]
pub enum EngineLine {
    Progress(ParsedProgress),
    /// yt-dlp found this file, which may be the result or only one of its streams.
    AlreadyDownloaded(String),
    Output { path: String, skipped: bool },
    Item(String),
    Converting,
}

pub fn parse_line(line: &str) -> Option<EngineLine> {
    let line = line.trim();
    let after = |prefix| {
        line.strip_prefix(prefix)
            .map(str::trim)
            .filter(|rest| !rest.is_empty())
            .map(str::to_string)
    };
    if let Some(progress) = parse_progress(line) {
        return Some(EngineLine::Progress(progress));
    }
    if let Some(path) = after("OF_FILE|") {
        return Some(EngineLine::Output { path, skipped: false });
    }
    if let Some(path) = after("OF_SKIP|") {
        return Some(EngineLine::Output { path, skipped: true });
    }
    if let Some(item) = after("OF_ITEM|") {
        return Some(EngineLine::Item(item));
    }
    if let Some(path) = line
        .strip_prefix("[download] ")
        .and_then(|rest| rest.strip_suffix(" has already been downloaded"))
    {
        return Some(EngineLine::AlreadyDownloaded(path.to_string()));
    }
    ["[ExtractAudio]", "[Merger]", "[VideoConvertor]", "[VideoRemuxer]", "[FixupM3u8]"]
        .iter()
        .any(|step| line.starts_with(step))
        .then_some(EngineLine::Converting)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parses_machine_progress() {
        let value = parse_progress("OF_PROGRESS| 42.5%|1024|2048|2.1MiB/s|00:04").unwrap();
        assert_eq!(value.percent, 42.5);
        assert_eq!(value.downloaded_bytes, Some(1024));
        assert_eq!(value.eta.as_deref(), Some("00:04"));
    }
    #[test]
    fn ignores_human_output() {
        assert!(parse_progress("[download] 10%").is_none());
    }
    #[test]
    fn parses_files_and_conversion_steps() {
        let output = |path: &str, skipped| Some(EngineLine::Output { path: path.into(), skipped });
        assert_eq!(parse_line("OF_FILE|C:\\a.mp4"), output("C:\\a.mp4", false));
        assert_eq!(parse_line("OF_SKIP|C:\\a.jpg"), output("C:\\a.jpg", true));
        assert_eq!(
            parse_line("[download] C:\\影片 [1] 720p.mp4 has already been downloaded"),
            Some(EngineLine::AlreadyDownloaded("C:\\影片 [1] 720p.mp4".into()))
        );
        assert_eq!(parse_line("[Merger] Merging formats into \"a.mp4\""), Some(EngineLine::Converting));
        assert_eq!(parse_line("[download] Destination: a.mp4"), None);
        assert_eq!(parse_line("OF_FILE|"), None);
    }
}
