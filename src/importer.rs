use crate::access::normalize_doi;
use crate::models::{AccessStatus, FullTextSection, ImportResult, JournalArticle, JournalSource};
use flate2::read::ZlibDecoder;
use regex::Regex;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use uuid::Uuid;

const MAX_PDF_STREAMS: usize = 300;
const MAX_PDF_OUTPUT_CHARS: usize = 60_000;
const MAX_INFLATED_STREAM_BYTES: u64 = 4 * 1024 * 1024;

fn parse_bibtex_entries(content: &str, file_path: &Path) -> Vec<JournalArticle> {
    let entry_re = Regex::new(r"(?s)@\w+\s*\{[^,]+,(.*?)\n\}").unwrap();
    let field_re = Regex::new(r#"(?s)(\w+)\s*=\s*(?:\{((?:[^{}]|\{[^{}]*\})*)\}|"([^"]*)")"#).unwrap();
    let mut articles = Vec::new();
    let filename = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file.bib");

    for cap in entry_re.captures_iter(content) {
        let body = &cap[1];
        let mut fields: HashMap<String, String> = HashMap::new();
        for fcap in field_re.captures_iter(body) {
            let key = fcap[1].to_lowercase();
            let raw_val = fcap
                .get(2)
                .or_else(|| fcap.get(3))
                .map(|m| m.as_str())
                .unwrap_or("");
            let cleaned = raw_val.split_whitespace().collect::<Vec<_>>().join(" ");
            fields.insert(key, cleaned);
        }

        let title = match fields.get("title") {
            Some(t) if !t.trim().is_empty() => t.replace('{', "").replace('}', "").trim().to_string(),
            _ => continue,
        };

        let authors = fields
            .get("author")
            .map(|a| {
                a.split(" and ")
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect::<Vec<_>>()
            })
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| vec!["Unknown Author".to_string()]);

        let year = fields.get("year").and_then(|y| y.parse::<i32>().ok());
        let doi = fields
            .get("doi")
            .map(|d| normalize_doi(d))
            .filter(|d| !d.is_empty());

        let id = doi
            .as_ref()
            .map(|d| format!("doi:{}", d.to_lowercase()))
            .unwrap_or_else(|| format!("local:{}", Uuid::new_v4()));

        let journal_name = fields
            .get("journal")
            .or_else(|| fields.get("booktitle"))
            .cloned()
            .unwrap_or_else(|| "Imported BibTeX Reference".to_string());

        let concepts = fields
            .get("keywords")
            .map(|k| {
                k.split([',', ';'])
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .take(6)
                    .collect()
            })
            .unwrap_or_default();

        let mut badges = vec!["Local Import".to_string()];
        if doi.is_some() {
            badges.push("DOI Verified".to_string());
        }

        articles.push(JournalArticle {
            id,
            title,
            authors,
            journal_name,
            publisher: fields.get("publisher").cloned(),
            year,
            published_date: None,
            url: fields
                .get("url")
                .cloned()
                .or_else(|| doi.as_ref().map(|d| format!("https://doi.org/{d}"))),
            pdf_url: None,
            doi: doi.clone(),
            oa_status: AccessStatus::LocalFile,
            oa_source_note: Some(format!("Imported from {filename}")),
            abstract_text: fields.get("abstract").cloned().unwrap_or_else(|| {
                "Imported reference without embedded abstract. Add notes or highlight key findings."
                    .to_string()
            }),
            full_text_excerpt: None,
            full_text_sections: Vec::new(),
            full_text_source: None,
            citation_count: 0,
            is_peer_reviewed: fields.contains_key("journal") || doi.is_some(),
            credibility_score: if doi.is_some() { 82 } else { 68 },
            credibility_badges: badges,
            sources: vec![JournalSource::LocalImport],
            concepts,
            auto_highlights: Vec::new(),
            relevance_score: 0,
            matched_question: None,
            local_file_path: Some(file_path.to_string_lossy().to_string()),
        });
    }

    articles
}

fn parse_ris_entries(content: &str, file_path: &Path) -> Vec<JournalArticle> {
    let mut articles = Vec::new();
    let filename = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file.ris");
    let line_re = Regex::new(r"^([A-Z0-9]{2})\s*-\s*(.*)$").unwrap();

    for block in content.split("ER  -") {
        let mut title = String::new();
        let mut authors = Vec::new();
        let mut journal = String::new();
        let mut publisher = None;
        let mut year = None;
        let mut doi = None;
        let mut url = None;
        let mut abstract_text = String::new();
        let mut concepts = Vec::new();

        for line in block.lines() {
            if let Some(cap) = line_re.captures(line.trim_end()) {
                let tag = &cap[1];
                let val = cap[2].trim();
                if val.is_empty() {
                    continue;
                }
                match tag {
                    "TI" | "T1" => title = val.to_string(),
                    "AU" | "A1" => authors.push(val.to_string()),
                    "JO" | "JF" | "T2" => {
                        if journal.is_empty() {
                            journal = val.to_string();
                        }
                    }
                    "PB" => publisher = Some(val.to_string()),
                    "PY" | "Y1" => {
                        if let Some(y_str) = val.get(0..4) {
                            if let Ok(y) = y_str.parse::<i32>() {
                                year = Some(y);
                            }
                        }
                    }
                    "DO" => {
                        let d = normalize_doi(val);
                        if !d.is_empty() {
                            doi = Some(d);
                        }
                    }
                    "UR" => url = Some(val.to_string()),
                    "AB" | "N2" => {
                        if !abstract_text.is_empty() {
                            abstract_text.push(' ');
                        }
                        abstract_text.push_str(val);
                    }
                    "KW" => concepts.push(val.to_string()),
                    _ => {}
                }
            }
        }

        if title.is_empty() {
            continue;
        }
        if authors.is_empty() {
            authors.push("Unknown Author".to_string());
        }
        let id = doi
            .as_ref()
            .map(|d| format!("doi:{}", d.to_lowercase()))
            .unwrap_or_else(|| format!("local:{}", Uuid::new_v4()));
        let mut badges = vec!["Local Import".to_string()];
        if doi.is_some() {
            badges.push("DOI Verified".to_string());
        }

        let has_journal = !journal.is_empty();
        articles.push(JournalArticle {
            id,
            title,
            authors,
            journal_name: if !has_journal {
                "Imported RIS Reference".to_string()
            } else {
                journal
            },
            publisher,
            year,
            published_date: None,
            url: url.or_else(|| doi.as_ref().map(|d| format!("https://doi.org/{d}"))),
            pdf_url: None,
            doi: doi.clone(),
            oa_status: AccessStatus::LocalFile,
            oa_source_note: Some(format!("Imported from {filename}")),
            abstract_text: if abstract_text.is_empty() {
                "Imported RIS reference. Add notes or highlight key findings.".to_string()
            } else {
                abstract_text
            },
            full_text_excerpt: None,
            full_text_sections: Vec::new(),
            full_text_source: None,
            citation_count: 0,
            is_peer_reviewed: has_journal || doi.is_some(),
            credibility_score: if doi.is_some() { 82 } else { 70 },
            credibility_badges: badges,
            sources: vec![JournalSource::LocalImport],
            concepts: concepts.into_iter().take(6).collect(),
            auto_highlights: Vec::new(),
            relevance_score: 0,
            matched_question: None,
            local_file_path: Some(file_path.to_string_lossy().to_string()),
        });
    }

    articles
}

#[derive(Debug)]
enum PdfArrayItem {
    Bytes(Vec<u8>),
    Number(f32),
}

#[derive(Debug)]
enum PdfToken {
    Bytes(Vec<u8>),
    Array(Vec<PdfArrayItem>),
    Number(f32),
}

fn is_pdf_delimiter(b: u8) -> bool {
    matches!(
        b,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

fn parse_pdf_literal(data: &[u8], i: &mut usize) -> Vec<u8> {
    // Assumes data[*i] == b'('
    *i += 1;
    let mut depth = 1usize;
    let mut out = Vec::new();

    while *i < data.len() && depth > 0 {
        let b = data[*i];
        *i += 1;
        match b {
            b'\\' if *i < data.len() => {
                let esc = data[*i];
                *i += 1;
                match esc {
                    b'n' => out.push(b'\n'),
                    b'r' => out.push(b'\r'),
                    b't' => out.push(b'\t'),
                    b'b' => {}
                    b'f' => out.push(b' '),
                    b'(' => out.push(b'('),
                    b')' => out.push(b')'),
                    b'\\' => out.push(b'\\'),
                    b'\r' => {
                        if *i < data.len() && data[*i] == b'\n' {
                            *i += 1;
                        }
                    }
                    b'\n' => {}
                    b'0'..=b'7' => {
                        let mut val = (esc - b'0') as u16;
                        for _ in 0..2 {
                            if *i < data.len() && (b'0'..=b'7').contains(&data[*i]) {
                                val = val * 8 + (data[*i] - b'0') as u16;
                                *i += 1;
                            } else {
                                break;
                            }
                        }
                        out.push((val & 0xFF) as u8);
                    }
                    other => out.push(other),
                }
            }
            b'(' => {
                depth += 1;
                out.push(b'(');
            }
            b')' => {
                depth -= 1;
                if depth > 0 {
                    out.push(b')');
                }
            }
            other => out.push(other),
        }
    }

    out
}

fn parse_pdf_hex(data: &[u8], i: &mut usize) -> Vec<u8> {
    // Assumes data[*i] == b'<' and not b"<<"
    *i += 1;
    let mut nibbles = Vec::new();
    while *i < data.len() {
        let b = data[*i];
        *i += 1;
        if b == b'>' {
            break;
        }
        let n = match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        };
        if let Some(v) = n {
            nibbles.push(v);
        }
    }
    if nibbles.len() % 2 == 1 {
        nibbles.push(0);
    }
    let mut out = Vec::with_capacity(nibbles.len() / 2);
    for pair in nibbles.chunks_exact(2) {
        out.push((pair[0] << 4) | pair[1]);
    }
    out
}

fn decode_pdf_string_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }

    // UTF-16BE with BOM
    if bytes.len() >= 2 && bytes[0] == 0xFE && bytes[1] == 0xFF {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        return char::decode_utf16(units)
            .filter_map(Result::ok)
            .filter(|c| !c.is_control() || *c == ' ')
            .collect();
    }

    // UTF-16BE without BOM (common in CID/Type0 hex strings for ASCII text)
    if bytes.len() >= 4
        && bytes.len() % 2 == 0
        && bytes.iter().step_by(2).all(|&b| b == 0)
        && bytes
            .iter()
            .skip(1)
            .step_by(2)
            .all(|&b| (0x20..=0x7E).contains(&b) || b == b'\t')
    {
        return bytes
            .iter()
            .skip(1)
            .step_by(2)
            .map(|&b| if b == b'\t' { ' ' } else { b as char })
            .collect();
    }

    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            0x20..=0x7E => out.push(b as char),
            b'\n' | b'\r' | b'\t' => out.push(' '),
            0x85 => out.push_str("..."),
            0x91 | 0x92 => out.push('\''),
            0x93 | 0x94 => out.push('"'),
            0x95 | 0x96 | 0x97 => out.push('-'),
            0xA0 => out.push(' '),
            0xA1..=0xFF => out.push(char::from(b)),
            _ => {}
        }
    }
    out
}

fn push_newline(out: &mut String) {
    if out.is_empty() || out.ends_with('\n') {
        return;
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out.push('\n');
}

fn push_paragraph_break(out: &mut String) {
    if out.is_empty() {
        return;
    }
    while out.ends_with(' ') {
        out.pop();
    }
    if out.ends_with("\n\n") {
        return;
    }
    if out.ends_with('\n') {
        out.push('\n');
    } else {
        out.push_str("\n\n");
    }
}

fn push_word_space(out: &mut String) {
    if !out.is_empty() && !out.ends_with(|c: char| c.is_whitespace()) {
        out.push(' ');
    }
}

fn parse_pdf_array(data: &[u8], i: &mut usize) -> Vec<PdfArrayItem> {
    // Assumes data[*i] == b'['
    *i += 1;
    let mut items = Vec::new();
    while *i < data.len() {
        let b = data[*i];
        if b.is_ascii_whitespace() {
            *i += 1;
            continue;
        }
        if b == b']' {
            *i += 1;
            break;
        }
        if b == b'(' {
            items.push(PdfArrayItem::Bytes(parse_pdf_literal(data, i)));
        } else if b == b'<' && data.get(*i + 1) != Some(&b'<') {
            items.push(PdfArrayItem::Bytes(parse_pdf_hex(data, i)));
        } else if b == b'%' {
            while *i < data.len() && data[*i] != b'\n' && data[*i] != b'\r' {
                *i += 1;
            }
        } else {
            let start = *i;
            while *i < data.len() && !data[*i].is_ascii_whitespace() && !is_pdf_delimiter(data[*i])
            {
                *i += 1;
            }
            if *i == start {
                *i += 1;
                continue;
            }
            if let Ok(s) = std::str::from_utf8(&data[start..*i]) {
                if let Ok(num) = s.parse::<f32>() {
                    items.push(PdfArrayItem::Number(num));
                }
            }
        }
    }
    items
}

fn extract_stream_text(data: &[u8]) -> String {
    let mut out = String::new();
    let mut operands: Vec<PdfToken> = Vec::with_capacity(16);
    let mut last_tm_y: Option<f32> = None;
    let mut i = 0usize;

    while i < data.len() {
        let b = data[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }

        // PDF comment
        if b == b'%' {
            while i < data.len() && data[i] != b'\n' && data[i] != b'\r' {
                i += 1;
            }
            continue;
        }

        // Literal string
        if b == b'(' {
            operands.push(PdfToken::Bytes(parse_pdf_literal(data, &mut i)));
            continue;
        }

        // Dictionary << >> or hex string <...>
        if b == b'<' {
            if data.get(i + 1) == Some(&b'<') {
                i += 2;
                continue;
            }
            operands.push(PdfToken::Bytes(parse_pdf_hex(data, &mut i)));
            continue;
        }
        if b == b'>' {
            i += 1;
            continue;
        }

        // Array [...]
        if b == b'[' {
            operands.push(PdfToken::Array(parse_pdf_array(data, &mut i)));
            continue;
        }

        // Name /Foo
        if b == b'/' {
            i += 1;
            while i < data.len() && !data[i].is_ascii_whitespace() && !is_pdf_delimiter(data[i]) {
                i += 1;
            }
            continue;
        }

        // Single-char text-showing operators ' and "
        if b == b'\'' || b == b'"' {
            i += 1;
            push_newline(&mut out);
            if let Some(PdfToken::Bytes(bytes)) = operands
                .iter()
                .rev()
                .find(|t| matches!(t, PdfToken::Bytes(_)))
            {
                let decoded = decode_pdf_string_bytes(bytes);
                if !decoded.is_empty() {
                    out.push_str(&decoded);
                }
            }
            operands.clear();
            continue;
        }

        if is_pdf_delimiter(b) {
            i += 1;
            continue;
        }

        // Number or operator word
        let start = i;
        while i < data.len() && !data[i].is_ascii_whitespace() && !is_pdf_delimiter(data[i]) {
            i += 1;
        }
        let Ok(token_str) = std::str::from_utf8(&data[start..i]) else {
            operands.clear();
            continue;
        };

        if let Ok(num) = token_str.parse::<f32>() {
            operands.push(PdfToken::Number(num));
            if operands.len() > 64 {
                operands.drain(0..32);
            }
            continue;
        }

        // Operator dispatch
        match token_str {
            "BT" => {
                last_tm_y = None;
            }
            "ET" => {
                push_newline(&mut out);
                last_tm_y = None;
            }
            "Tj" => {
                if let Some(PdfToken::Bytes(bytes)) = operands.pop() {
                    let decoded = decode_pdf_string_bytes(&bytes);
                    if !decoded.is_empty() {
                        out.push_str(&decoded);
                    }
                }
            }
            "TJ" => {
                if let Some(PdfToken::Array(items)) = operands.pop() {
                    for item in items {
                        match item {
                            PdfArrayItem::Bytes(bytes) => {
                                let decoded = decode_pdf_string_bytes(&bytes);
                                if !decoded.is_empty() {
                                    out.push_str(&decoded);
                                }
                            }
                            PdfArrayItem::Number(kern) => {
                                // Negative displacement in PDF TJ arrays shifts glyphs right (word space)
                                if kern <= -130.0 {
                                    push_word_space(&mut out);
                                }
                            }
                        }
                    }
                }
            }
            "T*" => {
                push_newline(&mut out);
            }
            "Td" | "TD" => {
                let nums: Vec<f32> = operands
                    .iter()
                    .filter_map(|t| match t {
                        PdfToken::Number(n) => Some(*n),
                        _ => None,
                    })
                    .collect();
                if nums.len() >= 2 {
                    let tx = nums[nums.len() - 2];
                    let ty = nums[nums.len() - 1];
                    if ty.abs() > 16.5 {
                        push_paragraph_break(&mut out);
                    } else if ty.abs() > 0.5 {
                        push_newline(&mut out);
                    } else if tx.abs() > 2.5 {
                        push_word_space(&mut out);
                    }
                }
            }
            "Tm" => {
                let nums: Vec<f32> = operands
                    .iter()
                    .filter_map(|t| match t {
                        PdfToken::Number(n) => Some(*n),
                        _ => None,
                    })
                    .collect();
                if nums.len() >= 6 {
                    let y = nums[nums.len() - 1];
                    if let Some(prev_y) = last_tm_y {
                        let dy = (y - prev_y).abs();
                        if dy > 17.5 {
                            push_paragraph_break(&mut out);
                        } else if dy > 1.5 {
                            push_newline(&mut out);
                        } else {
                            push_word_space(&mut out);
                        }
                    }
                    last_tm_y = Some(y);
                }
            }
            _ => {}
        }
        operands.clear();
    }

    out
}

fn contains_subslice(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return false;
    }
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn stream_looks_like_text_content(data: &[u8]) -> bool {
    let has_text_ops = contains_subslice(data, b"Tj")
        || contains_subslice(data, b"TJ")
        || contains_subslice(data, b"BT");
    if !has_text_ops {
        return false;
    }
    // Skip CMap / embedded PostScript font programs
    if !contains_subslice(data, b"BT")
        && (contains_subslice(data, b"begincmap")
            || contains_subslice(data, b"CIDInit")
            || contains_subslice(data, b"eexec"))
    {
        return false;
    }
    true
}

fn is_readable_standard_char(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(
            c,
            '.' | ','
                | ';'
                | ':'
                | '!'
                | '?'
                | '('
                | ')'
                | '['
                | ']'
                | '-'
                | '_'
                | '\''
                | '"'
                | '/'
                | '%'
                | '&'
                | '+'
                | '='
                | '<'
                | '>'
                | '°'
                | '±'
                | '–'
                | '—'
        )
}

fn stream_text_is_readable(text: &str) -> bool {
    let mut non_ws = 0usize;
    let mut alpha = 0usize;
    let mut standard = 0usize;

    for c in text.chars() {
        if c.is_whitespace() {
            continue;
        }
        non_ws += 1;
        if c.is_alphabetic() {
            alpha += 1;
        }
        if is_readable_standard_char(c) {
            standard += 1;
        }
    }

    if non_ws < 4 || alpha == 0 {
        return false;
    }
    if non_ws >= 20 {
        let standard_ratio = standard as f32 / non_ws as f32;
        let alpha_ratio = alpha as f32 / non_ws as f32;
        if standard_ratio < 0.72 || alpha_ratio < 0.30 {
            return false;
        }
    }
    true
}

fn line_looks_like_garbage(line: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_lowercase();
    for noise in [
        "endobj",
        "endstream",
        "/fontdescriptor",
        "begincmap",
        "defineresource",
        "cidinit",
        "currentfile eexec",
    ] {
        if lower.contains(noise) {
            return true;
        }
    }

    let mut non_ws = 0usize;
    let mut alnum = 0usize;
    let mut weird = 0usize;
    for c in trimmed.chars() {
        if c.is_whitespace() {
            continue;
        }
        non_ws += 1;
        if c.is_alphanumeric() {
            alnum += 1;
        } else if !is_readable_standard_char(c) {
            weird += 1;
        }
    }

    if alnum == 0 {
        return true;
    }
    if non_ws >= 6 && (weird as f32 / non_ws as f32) > 0.30 {
        return true;
    }
    false
}

fn clean_pdf_lines(raw: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut prev_blank = true;

    for raw_line in raw.replace("\r\n", "\n").replace('\r', "\n").lines() {
        let normalized = raw_line.split_whitespace().collect::<Vec<_>>().join(" ");
        if normalized.is_empty() {
            if !prev_blank {
                lines.push(String::new());
                prev_blank = true;
            }
            continue;
        }
        if line_looks_like_garbage(&normalized) {
            continue;
        }

        // Rejoin hyphenated word wraps across single line breaks (e.g. "method-\nology" -> "methodology")
        if !prev_blank {
            if let Some(prev) = lines.last_mut() {
                let ends_hyphen = prev.len() >= 3
                    && prev.ends_with('-')
                    && prev
                        .chars()
                        .rev()
                        .nth(1)
                        .map(|c| c.is_ascii_lowercase())
                        .unwrap_or(false);
                let starts_lower = normalized
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_lowercase())
                    .unwrap_or(false);
                if ends_hyphen && starts_lower {
                    prev.pop();
                    prev.push_str(&normalized);
                    continue;
                }
            }
        }

        lines.push(normalized);
        prev_blank = false;
    }

    while lines.last().map(|l| l.is_empty()).unwrap_or(false) {
        lines.pop();
    }

    lines.join("\n")
}

/// Pure-Rust text extraction for Open Access and user-owned PDFs.
/// Scans up to 300 streams, preserves paragraph/line breaks from PDF text positioning
/// operators (`Td`, `TD`, `T*`, `Tm`), filters binary/font noise, and caps output at 60,000 chars.
pub fn extract_readable_text_from_pdf(bytes: &[u8]) -> String {
    let stream_marker = b"stream";
    let end_marker = b"endstream";
    let mut cursor = 0usize;
    let mut inspected = 0usize;
    let mut accumulated = String::new();

    while inspected < MAX_PDF_STREAMS && cursor < bytes.len() {
        let Some(pos) = bytes[cursor..]
            .windows(stream_marker.len())
            .position(|w| w == stream_marker)
        else {
            break;
        };
        let marker_idx = cursor + pos;

        // Avoid false matches like "endstream" or "/Substream"
        if marker_idx > 0 && bytes[marker_idx - 1].is_ascii_alphanumeric() {
            cursor = marker_idx + stream_marker.len();
            continue;
        }

        let mut start = marker_idx + stream_marker.len();
        // Per PDF spec, `stream` must be followed by EOL (\r\n or \n)
        while bytes.get(start) == Some(&b' ') {
            start += 1;
        }
        if bytes.get(start) == Some(&b'\r') && bytes.get(start + 1) == Some(&b'\n') {
            start += 2;
        } else if bytes.get(start) == Some(&b'\n') {
            start += 1;
        } else if bytes.get(start) == Some(&b'\r') {
            start += 1;
        } else {
            cursor = marker_idx + stream_marker.len();
            continue;
        }

        let Some(end_rel) = bytes[start..]
            .windows(end_marker.len())
            .position(|w| w == end_marker)
        else {
            break;
        };
        let end = start + end_rel;
        let raw_slice = &bytes[start..end];
        inspected += 1;

        let mut inflated = Vec::new();
        let decoder = ZlibDecoder::new(raw_slice);
        let stream_bytes: &[u8] = if decoder
            .take(MAX_INFLATED_STREAM_BYTES)
            .read_to_end(&mut inflated)
            .is_ok()
            && !inflated.is_empty()
        {
            &inflated
        } else {
            raw_slice
        };

        if stream_looks_like_text_content(stream_bytes) {
            let extracted = extract_stream_text(stream_bytes);
            if stream_text_is_readable(&extracted) {
                if !accumulated.is_empty() {
                    accumulated.push_str("\n\n");
                }
                accumulated.push_str(&extracted);
                if accumulated.chars().count() >= MAX_PDF_OUTPUT_CHARS + 4000 {
                    break;
                }
            }
        }

        cursor = end + end_marker.len();
    }

    let cleaned = clean_pdf_lines(&accumulated);
    cleaned.chars().take(MAX_PDF_OUTPUT_CHARS).collect()
}

const KNOWN_ACADEMIC_HEADINGS: &[&str] = &[
    // English
    "abstract",
    "summary",
    "introduction",
    "background",
    "background and significance",
    "related work",
    "related works",
    "literature review",
    "theoretical background",
    "theoretical framework",
    "methodology",
    "methods",
    "method",
    "materials and methods",
    "materials & methods",
    "methods and materials",
    "experimental",
    "experimental setup",
    "experimental design",
    "experiments",
    "results",
    "results and discussion",
    "results & discussion",
    "findings",
    "discussion",
    "discussion and conclusions",
    "discussion and conclusion",
    "conclusion",
    "conclusions",
    "concluding remarks",
    "conclusions and future work",
    "future work",
    "limitations",
    "acknowledgments",
    "acknowledgements",
    "references",
    "bibliography",
    "appendix",
    // Indonesian
    "abstrak",
    "pendahuluan",
    "latar belakang",
    "tinjauan pustaka",
    "kajian pustaka",
    "landasan teori",
    "metode penelitian",
    "metode",
    "metodologi",
    "metodologi penelitian",
    "bahan dan metode",
    "hasil dan pembahasan",
    "hasil penelitian",
    "hasil",
    "pembahasan",
    "kesimpulan",
    "simpulan",
    "kesimpulan dan saran",
    "simpulan dan saran",
    "saran",
    "daftar pustaka",
];

fn normalize_heading_case(raw: &str) -> String {
    let trimmed = raw
        .trim()
        .trim_end_matches([':', '.', '-', '–', '—'])
        .trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let has_lower = trimmed.chars().any(|c| c.is_lowercase());
    let has_upper = trimmed.chars().any(|c| c.is_uppercase());
    if has_upper && !has_lower {
        let minor = ["and", "or", "of", "the", "in", "for", "to", "dan", "di", "ke", "dari"];
        let words: Vec<String> = trimmed
            .split_whitespace()
            .enumerate()
            .map(|(idx, word)| {
                let lower = word.to_lowercase();
                if idx > 0 && minor.contains(&lower.as_str()) {
                    lower
                } else {
                    let mut chars = lower.chars();
                    match chars.next() {
                        Some(first) => {
                            let mut s = first.to_uppercase().to_string();
                            s.push_str(chars.as_str());
                            s
                        }
                        None => String::new(),
                    }
                }
            })
            .collect();
        words.join(" ")
    } else {
        trimmed.to_string()
    }
}

fn strip_heading_prefix(line: &str) -> (&str, &str) {
    static PREFIX_RE: OnceLock<Regex> = OnceLock::new();
    let re = PREFIX_RE.get_or_init(|| {
        Regex::new(
            r"^(?P<prefix>(?:(?i:BAB|CHAPTER|SECTION)\s+[IVXLCDM0-9]+[\s.:–-]*|(?:[0-9]+(?:\.[0-9]+)*\.?|[IVXLCDM]+\.|[A-Z]\.)\s+))(?P<rest>.+)$",
        )
        .unwrap()
    });
    if let Some(cap) = re.captures(line) {
        let prefix = cap.name("prefix").map(|m| m.as_str()).unwrap_or("");
        let rest = cap.name("rest").map(|m| m.as_str()).unwrap_or(line);
        (prefix.trim(), rest.trim())
    } else {
        ("", line)
    }
}

fn is_known_heading(candidate: &str) -> bool {
    let normalized: String = candidate
        .trim()
        .trim_end_matches([':', '.', '-', '–', '—'])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    KNOWN_ACADEMIC_HEADINGS.contains(&normalized.as_str())
}

fn detect_section_heading(line: &str) -> Option<(String, Option<String>)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Markdown heading (# Heading, ## Heading, ### Heading)
    if trimmed.starts_with('#') {
        let hashes = trimmed.chars().take_while(|&c| c == '#').count();
        if (1..=4).contains(&hashes) {
            let rest = trimmed[hashes..].trim();
            if rest.len() >= 2 && rest.len() <= 110 && rest.chars().any(|c| c.is_alphabetic()) {
                return Some((normalize_heading_case(rest), None));
            }
        }
    }

    let (prefix, rest) = strip_heading_prefix(trimmed);

    // 1. Standalone heading line matching a known academic heading
    if rest.len() <= 80 && is_known_heading(rest) {
        let label = if prefix.is_empty() {
            normalize_heading_case(rest)
        } else {
            format!("{} {}", prefix, normalize_heading_case(rest))
        };
        return Some((label, None));
    }

    // 2. Inline heading followed by ":" or "—" or ". " (e.g. "Abstract: We study..." or "1. Introduction. Recent...")
    for &heading in KNOWN_ACADEMIC_HEADINGS {
        let rest_lower = rest.to_lowercase();
        if !rest_lower.starts_with(heading) {
            continue;
        }
        let byte_len = heading.len();
        if rest.len() <= byte_len || !rest.is_char_boundary(byte_len) {
            continue;
        }
        let after = &rest[byte_len..];
        let remainder = if let Some(r) = after.strip_prefix(':') {
            Some(r.trim())
        } else if let Some(r) = after.strip_prefix(" — ") {
            Some(r.trim())
        } else if let Some(r) = after.strip_prefix(" - ") {
            Some(r.trim())
        } else if let Some(r) = after.strip_prefix(". ") {
            let r_trim = r.trim();
            if r_trim
                .chars()
                .next()
                .map(|c| c.is_uppercase() || c.is_ascii_digit())
                .unwrap_or(false)
            {
                Some(r_trim)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(rem) = remainder {
            let heading_slice = &rest[..byte_len];
            let label = if prefix.is_empty() {
                normalize_heading_case(heading_slice)
            } else {
                format!("{} {}", prefix, normalize_heading_case(heading_slice))
            };
            let rem_opt = if rem.is_empty() {
                None
            } else {
                Some(rem.to_string())
            };
            return Some((label, rem_opt));
        }
    }

    None
}

fn clean_section_body(lines: &[String]) -> String {
    let mut out = Vec::new();
    let mut prev_blank = true;
    for line in lines {
        let t = line.trim();
        if t.is_empty() {
            if !prev_blank {
                out.push(String::new());
                prev_blank = true;
            }
        } else {
            out.push(t.to_string());
            prev_blank = false;
        }
    }
    while out.last().map(|l| l.is_empty()).unwrap_or(false) {
        out.pop();
    }
    out.join("\n")
}

/// Splits extracted academic paper plain text into clean `FullTextSection` chunks
/// by detecting common English and Indonesian scholarly section headings.
pub fn split_text_into_sections(plain_text: &str) -> Vec<FullTextSection> {
    let normalized = plain_text.replace("\r\n", "\n").replace('\r', "\n");
    if normalized.trim().is_empty() {
        return Vec::new();
    }

    let mut sections: Vec<FullTextSection> = Vec::new();
    let mut current_heading: Option<String> = None;
    let mut current_lines: Vec<String> = Vec::new();

    for line in normalized.lines() {
        if let Some((heading, inline_remainder)) = detect_section_heading(line) {
            let prev_body = clean_section_body(&current_lines);
            if !prev_body.is_empty() {
                let prev_heading = current_heading
                    .take()
                    .unwrap_or_else(|| "Overview".to_string());
                sections.push(FullTextSection {
                    heading: prev_heading,
                    body: prev_body,
                });
            }
            current_heading = Some(heading);
            current_lines.clear();
            if let Some(rem) = inline_remainder {
                current_lines.push(rem);
            }
        } else {
            current_lines.push(line.to_string());
        }
    }

    let tail_body = clean_section_body(&current_lines);
    if !tail_body.is_empty() {
        let heading = current_heading.unwrap_or_else(|| {
            if sections.is_empty() {
                "Full Text".to_string()
            } else {
                "Additional Content".to_string()
            }
        });
        sections.push(FullTextSection {
            heading,
            body: tail_body,
        });
    }

    // If a tiny preamble ("Overview") precedes real detected sections, keep it only if substantial
    if sections.len() > 1
        && sections[0].heading == "Overview"
        && sections[0].body.chars().count() < 40
    {
        sections.remove(0);
    }

    if sections.is_empty() {
        let fallback_body = normalized.trim().to_string();
        if !fallback_body.is_empty() {
            sections.push(FullTextSection {
                heading: "Full Text".to_string(),
                body: fallback_body,
            });
        }
    }

    sections
}

pub fn import_local_reference_files(paths: &[PathBuf]) -> ImportResult {
    let mut imported_articles = Vec::new();
    let mut warnings = Vec::new();
    let doi_re = Regex::new(r"\b(10\.\d{4,9}/[-._;()/:A-Za-z0-9]+)\b").unwrap();

    for path in paths {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_lowercase();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Imported Document");
        let filename = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file");

        match ext.as_str() {
            "bib" => match fs::read_to_string(path) {
                Ok(content) => {
                    let parsed = parse_bibtex_entries(&content, path);
                    if parsed.is_empty() {
                        warnings.push(format!("No BibTeX entries found in {filename}."));
                    }
                    imported_articles.extend(parsed);
                }
                Err(e) => warnings.push(format!("Failed to read {filename}: {e}")),
            },
            "ris" => match fs::read_to_string(path) {
                Ok(content) => {
                    let parsed = parse_ris_entries(&content, path);
                    if parsed.is_empty() {
                        warnings.push(format!("No RIS entries found in {filename}."));
                    }
                    imported_articles.extend(parsed);
                }
                Err(e) => warnings.push(format!("Failed to read {filename}: {e}")),
            },
            "pdf" => match fs::read(path) {
                Ok(bytes) => {
                    let extracted = extract_readable_text_from_pdf(&bytes);
                    let sections = split_text_into_sections(&extracted);
                    let doi = doi_re.captures(&extracted).map(|c| {
                        c[1].trim_end_matches(['.', ',', ';', ')']).to_string()
                    });
                    let id = doi
                        .as_ref()
                        .map(|d| format!("doi:{}", d.to_lowercase()))
                        .unwrap_or_else(|| format!("local:{}", Uuid::new_v4()));
                    let path_str = path.to_string_lossy().to_string();
                    let file_url = format!("file:///{}", path_str.replace('\\', "/"));

                    let mut badges = vec!["Local Subscribed PDF".to_string()];
                    if doi.is_some() {
                        badges.push("DOI Detected".to_string());
                    }

                    let abstract_from_section = sections
                        .iter()
                        .find(|s| {
                            let h = s.heading.to_lowercase();
                            h.contains("abstract") || h.contains("abstrak")
                        })
                        .map(|s| s.body.chars().take(2400).collect::<String>())
                        .filter(|s| s.len() >= 60);

                    let abstract_text = if let Some(abs) = abstract_from_section {
                        abs
                    } else if extracted.len() > 60 {
                        extracted.chars().take(2400).collect()
                    } else {
                        "PDF imported locally. Text layer was limited or scanned; you can open the PDF natively, bookmark it, organize it into projects, and add manual notes.".to_string()
                    };

                    let full_text_source = if !sections.is_empty() {
                        Some(format!("Local PDF ({filename})"))
                    } else {
                        None
                    };

                    imported_articles.push(JournalArticle {
                        id,
                        title: stem.replace(['_', '-'], " "),
                        authors: vec!["Local PDF Author".to_string()],
                        journal_name: "Imported Local PDF (Subscribed / Personal Copy)".to_string(),
                        publisher: None,
                        year: None,
                        published_date: None,
                        doi: doi.clone(),
                        url: Some(file_url.clone()),
                        pdf_url: Some(file_url),
                        oa_status: AccessStatus::LocalFile,
                        oa_source_note: Some(format!("Local PDF imported ({filename})")),
                        abstract_text,
                        full_text_excerpt: if extracted.is_empty() {
                            None
                        } else {
                            Some(extracted)
                        },
                        full_text_sections: sections,
                        full_text_source,
                        citation_count: 0,
                        is_peer_reviewed: true,
                        credibility_score: if doi.is_some() { 85 } else { 75 },
                        credibility_badges: badges,
                        sources: vec![JournalSource::LocalImport],
                        concepts: Vec::new(),
                        auto_highlights: Vec::new(),
                        relevance_score: 0,
                        matched_question: None,
                        local_file_path: Some(path_str),
                    });
                }
                Err(e) => warnings.push(format!("Failed to read PDF {filename}: {e}")),
            },
            "txt" | "md" => match fs::read_to_string(path) {
                Ok(content) => {
                    let trimmed = content.trim();
                    let capped: String = trimmed.chars().take(MAX_PDF_OUTPUT_CHARS).collect();
                    let sections = split_text_into_sections(&capped);
                    let first_line = trimmed
                        .lines()
                        .next()
                        .map(|l| l.trim_start_matches('#').trim())
                        .filter(|l| !l.is_empty())
                        .unwrap_or(stem);
                    let full_text_source = if !sections.is_empty() {
                        Some(format!("Local Document ({filename})"))
                    } else {
                        None
                    };
                    imported_articles.push(JournalArticle {
                        id: format!("local:{}", Uuid::new_v4()),
                        title: first_line.chars().take(180).collect(),
                        authors: vec!["Local Document".to_string()],
                        journal_name: "Imported Research Document".to_string(),
                        publisher: None,
                        year: None,
                        published_date: None,
                        doi: None,
                        url: None,
                        pdf_url: None,
                        oa_status: AccessStatus::LocalFile,
                        oa_source_note: Some(format!("Local document imported ({filename})")),
                        abstract_text: trimmed.chars().take(2600).collect(),
                        full_text_excerpt: Some(capped),
                        full_text_sections: sections,
                        full_text_source,
                        citation_count: 0,
                        is_peer_reviewed: false,
                        credibility_score: 65,
                        credibility_badges: vec!["Local Import".to_string()],
                        sources: vec![JournalSource::LocalImport],
                        concepts: Vec::new(),
                        auto_highlights: Vec::new(),
                        relevance_score: 0,
                        matched_question: None,
                        local_file_path: Some(path.to_string_lossy().to_string()),
                    });
                }
                Err(e) => warnings.push(format!("Failed to read {filename}: {e}")),
            },
            _ => warnings.push(format!("Unsupported file type: {filename}")),
        }
    }

    ImportResult {
        imported_articles,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::write::ZlibEncoder;
    use flate2::Compression;
    use std::io::Write;

    #[test]
    fn extracts_pdf_streams_with_positioning_and_kerning() {
        let content = b"BT\n/F1 12 Tf\n72 720 Td\n(Abstract) Tj\n0 -22 Td\n[(Deep) -180 (learning) -180 (improves) -180 (diagnostics.)] TJ\n0 -24 Td\n(1. Introduction) Tj\n0 -14 Td\n(Clinical workflows rely on accurate evidence.) Tj\nT*\n(This study evaluates open datasets.) Tj\nET";
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(content).unwrap();
        let compressed = encoder.finish().unwrap();

        let mut pdf = Vec::new();
        pdf.extend_from_slice(b"%PDF-1.4\n1 0 obj\n<< /Filter /FlateDecode >>\nstream\n");
        pdf.extend_from_slice(&compressed);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");

        let extracted = extract_readable_text_from_pdf(&pdf);
        assert!(extracted.contains("Abstract"));
        assert!(extracted.contains("Deep learning improves diagnostics."));
        assert!(extracted.contains("1. Introduction"));
        assert!(extracted.contains("Clinical workflows rely on accurate evidence."));
        assert!(extracted.contains("This study evaluates open datasets."));

        let sections = split_text_into_sections(&extracted);
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].heading, "Abstract");
        assert!(sections[0].body.contains("Deep learning improves diagnostics."));
        assert_eq!(sections[1].heading, "1. Introduction");
        assert!(sections[1].body.contains("Clinical workflows"));
    }

    #[test]
    fn splits_english_and_indonesian_headings_cleanly() {
        let sample = "\
Abstrak: Penelitian ini mengkaji efektivitas pembelajaran mesin.

BAB I PENDAHULUAN
Perkembangan kecerdasan buatan sangat pesat di bidang kesehatan.

Tinjauan Pustaka
Berbagai studi sebelumnya menunjukkan peningkatan akurasi.

Metode Penelitian
Data dikumpulkan dari 500 responden rumah sakit.

Hasil dan Pembahasan
Model mencapai akurasi sebesar 94.2% pada data uji.

Kesimpulan
Pendekatan ini layak diterapkan secara klinis.
";
        let sections = split_text_into_sections(sample);
        let headings: Vec<&str> = sections.iter().map(|s| s.heading.as_str()).collect();
        assert_eq!(
            headings,
            vec![
                "Abstrak",
                "BAB I Pendahuluan",
                "Tinjauan Pustaka",
                "Metode Penelitian",
                "Hasil dan Pembahasan",
                "Kesimpulan",
            ]
        );
        assert!(sections[0].body.contains("efektivitas"));
        assert!(sections[4].body.contains("94.2%"));
    }
}
