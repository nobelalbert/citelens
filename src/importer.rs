use crate::access::normalize_doi;
use crate::models::{AccessStatus, ImportResult, JournalArticle, JournalSource};
use flate2::read::ZlibDecoder;
use regex::Regex;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use uuid::Uuid;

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

fn unescape_pdf_literal(s: &str) -> String {
    s.replace("\\n", " ")
        .replace("\\r", " ")
        .replace("\\t", " ")
        .replace("\\(", "(")
        .replace("\\)", ")")
        .replace("\\\\", "\\")
}

fn extract_pdf_operators(content: &str, out: &mut Vec<String>) {
    let tj_re = Regex::new(r"\(([^()\\]*(?:\\.[^()\\]*)*)\)\s*Tj").unwrap();
    for cap in tj_re.captures_iter(content) {
        let s = unescape_pdf_literal(&cap[1]);
        if !s.trim().is_empty() {
            out.push(s);
        }
    }

    let array_re = Regex::new(r"(?s)\[(.*?)\]\s*TJ").unwrap();
    let str_re = Regex::new(r"\(([^()\\]*(?:\\.[^()\\]*)*)\)").unwrap();
    for cap in array_re.captures_iter(content) {
        let mut combined = String::new();
        for scap in str_re.captures_iter(&cap[1]) {
            combined.push_str(&unescape_pdf_literal(&scap[1]));
        }
        if !combined.trim().is_empty() {
            out.push(combined);
        }
    }
}

/// Pure-Rust lightweight text extraction for user-owned subscribed PDFs.
pub fn extract_readable_text_from_pdf(bytes: &[u8]) -> String {
    let mut chunks = Vec::new();
    let stream_marker = b"stream";
    let end_marker = b"endstream";
    let mut cursor = 0usize;
    let mut inspected = 0usize;

    while inspected < 90 && cursor < bytes.len() {
        let Some(pos) = bytes[cursor..]
            .windows(stream_marker.len())
            .position(|w| w == stream_marker)
        else {
            break;
        };
        let mut start = cursor + pos + stream_marker.len();
        if bytes.get(start) == Some(&b'\r') {
            start += 1;
        }
        if bytes.get(start) == Some(&b'\n') {
            start += 1;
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

        let mut decoder = ZlibDecoder::new(raw_slice);
        let mut inflated = Vec::new();
        if decoder.read_to_end(&mut inflated).is_ok() && !inflated.is_empty() {
            let text = String::from_utf8_lossy(&inflated);
            extract_pdf_operators(&text, &mut chunks);
        } else {
            let text = String::from_utf8_lossy(raw_slice);
            extract_pdf_operators(&text, &mut chunks);
        }

        cursor = end + end_marker.len();
    }

    let joined = chunks.join(" ");
    let printable: String = joined
        .chars()
        .map(|c| if c.is_ascii_graphic() || c == ' ' { c } else { ' ' })
        .collect();
    let compact = printable.split_whitespace().collect::<Vec<_>>().join(" ");
    compact.chars().take(8000).collect()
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
                        abstract_text: if extracted.len() > 60 {
                            extracted.chars().take(2400).collect()
                        } else {
                            "PDF imported locally. Text layer was limited or scanned; you can open the PDF natively, bookmark it, organize it into projects, and add manual notes.".to_string()
                        },
                        full_text_excerpt: if extracted.is_empty() {
                            None
                        } else {
                            Some(extracted)
                        },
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
                    let first_line = trimmed
                        .lines()
                        .next()
                        .map(|l| l.trim_start_matches('#').trim())
                        .filter(|l| !l.is_empty())
                        .unwrap_or(stem);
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
                        full_text_excerpt: Some(trimmed.chars().take(8000).collect()),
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
