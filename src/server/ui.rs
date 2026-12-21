// The phone UI (ui/ in the repository), built into the .exe.
// A ui folder next to the .exe wins, so the UI can be edited without rebuilding.
use std::fs;
use std::path::Path;

use super::Reply;

// (url, file in ui/, content type, built-in copy)
const FILES: [(&str, &str, &str, &str); 3] = [
    ("/", "index.html", "text/html; charset=utf-8", include_str!("../../ui/index.html")),
    ("/style.css", "style.css", "text/css; charset=utf-8", include_str!("../../ui/style.css")),
    ("/app.js", "app.js", "text/javascript; charset=utf-8", include_str!("../../ui/app.js")),
];

pub fn file(dir: &Path, path: &str) -> Option<Reply> {
    let path = if path == "/index.html" { "/" } else { path };
    let (_, name, content_type, built_in) = FILES.iter().find(|f| f.0 == path)?;
    let body = fs::read(dir.join("ui").join(name)).unwrap_or_else(|_| built_in.as_bytes().to_vec());
    Some(Reply::bytes(200, content_type, body))
}
