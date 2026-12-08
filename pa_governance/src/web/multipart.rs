//! Minimal `multipart/form-data` parser for the upload UI.
//!
//! Works on the raw request body (bytes), so binary ZIP uploads are safe.

use anyhow::{bail, Result};

#[derive(Debug)]
pub struct Part {
    pub name: String,
    pub filename: Option<String>,
    pub data: Vec<u8>,
}

impl Part {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.data).trim().to_string()
    }

    /// A file part that actually carries a file (browsers send an empty
    /// part with `filename=""` when no file was chosen).
    pub fn has_file(&self) -> bool {
        self.filename.as_deref().map(|f| !f.is_empty()).unwrap_or(false) && !self.data.is_empty()
    }
}

/// `multipart/form-data; boundary=----abc` -> `----abc`
pub fn boundary(content_type: &str) -> Option<String> {
    let lower = content_type.to_ascii_lowercase();
    if !lower.starts_with("multipart/form-data") {
        return None;
    }
    let idx = lower.find("boundary=")?;
    let rest = &content_type[idx + "boundary=".len()..];
    let b = rest.split(';').next()?.trim().trim_matches('"');
    (!b.is_empty()).then(|| b.to_string())
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() || from > hay.len() - needle.len() {
        return None;
    }
    let first = needle[0];
    let last_start = hay.len() - needle.len();
    let mut i = from;
    while i <= last_start {
        match hay[i..=last_start].iter().position(|b| *b == first) {
            None => return None,
            Some(off) => {
                i += off;
                if &hay[i..i + needle.len()] == needle {
                    return Some(i);
                }
                i += 1;
            }
        }
    }
    None
}

/// Value of `key="value"` in a header line, ignoring `filename=` when asked for `name=`.
fn attr(header: &str, key: &str) -> Option<String> {
    let pat = format!("{key}=\"");
    let mut from = 0;
    while let Some(rel) = header[from..].find(&pat) {
        let at = from + rel;
        let boundary_ok = at == 0 || matches!(header.as_bytes()[at - 1], b' ' | b';' | b'\t');
        if boundary_ok {
            let start = at + pat.len();
            let end = header[start..].find('"')? + start;
            return Some(header[start..end].to_string());
        }
        from = at + pat.len();
    }
    None
}

pub fn parse(body: &[u8], boundary: &str) -> Result<Vec<Part>> {
    let delim = format!("--{boundary}").into_bytes();
    let mut parts = Vec::new();
    let Some(mut pos) = find(body, &delim, 0) else {
        bail!("malformed upload: boundary not found");
    };
    loop {
        let after = pos + delim.len();
        // Closing delimiter `--boundary--`.
        if body.get(after..after + 2) == Some(b"--") {
            break;
        }
        // Skip the CRLF after the delimiter.
        let start = if body.get(after..after + 2) == Some(b"\r\n") { after + 2 } else { after };
        let Some(next) = find(body, &delim, start) else {
            bail!("malformed upload: unterminated part");
        };
        // Part content ends with CRLF before the next delimiter.
        let mut end = next;
        if end >= start + 2 && &body[end - 2..end] == b"\r\n" {
            end -= 2;
        }
        let chunk = &body[start..end];
        let Some(sep) = find(chunk, b"\r\n\r\n", 0) else {
            bail!("malformed upload: part without headers");
        };
        let headers = String::from_utf8_lossy(&chunk[..sep]).to_string();
        let data = chunk[sep + 4..].to_vec();
        let disposition = headers
            .lines()
            .find(|l| l.to_ascii_lowercase().starts_with("content-disposition:"))
            .unwrap_or("");
        if let Some(name) = attr(disposition, "name") {
            parts.push(Part { name, filename: attr(disposition, "filename"), data });
        }
        pos = next;
    }
    Ok(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(b: &str) -> Vec<u8> {
        let mut v = Vec::new();
        v.extend_from_slice(format!("--{b}\r\nContent-Disposition: form-data; name=\"id\"\r\n\r\nabc123\r\n").as_bytes());
        v.extend_from_slice(format!("--{b}\r\nContent-Disposition: form-data; name=\"zip\"; filename=\"a.zip\"\r\nContent-Type: application/zip\r\n\r\n").as_bytes());
        v.extend_from_slice(&[0, 1, 2, 13, 10, 255, 45, 45]); // binary incl. CRLF and "--"
        v.extend_from_slice(format!("\r\n--{b}\r\nContent-Disposition: form-data; name=\"pdd\"; filename=\"\"\r\n\r\n\r\n--{b}--\r\n").as_bytes());
        v
    }

    #[test]
    fn parses_fields_binary_files_and_empty_uploads() {
        let parts = parse(&body("XyZ"), "XyZ").unwrap();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].name, "id");
        assert_eq!(parts[0].text(), "abc123");
        assert_eq!(parts[1].filename.as_deref(), Some("a.zip"));
        assert_eq!(parts[1].data, vec![0, 1, 2, 13, 10, 255, 45, 45]);
        assert!(parts[1].has_file());
        assert!(!parts[2].has_file());
    }

    #[test]
    fn boundary_extraction() {
        assert_eq!(boundary("multipart/form-data; boundary=----abc").as_deref(), Some("----abc"));
        assert_eq!(boundary("multipart/form-data; boundary=\"q\"; x=1").as_deref(), Some("q"));
        assert_eq!(boundary("application/json"), None);
    }

    #[test]
    fn name_is_not_confused_with_filename() {
        let h = "Content-Disposition: form-data; filename=\"x.md\"; name=\"pdd\"";
        assert_eq!(attr(h, "name").as_deref(), Some("pdd"));
    }

    #[test]
    fn garbage_is_an_error() {
        assert!(parse(b"nothing here", "XyZ").is_err());
    }
}
