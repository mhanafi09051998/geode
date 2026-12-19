//! Shared models, request/response payloads, MIME classifiers, and sheet formulas.
pub mod models;
pub mod requests;
pub mod sheet;

pub use models::*;
pub use requests::*;

pub fn classify_kind(name: &str, mime: &str, is_folder: bool) -> NodeKind {
    if is_folder {
        return NodeKind::Folder;
    }
    let lower = name.to_ascii_lowercase();
    let m = mime.to_ascii_lowercase();
    if lower.ends_with(".gdoc")
        || lower.ends_with(".docx")
        || lower.ends_with(".doc")
        || lower.ends_with(".odt")
        || lower.ends_with(".rtf")
        || m == "application/vnd.geode.doc"
        || m == "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
        || m == "application/vnd.oasis.opendocument.text"
    {
        NodeKind::Doc
    } else if lower.ends_with(".gsheet")
        || lower.ends_with(".xlsx")
        || lower.ends_with(".xls")
        || lower.ends_with(".ods")
        || lower.ends_with(".csv")
        || m == "application/vnd.geode.sheet"
        || m == "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
        || m == "application/vnd.oasis.opendocument.spreadsheet"
    {
        NodeKind::Sheet
    } else if lower.ends_with(".gslides")
        || lower.ends_with(".pptx")
        || lower.ends_with(".ppt")
        || lower.ends_with(".deckcraft")
        || m == "application/vnd.geode.slides"
        || m == "application/vnd.openxmlformats-officedocument.presentationml.presentation"
    {
        NodeKind::Slides
    } else if lower.ends_with(".pdf") || m == "application/pdf" {
        NodeKind::Pdf
    } else if m.starts_with("image/")
        || matches_ext(&lower, &[".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg", ".ico", ".bmp"])
    {
        NodeKind::Image
    } else if m.starts_with("video/")
        || matches_ext(&lower, &[".mp4", ".webm", ".mkv", ".mov", ".avi"])
    {
        NodeKind::Video
    } else if m.starts_with("audio/")
        || matches_ext(&lower, &[".mp3", ".wav", ".ogg", ".flac", ".m4a"])
    {
        NodeKind::Audio
    } else if m.starts_with("text/")
        || m == "application/json"
        || m == "application/xml"
        || matches_ext(
            &lower,
            &[
                ".txt", ".md", ".rs", ".js", ".ts", ".py", ".go", ".html", ".css", ".json",
                ".toml", ".yaml", ".yml", ".csv", ".sql", ".sh", ".xml", ".ini", ".log",
            ],
        )
    {
        NodeKind::Code
    } else if matches_ext(&lower, &[".zip", ".tar", ".gz", ".7z", ".rar", ".xz", ".bz2"])
        || m.contains("zip")
        || m.contains("compressed")
    {
        NodeKind::Archive
    } else {
        NodeKind::Other
    }
}

pub fn guess_mime(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.ends_with(".gdoc") {
        "application/vnd.geode.doc"
    } else if lower.ends_with(".gsheet") {
        "application/vnd.geode.sheet"
    } else if lower.ends_with(".gslides") {
        "application/vnd.geode.slides"
    } else if lower.ends_with(".docx") {
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
    } else if lower.ends_with(".xlsx") {
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
    } else if lower.ends_with(".pptx") {
        "application/vnd.openxmlformats-officedocument.presentationml.presentation"
    } else if lower.ends_with(".odt") {
        "application/vnd.oasis.opendocument.text"
    } else if lower.ends_with(".ods") {
        "application/vnd.oasis.opendocument.spreadsheet"
    } else if lower.ends_with(".rtf") {
        "application/rtf"
    } else if lower.ends_with(".deckcraft") {
        "application/vnd.deckcraft.presentation"
    } else if lower.ends_with(".pdf") {
        "application/pdf"
    } else if lower.ends_with(".png") {
        "image/png"
    } else if lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        "image/jpeg"
    } else if lower.ends_with(".gif") {
        "image/gif"
    } else if lower.ends_with(".webp") {
        "image/webp"
    } else if lower.ends_with(".svg") {
        "image/svg+xml"
    } else if lower.ends_with(".mp4") {
        "video/mp4"
    } else if lower.ends_with(".webm") {
        "video/webm"
    } else if lower.ends_with(".mp3") {
        "audio/mpeg"
    } else if lower.ends_with(".wav") {
        "audio/wav"
    } else if lower.ends_with(".json") {
        "application/json"
    } else if lower.ends_with(".html") || lower.ends_with(".htm") {
        "text/html; charset=utf-8"
    } else if lower.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if lower.ends_with(".js") {
        "text/javascript; charset=utf-8"
    } else if lower.ends_with(".md") {
        "text/markdown; charset=utf-8"
    } else if lower.ends_with(".csv") {
        "text/csv; charset=utf-8"
    } else if lower.ends_with(".zip") {
        "application/zip"
    } else if lower.ends_with(".txt") || lower.ends_with(".rs") || lower.ends_with(".toml")
        || lower.ends_with(".py") || lower.ends_with(".sh") || lower.ends_with(".yml")
        || lower.ends_with(".yaml") || lower.ends_with(".sql") || lower.ends_with(".log")
    {
        "text/plain; charset=utf-8"
    } else {
        "application/octet-stream"
    }
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn matches_ext(lower: &str, exts: &[&str]) -> bool {
    exts.iter().any(|e| lower.ends_with(e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_drive_kinds() {
        assert_eq!(classify_kind("Work", "", true), NodeKind::Folder);
        assert_eq!(classify_kind("Plan.gdoc", "", false), NodeKind::Doc);
        assert_eq!(classify_kind("Budget.gsheet", "", false), NodeKind::Sheet);
        assert_eq!(classify_kind("Deck.gslides", "", false), NodeKind::Slides);
        assert_eq!(classify_kind("Contract.docx", "", false), NodeKind::Doc);
        assert_eq!(classify_kind("Forecast.xlsx", "", false), NodeKind::Sheet);
        assert_eq!(classify_kind("Keynote.pptx", "", false), NodeKind::Slides);
        assert_eq!(classify_kind("Report.pdf", "application/pdf", false), NodeKind::Pdf);
        assert_eq!(classify_kind("photo.webp", "", false), NodeKind::Image);
        assert_eq!(classify_kind("clip.mp4", "", false), NodeKind::Video);
        assert_eq!(classify_kind("main.rs", "", false), NodeKind::Code);
        assert_eq!(classify_kind("backup.tar.gz", "", false), NodeKind::Archive);
    }

    #[test]
    fn formats_byte_sizes() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(2048), "2 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5.0 MB");
    }
}
