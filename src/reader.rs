use crate::access::resolve_legitimate_journal_access;
use crate::importer::{extract_readable_text_from_pdf, split_text_into_sections};
use crate::models::{
    AccessSettings, AccessStatus, FullTextFetchResult, FullTextSection, JournalArticle,
    UnpaywallResolution,
};
use regex::Regex;
use reqwest::blocking::Client;
use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Duration;

const HTTP_TIMEOUT_SECS: u64 = 15;
const MAX_PDF_BYTES: usize = 15 * 1024 * 1024;
const MAX_HTML_BYTES: usize = 2 * 1024 * 1024;
const MAX_XML_BYTES: usize = 8 * 1024 * 1024;
const MAX_FULL_TEXT_CHARS: usize = 60_000;
const MIN_HTML_BODY_CHARS: usize = 600;
const MIN_PDF_TEXT_CHARS: usize = 350;

fn build_http_client() -> Result<Client, String> {
    Client::builder()
        .timeout(Duration::from_secs(HTTP_TIMEOUT_SECS))
        .user_agent("CiteLensDesktop/1.0 (https://citelens.local)")
        .build()
        .map_err(|e| format!("HTTP client error: {e}"))
}

fn read_response_capped(
    resp: reqwest::blocking::Response,
    max_bytes: usize,
    reject_if_truncated: bool,
) -> Result<Vec<u8>, String> {
    if let Some(len) = resp.content_length() {
        if reject_if_truncated && (len as usize) > max_bytes {
            return Err(format!("Response size ({len} bytes) exceeds limit"));
        }
    }
    let mut buf = Vec::new();
    resp.take((max_bytes as u64) + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Failed reading response body: {e}"))?;
    if buf.len() > max_bytes {
        if reject_if_truncated {
            return Err("Response exceeded maximum allowed size".to_string());
        }
        buf.truncate(max_bytes);
    }
    Ok(buf)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn join_sections_plain_text(sections: &[FullTextSection]) -> String {
    let joined = sections
        .iter()
        .map(|s| format!("{}\n{}", s.heading, s.body))
        .collect::<Vec<_>>()
        .join("\n\n");
    truncate_chars(&joined, MAX_FULL_TEXT_CHARS)
}

fn extract_pmcid(article: &JournalArticle) -> Option<String> {
    static PMC_RE: OnceLock<Regex> = OnceLock::new();
    let re = PMC_RE.get_or_init(|| Regex::new(r"(?i)\b(PMC\d+)\b").unwrap());

    for candidate in [
        article.url.as_deref(),
        article.pdf_url.as_deref(),
        Some(article.id.as_str()),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(cap) = re.captures(candidate) {
            return Some(cap[1].to_uppercase());
        }
    }
    None
}

fn extract_arxiv_id_from_str(candidate: &str) -> Option<String> {
    static ARXIV_RE: OnceLock<Regex> = OnceLock::new();
    let re = ARXIV_RE.get_or_init(|| {
        Regex::new(r"(?i)arxiv\.org/(?:abs|pdf|html)/([0-9]{4}\.[0-9]{4,5}(?:v\d+)?|[a-z-]+/[0-9]{7}(?:v\d+)?)")
            .unwrap()
    });
    re.captures(candidate)
        .map(|cap| cap[1].trim_end_matches(".pdf").to_string())
}

fn extract_arxiv_id(article: &JournalArticle) -> Option<String> {
    for candidate in [article.url.as_deref(), article.pdf_url.as_deref()]
        .into_iter()
        .flatten()
    {
        if let Some(id) = extract_arxiv_id_from_str(candidate) {
            return Some(id);
        }
    }
    None
}

fn decode_html_entities(input: &str) -> String {
    let mut out = input
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&nbsp;", " ")
        .replace("&#160;", " ")
        .replace("&ndash;", "–")
        .replace("&mdash;", "—")
        .replace("&lsquo;", "'")
        .replace("&rsquo;", "'")
        .replace("&ldquo;", "\"")
        .replace("&rdquo;", "\"")
        .replace("&hellip;", "...")
        .replace("&minus;", "-")
        .replace("&times;", "×")
        .replace("&plusmn;", "±")
        .replace("&deg;", "°")
        .replace("&le;", "<=")
        .replace("&ge;", ">=")
        .replace("&copy;", "©");

    static NUM_ENTITY_RE: OnceLock<Regex> = OnceLock::new();
    let num_re = NUM_ENTITY_RE
        .get_or_init(|| Regex::new(r"&#(?:x([0-9A-Fa-f]{1,6})|([0-9]{1,7}));").unwrap());

    if out.contains("&#") {
        out = num_re
            .replace_all(&out, |caps: &regex::Captures| {
                let code = if let Some(hex) = caps.get(1) {
                    u32::from_str_radix(hex.as_str(), 16).ok()
                } else if let Some(dec) = caps.get(2) {
                    dec.as_str().parse::<u32>().ok()
                } else {
                    None
                };
                code.and_then(char::from_u32)
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| " ".to_string())
            })
            .into_owned();
    }

    out
}

fn clean_markup_text(raw: &str) -> String {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
    let no_tags = tag_re.replace_all(raw, " ");
    let decoded = decode_html_entities(&no_tags);
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn strip_xml_blocks(xml: &str) -> String {
    static NOISE_RES: OnceLock<Vec<Regex>> = OnceLock::new();
    let res = NOISE_RES.get_or_init(|| {
        [
            "tex-math",
            "mml:math",
            "table-wrap",
            "ref-list",
            "fn-group",
        ]
        .iter()
        .map(|tag| {
            let escaped = regex::escape(tag);
            Regex::new(&format!(r"(?is)<{escaped}\b[^>]*>.*?</{escaped}\s*>")).unwrap()
        })
        .collect()
    });
    let mut cleaned = xml.to_string();
    for re in res {
        cleaned = re.replace_all(&cleaned, " ").into_owned();
    }
    cleaned
}

fn parse_jats_xml_to_sections(xml: &str) -> Vec<FullTextSection> {
    let cleaned_xml = strip_xml_blocks(xml);

    let mut sections: Vec<FullTextSection> = Vec::new();

    // 1. Extract <abstract> if present
    static ABSTRACT_RE: OnceLock<Regex> = OnceLock::new();
    static P_RE: OnceLock<Regex> = OnceLock::new();
    let abstract_re =
        ABSTRACT_RE.get_or_init(|| Regex::new(r"(?is)<abstract\b[^>]*>(.*?)</abstract>").unwrap());
    let p_re = P_RE.get_or_init(|| Regex::new(r"(?is)<p\b[^>]*>(.*?)</p>").unwrap());

    if let Some(cap) = abstract_re.captures(&cleaned_xml) {
        let abs_inner = &cap[1];
        let mut abs_paras = Vec::new();
        for pcap in p_re.captures_iter(abs_inner) {
            let txt = clean_markup_text(&pcap[1]);
            if !txt.is_empty() {
                abs_paras.push(txt);
            }
        }
        let abs_body = if abs_paras.is_empty() {
            clean_markup_text(abs_inner)
        } else {
            abs_paras.join("\n\n")
        };
        if !abs_body.is_empty() {
            sections.push(FullTextSection {
                heading: "Abstract".to_string(),
                body: abs_body,
            });
        }
    }

    // 2. Extract <body> sections in document order (handling nested <sec>)
    static BODY_RE: OnceLock<Regex> = OnceLock::new();
    static TOKEN_RE: OnceLock<Regex> = OnceLock::new();
    let body_re = BODY_RE.get_or_init(|| Regex::new(r"(?is)<body\b[^>]*>(.*?)</body>").unwrap());
    let token_re = TOKEN_RE.get_or_init(|| {
        Regex::new(
            r"(?is)<(sec)\b[^>]*>|(</sec>)|<title\b[^>]*>(.*?)</title>|<p\b[^>]*>(.*?)</p>",
        )
        .unwrap()
    });

    let body_slice = body_re
        .captures(&cleaned_xml)
        .map(|c| c[1].to_string())
        .unwrap_or_else(|| cleaned_xml.to_string());

    struct RawSec {
        parent_idx: Option<usize>,
        heading: String,
        paragraphs: Vec<String>,
    }

    let mut raw_secs: Vec<RawSec> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    let mut loose_paras: Vec<String> = Vec::new();

    for cap in token_re.captures_iter(&body_slice) {
        if cap.get(1).is_some() {
            let parent_idx = stack.last().copied();
            let idx = raw_secs.len();
            raw_secs.push(RawSec {
                parent_idx,
                heading: String::new(),
                paragraphs: Vec::new(),
            });
            stack.push(idx);
        } else if cap.get(2).is_some() {
            stack.pop();
        } else if let Some(title_m) = cap.get(3) {
            if let Some(&idx) = stack.last() {
                if raw_secs[idx].heading.is_empty() {
                    raw_secs[idx].heading = clean_markup_text(title_m.as_str());
                }
            }
        } else if let Some(p_m) = cap.get(4) {
            let txt = clean_markup_text(p_m.as_str());
            if txt.len() >= 15 {
                if let Some(&idx) = stack.last() {
                    raw_secs[idx].paragraphs.push(txt);
                } else {
                    loose_paras.push(txt);
                }
            }
        }
    }

    if !loose_paras.is_empty() {
        sections.push(FullTextSection {
            heading: "Article Body".to_string(),
            body: loose_paras.join("\n\n"),
        });
    }

    let mut total_chars: usize = sections.iter().map(|s| s.body.chars().count()).sum();

    for sec in &raw_secs {
        if sec.paragraphs.is_empty() {
            continue;
        }
        let parent_title = sec
            .parent_idx
            .and_then(|pidx| raw_secs.get(pidx))
            .filter(|p| p.paragraphs.is_empty() && !p.heading.is_empty())
            .map(|p| p.heading.as_str());

        let heading = match (parent_title, sec.heading.is_empty()) {
            (Some(pt), false) if !sec.heading.starts_with(pt) => {
                format!("{pt} — {}", sec.heading)
            }
            (Some(pt), true) => pt.to_string(),
            (None, false) => sec.heading.clone(),
            _ => "Section".to_string(),
        };

        let body = sec.paragraphs.join("\n\n");
        let remaining = MAX_FULL_TEXT_CHARS.saturating_sub(total_chars);
        if remaining < 50 {
            break;
        }
        let clipped_body = truncate_chars(&body, remaining);
        total_chars += clipped_body.chars().count();
        sections.push(FullTextSection {
            heading,
            body: clipped_body,
        });
    }

    sections
}

fn fetch_europe_pmc_full_text_by_pmcid(
    article: &JournalArticle,
    client: &Client,
    pmcid: &str,
) -> Option<FullTextFetchResult> {
    let url = format!("https://www.ebi.ac.uk/europepmc/webservices/rest/{pmcid}/fullTextXML");
    let resp = client.get(&url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let bytes = read_response_capped(resp, MAX_XML_BYTES, false).ok()?;
    let xml = String::from_utf8_lossy(&bytes);
    if !xml.contains("<article") && !xml.contains("<body") && !xml.contains("<sec") {
        return None;
    }

    let sections = parse_jats_xml_to_sections(&xml);
    let body_chars: usize = sections.iter().map(|s| s.body.chars().count()).sum();
    if sections.is_empty() || body_chars < 300 {
        return None;
    }

    let plain_text = join_sections_plain_text(&sections);
    Some(FullTextFetchResult {
        journal_id: article.id.clone(),
        sections,
        plain_text,
        source_label: format!("Europe PMC Open Access XML ({pmcid})"),
        success: true,
        note: format!("Loaded legal Open Access full text via Europe PMC ({pmcid})."),
    })
}

fn fetch_europe_pmc_full_text(
    article: &JournalArticle,
    client: &Client,
) -> Option<FullTextFetchResult> {
    let pmcid = extract_pmcid(article)?;
    fetch_europe_pmc_full_text_by_pmcid(article, client, &pmcid)
}

fn bytes_have_pdf_signature(bytes: &[u8]) -> bool {
    let prefix_len = bytes.len().min(1024);
    bytes[..prefix_len].windows(4).any(|w| w == b"%PDF")
}

fn try_fetch_oa_pdf(
    article: &JournalArticle,
    client: &Client,
    pdf_url: &str,
    source_label: &str,
) -> Option<FullTextFetchResult> {
    if !pdf_url.starts_with("http://") && !pdf_url.starts_with("https://") {
        return None;
    }
    let resp = client.get(pdf_url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();

    if content_type.contains("text/html") {
        return None;
    }

    let bytes = read_response_capped(resp, MAX_PDF_BYTES, true).ok()?;
    if !bytes_have_pdf_signature(&bytes) && !content_type.contains("application/pdf") {
        return None;
    }

    let extracted = extract_readable_text_from_pdf(&bytes);
    if extracted.chars().count() < MIN_PDF_TEXT_CHARS {
        return None;
    }

    let sections = split_text_into_sections(&extracted);
    if sections.is_empty() {
        return None;
    }

    Some(FullTextFetchResult {
        journal_id: article.id.clone(),
        sections,
        plain_text: extracted,
        source_label: source_label.to_string(),
        success: true,
        note: format!("Extracted legal Open Access PDF full text from {pdf_url}"),
    })
}

fn is_boilerplate_html_heading(heading: &str) -> bool {
    let lower = heading.trim().to_lowercase();
    if lower.len() < 2 || lower.len() > 140 {
        return true;
    }
    const BLOCKED: &[&str] = &[
        "navigation",
        "menu",
        "search",
        "sign in",
        "log in",
        "login",
        "register",
        "subscribe",
        "cookie",
        "cookies",
        "privacy",
        "share",
        "share this article",
        "download",
        "metrics",
        "article metrics",
        "related articles",
        "recommended articles",
        "similar articles",
        "advertisement",
        "about this journal",
        "actions",
        "sections",
        "table of contents",
        "follow us",
        "access options",
    ];
    BLOCKED.iter().any(|b| lower == *b || lower.starts_with(&format!("{b}:")))
}

fn is_boilerplate_html_paragraph(text: &str) -> bool {
    let lower = text.to_lowercase();
    const NOISE_PHRASES: &[&str] = &[
        "we use cookies",
        "this website uses cookies",
        "accept all cookies",
        "cookie preferences",
        "privacy policy",
        "all rights reserved",
        "javascript is disabled",
        "please enable javascript",
        "browser does not support",
        "skip to main content",
    ];
    NOISE_PHRASES.iter().any(|p| lower.contains(p))
}

fn looks_like_paywall_or_challenge(text: &str, total_chars: usize) -> bool {
    let lower = text.to_lowercase();
    const HARD_CHALLENGE_CUES: &[&str] = &[
        "verify you are human",
        "enable javascript and cookies to continue",
        "checking your browser before accessing",
        "just a moment...",
        "cloudflare ray id",
        "captcha",
        "access denied",
    ];
    if HARD_CHALLENGE_CUES.iter().any(|c| lower.contains(c)) && total_chars < 3500 {
        return true;
    }

    const PAYWALL_CUES: &[&str] = &[
        "purchase pdf",
        "buy this article",
        "purchase access",
        "rent or buy",
        "subscribe to read",
        "subscribe to view",
        "sign in to access",
        "sign in to view full text",
        "log in to view full text",
        "access through your institution",
        "institutional login",
        "get full access to this article",
        "this content is only available via",
    ];
    if total_chars < 1800 && PAYWALL_CUES.iter().any(|c| lower.contains(c)) {
        return true;
    }
    false
}

fn parse_oa_html_to_sections(html: &str) -> Option<(Vec<FullTextSection>, String)> {
    // Reject obvious bot-challenge / interstitial pages immediately
    let lower_head: String = html.chars().take(4000).collect::<String>().to_lowercase();
    if lower_head.contains("<title>just a moment")
        || lower_head.contains("cf-browser-verification")
        || lower_head.contains("verify you are human")
    {
        return None;
    }

    static COMMENT_RE: OnceLock<Regex> = OnceLock::new();
    static STRIP_BLOCK_RES: OnceLock<Vec<Regex>> = OnceLock::new();
    static ARTICLE_RE: OnceLock<Regex> = OnceLock::new();
    static MAIN_RE: OnceLock<Regex> = OnceLock::new();
    static BODY_RE: OnceLock<Regex> = OnceLock::new();
    static CONTENT_TOKEN_RE: OnceLock<Regex> = OnceLock::new();

    let comment_re = COMMENT_RE.get_or_init(|| Regex::new(r"(?s)<!--.*?-->").unwrap());
    let strip_block_res = STRIP_BLOCK_RES.get_or_init(|| {
        [
            "script",
            "style",
            "noscript",
            "svg",
            "nav",
            "header",
            "footer",
            "aside",
            "form",
        ]
        .iter()
        .map(|tag| Regex::new(&format!(r"(?is)<{tag}\b[^>]*>.*?</{tag}\s*>")).unwrap())
        .collect()
    });
    let article_re =
        ARTICLE_RE.get_or_init(|| Regex::new(r"(?is)<article\b[^>]*>(.*?)</article>").unwrap());
    let main_re = MAIN_RE.get_or_init(|| Regex::new(r"(?is)<main\b[^>]*>(.*?)</main>").unwrap());
    let body_re = BODY_RE.get_or_init(|| Regex::new(r"(?is)<body\b[^>]*>(.*?)</body>").unwrap());
    let content_token_re = CONTENT_TOKEN_RE.get_or_init(|| {
        Regex::new(
            r"(?is)<(h1)\b[^>]*>(.*?)</h1\s*>|<(h2)\b[^>]*>(.*?)</h2\s*>|<(h3)\b[^>]*>(.*?)</h3\s*>|<(p)\b[^>]*>(.*?)</p\s*>",
        )
        .unwrap()
    });

    let mut stripped = comment_re.replace_all(html, " ").into_owned();
    for re in strip_block_res {
        stripped = re.replace_all(&stripped, " ").into_owned();
    }

    // Choose best content scope: prefer <article> or <main> when substantial
    let candidate_scope: &str = article_re
        .captures(&stripped)
        .and_then(|c| c.get(1).map(|m| m.as_str()))
        .filter(|s| clean_markup_text(s).chars().count() >= MIN_HTML_BODY_CHARS)
        .or_else(|| {
            main_re
                .captures(&stripped)
                .and_then(|c| c.get(1).map(|m| m.as_str()))
                .filter(|s| clean_markup_text(s).chars().count() >= MIN_HTML_BODY_CHARS)
        })
        .or_else(|| {
            body_re
                .captures(&stripped)
                .and_then(|c| c.get(1).map(|m| m.as_str()))
        })
        .unwrap_or(&stripped);

    let mut sections: Vec<FullTextSection> = Vec::new();
    let mut current_heading = "Article Content".to_string();
    let mut current_paras: Vec<String> = Vec::new();
    let mut total_body_chars = 0usize;

    for cap in content_token_re.captures_iter(candidate_scope) {
        let (is_heading, raw_inner) = if let Some(m) = cap.get(2) {
            (true, m.as_str())
        } else if let Some(m) = cap.get(4) {
            (true, m.as_str())
        } else if let Some(m) = cap.get(6) {
            (true, m.as_str())
        } else if let Some(m) = cap.get(8) {
            (false, m.as_str())
        } else {
            continue;
        };
        let text = clean_markup_text(raw_inner);
        if text.is_empty() {
            continue;
        }

        if is_heading {
            if is_boilerplate_html_heading(&text) {
                continue;
            }
            if !current_paras.is_empty() {
                sections.push(FullTextSection {
                    heading: current_heading.clone(),
                    body: current_paras.join("\n\n"),
                });
                current_paras.clear();
            }
            current_heading = text;
        } else {
            // Require paragraphs >= 40 chars and free of boilerplate
            if text.chars().count() < 40 || is_boilerplate_html_paragraph(&text) {
                continue;
            }
            let remaining = MAX_FULL_TEXT_CHARS.saturating_sub(total_body_chars);
            if remaining < 40 {
                break;
            }
            let clipped = truncate_chars(&text, remaining);
            total_body_chars += clipped.chars().count();
            current_paras.push(clipped);
        }
    }

    if !current_paras.is_empty() {
        sections.push(FullTextSection {
            heading: current_heading,
            body: current_paras.join("\n\n"),
        });
    }

    if sections.is_empty() || total_body_chars < MIN_HTML_BODY_CHARS {
        return None;
    }

    let plain_text = join_sections_plain_text(&sections);
    if looks_like_paywall_or_challenge(&plain_text, total_body_chars) {
        return None;
    }

    Some((sections, plain_text))
}

fn try_fetch_oa_html(
    article: &JournalArticle,
    client: &Client,
    url: &str,
    source_label: &str,
) -> Option<FullTextFetchResult> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return None;
    }
    if url.to_lowercase().ends_with(".pdf") {
        return None;
    }

    let resp = client.get(url).send().ok()?;
    if !resp.status().is_success() {
        return None;
    }

    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_lowercase();
    if !content_type.is_empty()
        && !content_type.contains("html")
        && !content_type.contains("xml")
        && !content_type.contains("text/plain")
    {
        return None;
    }

    let bytes = read_response_capped(resp, MAX_HTML_BYTES, false).ok()?;
    let html = String::from_utf8_lossy(&bytes);
    let (sections, plain_text) = parse_oa_html_to_sections(&html)?;

    Some(FullTextFetchResult {
        journal_id: article.id.clone(),
        sections,
        plain_text,
        source_label: source_label.to_string(),
        success: true,
        note: format!("Loaded legal Open Access HTML article from {url}"),
    })
}

fn try_load_local_file(article: &JournalArticle) -> Option<FullTextFetchResult> {
    let local_path_str = article
        .local_file_path
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let path = Path::new(local_path_str);
    if !path.exists() {
        return None;
    }

    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let filename = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("local file");

    match ext.as_str() {
        "pdf" => {
            let bytes = fs::read(path).ok()?;
            let extracted = extract_readable_text_from_pdf(&bytes);
            if extracted.trim().chars().count() < 80 {
                return None;
            }
            let sections = split_text_into_sections(&extracted);
            if sections.is_empty() {
                return None;
            }
            Some(FullTextFetchResult {
                journal_id: article.id.clone(),
                sections,
                plain_text: extracted,
                source_label: format!("Local PDF ({filename})"),
                success: true,
                note: format!("Loaded full text from your local PDF file ({filename})."),
            })
        }
        "txt" | "md" => {
            let content = fs::read_to_string(path).ok()?;
            let trimmed = content.trim();
            if trimmed.is_empty() {
                return None;
            }
            let capped = truncate_chars(trimmed, MAX_FULL_TEXT_CHARS);
            let sections = split_text_into_sections(&capped);
            if sections.is_empty() {
                return None;
            }
            Some(FullTextFetchResult {
                journal_id: article.id.clone(),
                sections,
                plain_text: capped,
                source_label: format!("Local Document ({filename})"),
                success: true,
                note: format!("Loaded full text from your local document ({filename})."),
            })
        }
        _ => None,
    }
}

fn ensure_unpaywall<'a>(
    cache: &'a mut Option<UnpaywallResolution>,
    article: &JournalArticle,
    settings: &AccessSettings,
) -> Option<&'a UnpaywallResolution> {
    if cache.is_none() {
        if let Some(doi) = article.doi.as_deref().filter(|d| !d.trim().is_empty()) {
            *cache = Some(resolve_legitimate_journal_access(doi, settings));
        }
    }
    cache.as_ref()
}

fn is_discovery_portal_url(url: &str) -> bool {
    let lower = url.to_lowercase();
    lower.contains("scholar.google.com/")
        || lower.contains("core.ac.uk/search")
        || lower.contains("semanticscholar.org/search")
        || lower.contains("semanticscholar.org/paper/")
        || lower.contains("e-resources.perpusnas.go.id")
}

/// Fetches readable full text for a journal article using strictly legal,
/// sanctioned Open Access and local file paths in priority order:
/// 1. Local file (`article.local_file_path`)
/// 2. Europe PMC Full-Text JATS XML (using article's PMCID or PMCID discovered via multi-repository lookup)
/// 3. Legal Open Access PDF (article `pdf_url`, arXiv PDF, and all multi-repository OA PDFs)
/// 4. Legal Open Access HTML article (arXiv HTML, multi-repository OA landing pages, or OA `article.url`)
/// 5. Fallback to abstract with honest guidance for Institutional Proxy / Perpusnas RI / local PDF attachment.
pub fn fetch_article_full_text(
    article: &JournalArticle,
    settings: &AccessSettings,
) -> FullTextFetchResult {
    // 1. Local file
    if let Some(res) = try_load_local_file(article) {
        return res;
    }

    let client = match build_http_client() {
        Ok(c) => c,
        Err(err) => {
            let mut fallback = build_fallback_result(article, false, None);
            fallback.note = format!(
                "Unable to initialize network client ({err}). {}",
                fallback.note
            );
            return fallback;
        }
    };

    // 2. Europe PMC Full-Text JATS XML (direct PMCID first, then multi-repository discovered PMCID)
    let direct_pmcid = extract_pmcid(article);
    if direct_pmcid.is_some() {
        if let Some(res) = fetch_europe_pmc_full_text(article, &client) {
            return res;
        }
    }

    // Lazily resolved multi-repository legal OA lookup (shared across steps 2, 3, and 4)
    let mut resolution_cache: Option<UnpaywallResolution> = None;

    if let Some(res_info) = ensure_unpaywall(&mut resolution_cache, article, settings) {
        if let Some(discovered_pmcid) = res_info.pmcid.as_deref() {
            if direct_pmcid.as_deref() != Some(discovered_pmcid) {
                if let Some(res) =
                    fetch_europe_pmc_full_text_by_pmcid(article, &client, discovered_pmcid)
                {
                    return res;
                }
            }
        }
    }

    // 3. All legal Open Access PDF URLs (article pdf_url, arXiv PDF, and multi-repository OA PDFs)
    let mut pdf_candidates: Vec<(String, String)> = Vec::new();
    let push_pdf = |candidates: &mut Vec<(String, String)>, url: String, label: String| {
        let trimmed = url.trim().to_string();
        if !trimmed.is_empty() && !candidates.iter().any(|(u, _)| u == &trimmed) {
            candidates.push((trimmed, label));
        }
    };

    if let Some(pdf_url) = article.pdf_url.as_deref().filter(|u| !u.trim().is_empty()) {
        push_pdf(&mut pdf_candidates, pdf_url.to_string(), "Open Access PDF".to_string());
    }

    if let Some(arxiv_id) = extract_arxiv_id(article) {
        push_pdf(
            &mut pdf_candidates,
            format!("https://arxiv.org/pdf/{arxiv_id}.pdf"),
            "arXiv Open Access PDF".to_string(),
        );
    }

    if let Some(resolution) = ensure_unpaywall(&mut resolution_cache, article, settings) {
        if resolution.is_oa {
            if let Some(oa_pdf) = resolution.best_pdf_url.as_deref() {
                let label = match resolution.resolved_via.as_deref() {
                    Some(via) => format!("Legal OA PDF ({via})"),
                    None => "Open Access PDF".to_string(),
                };
                push_pdf(&mut pdf_candidates, oa_pdf.to_string(), label);
            }
            for (alt_label, alt_url) in &resolution.alternative_links {
                if alt_label.to_lowercase().contains("pdf") && !is_discovery_portal_url(alt_url) {
                    push_pdf(&mut pdf_candidates, alt_url.clone(), alt_label.clone());
                }
            }
        }
    }

    for (pdf_url, label) in pdf_candidates {
        if let Some(res) = try_fetch_oa_pdf(article, &client, &pdf_url, &label) {
            return res;
        }
    }

    // 4. Open Access HTML Article (strictly when article is verified Open Access)
    let mut is_legal_oa = matches!(
        article.oa_status,
        AccessStatus::OpenAccess | AccessStatus::GreenOaFound
    );

    if !is_legal_oa && resolution_cache.is_none() {
        let _ = ensure_unpaywall(&mut resolution_cache, article, settings);
    }
    if let Some(resolution) = resolution_cache.as_ref() {
        if resolution.is_oa {
            is_legal_oa = true;
        }
    }

    if is_legal_oa {
        let mut html_candidates: Vec<(String, String)> = Vec::new();
        let push_html = |candidates: &mut Vec<(String, String)>, url: String, label: String| {
            let trimmed = url.trim().to_string();
            if !trimmed.is_empty() && !candidates.iter().any(|(u, _)| u == &trimmed) {
                candidates.push((trimmed, label));
            }
        };

        if let Some(arxiv_id) = extract_arxiv_id(article).or_else(|| {
            resolution_cache
                .as_ref()
                .and_then(|r| r.best_pdf_url.as_deref())
                .and_then(extract_arxiv_id_from_str)
        }) {
            push_html(
                &mut html_candidates,
                format!("https://arxiv.org/html/{arxiv_id}"),
                "arXiv Open Access HTML".to_string(),
            );
        }

        if let Some(resolution) = resolution_cache.as_ref().filter(|u| u.is_oa) {
            if let Some(landing) = resolution.best_landing_url.as_deref() {
                let label = match resolution.resolved_via.as_deref() {
                    Some(via) => format!("Open Access HTML ({via})"),
                    None => "Open Access HTML".to_string(),
                };
                push_html(&mut html_candidates, landing.to_string(), label);
            }
            for (alt_label, alt_url) in &resolution.alternative_links {
                if !alt_label.to_lowercase().contains("pdf") && !is_discovery_portal_url(alt_url) {
                    push_html(&mut html_candidates, alt_url.clone(), alt_label.clone());
                }
            }
        }

        if let Some(url) = article.url.as_deref().filter(|u| !u.trim().is_empty()) {
            push_html(
                &mut html_candidates,
                url.to_string(),
                "Open Access HTML Article".to_string(),
            );
        }

        for (url, label) in html_candidates {
            if let Some(res) = try_fetch_oa_html(article, &client, &url, &label) {
                return res;
            }
        }
    }

    // 5. Fallback (paywalled or OA copy not directly extractable in-app)
    let resolved_via = resolution_cache
        .as_ref()
        .and_then(|u| u.resolved_via.as_deref());
    build_fallback_result(article, is_legal_oa, resolved_via)
}

fn build_fallback_result(
    article: &JournalArticle,
    found_oa_copy: bool,
    extra_context: Option<&str>,
) -> FullTextFetchResult {
    let mut sections = Vec::new();
    let abs = article.abstract_text.trim();
    if !abs.is_empty() {
        sections.push(FullTextSection {
            heading: "Abstract".to_string(),
            body: abs.to_string(),
        });
    }

    let note = if found_oa_copy {
        let via = extra_context
            .filter(|s| !s.trim().is_empty())
            .map(|s| format!(" ({s})"))
            .unwrap_or_default();
        format!(
            "An Open Access link was found{via}, but the publisher or repository did not provide \
             directly extractable full text in-app. Open the legal OA link in your browser, download \
             the PDF, and click 'Attach Downloaded PDF' to read it in-app."
        )
    } else {
        "No free Open Access copy found across Unpaywall, OpenAlex, Semantic Scholar, or Europe PMC. \
         To read this paid journal in-app: open via your Institutional/University Proxy or Perpusnas RI, \
         download the PDF, and click 'Attach Downloaded PDF'."
            .to_string()
    };

    FullTextFetchResult {
        journal_id: article.id.clone(),
        sections,
        plain_text: article.abstract_text.clone(),
        source_label: "Abstract Only".to_string(),
        success: false,
        note,
    }
}

/// Formats an article's `full_text_sections` (falling back to `full_text_excerpt` or
/// `abstract_text`) as a cleanly structured, readable plain-text document ready for
/// the in-app selectable text reader.
pub fn format_sections_for_reader(article: &JournalArticle) -> String {
    if !article.full_text_sections.is_empty() {
        let formatted: Vec<String> = article
            .full_text_sections
            .iter()
            .filter(|s| !s.body.trim().is_empty())
            .map(|s| {
                let heading = if s.heading.trim().is_empty() {
                    "Section"
                } else {
                    s.heading.trim()
                };
                let rule_len = heading.chars().count().clamp(16, 48);
                let rule = "─".repeat(rule_len);
                format!("{heading}\n{rule}\n{}", s.body.trim())
            })
            .collect();
        if !formatted.is_empty() {
            return formatted.join("\n\n");
        }
    }

    if let Some(excerpt) = article
        .full_text_excerpt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return excerpt.to_string();
    }

    let abs = article.abstract_text.trim();
    if !abs.is_empty() {
        return format!("Abstract\n────────────────\n{abs}");
    }

    "No text available for this article yet. Load Open Access full text or import a local PDF to read in-app."
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::JournalSource;

    fn sample_article(oa_status: AccessStatus) -> JournalArticle {
        JournalArticle {
            id: "test:1".to_string(),
            title: "Sample Clinical Study".to_string(),
            authors: vec!["A. Researcher".to_string()],
            journal_name: "Journal of Testing".to_string(),
            publisher: None,
            year: Some(2025),
            published_date: None,
            doi: None,
            url: None,
            pdf_url: None,
            oa_status,
            oa_source_note: None,
            abstract_text: "This is a concise summary of the findings.".to_string(),
            full_text_excerpt: None,
            full_text_sections: Vec::new(),
            full_text_source: None,
            citation_count: 10,
            is_peer_reviewed: true,
            credibility_score: 80,
            credibility_badges: Vec::new(),
            sources: vec![JournalSource::OpenAlex],
            concepts: Vec::new(),
            auto_highlights: Vec::new(),
            relevance_score: 80,
            matched_question: None,
            local_file_path: None,
        }
    }

    #[test]
    fn parses_jats_xml_with_nested_sections() {
        let xml = r#"
        <article>
          <front>
            <article-meta>
              <abstract><p>Short abstract explaining the study goal &amp; scope.</p></abstract>
            </article-meta>
          </front>
          <body>
            <sec>
              <title>Introduction</title>
              <p>Background evidence indicates strong clinical utility in rural settings.</p>
            </sec>
            <sec>
              <title>Methods</title>
              <sec>
                <title>Participants</title>
                <p>We enrolled 240 adult participants across three hospitals.</p>
              </sec>
            </sec>
          </body>
        </article>
        "#;
        let sections = parse_jats_xml_to_sections(xml);
        assert_eq!(sections.len(), 3);
        assert_eq!(sections[0].heading, "Abstract");
        assert!(sections[0].body.contains("goal & scope"));
        assert_eq!(sections[1].heading, "Introduction");
        assert_eq!(sections[2].heading, "Methods — Participants");
        assert!(sections[2].body.contains("240 adult participants"));
    }

    #[test]
    fn parses_oa_html_and_rejects_short_paywall() {
        let good_html = format!(
            r#"<html><head><title>OA Paper</title><style>.x{{}}</style></head>
            <body>
              <header><nav><a href="/">Sign in</a></nav></header>
              <article>
                <h1>Introduction</h1>
                <p>{}</p>
                <h2>Results</h2>
                <p>{}</p>
              </article>
              <footer><p>All rights reserved. We use cookies on this website for analytics.</p></footer>
            </body></html>"#,
            "Open access research enables rapid scientific progress across clinical disciplines and improves reproducibility. ".repeat(5),
            "Our randomized evaluation demonstrated a statistically significant 18.4% improvement in diagnostic accuracy across cohorts. ".repeat(5)
        );
        let parsed = parse_oa_html_to_sections(&good_html);
        assert!(parsed.is_some());
        let (sections, _) = parsed.unwrap();
        assert_eq!(sections.len(), 2);
        assert_eq!(sections[0].heading, "Introduction");
        assert_eq!(sections[1].heading, "Results");

        let paywall_html = r#"<html><body><main>
            <h1>Access through your institution</h1>
            <p>Sign in to view full text or purchase access to buy this article from the publisher store.</p>
        </main></body></html>"#;
        assert!(parse_oa_html_to_sections(paywall_html).is_none());
    }

    #[test]
    fn fallback_returns_abstract_and_guidance_for_subscription_article() {
        let article = sample_article(AccessStatus::Subscription);
        let res = fetch_article_full_text(&article, &AccessSettings::default());
        assert!(!res.success);
        assert_eq!(res.sections.len(), 1);
        assert_eq!(res.sections[0].heading, "Abstract");
        assert!(res.note.contains("Unpaywall, OpenAlex, Semantic Scholar, or Europe PMC"));
        assert!(res.note.contains("Institutional/University Proxy"));
        assert!(res.note.contains("Perpusnas RI"));
        assert!(res.note.contains("Attach Downloaded PDF"));
    }

    #[test]
    fn formats_sections_for_reader_cleanly() {
        let mut article = sample_article(AccessStatus::OpenAccess);
        let fallback_formatted = format_sections_for_reader(&article);
        assert!(fallback_formatted.contains("Abstract"));
        assert!(fallback_formatted.contains("concise summary"));

        article.full_text_sections = vec![
            FullTextSection {
                heading: "Introduction".to_string(),
                body: "First paragraph.".to_string(),
            },
            FullTextSection {
                heading: "Conclusion".to_string(),
                body: "Final takeaway.".to_string(),
            },
        ];
        let full_formatted = format_sections_for_reader(&article);
        assert!(full_formatted.contains("Introduction\n"));
        assert!(full_formatted.contains("First paragraph."));
        assert!(full_formatted.contains("Conclusion\n"));
        assert!(full_formatted.contains("Final takeaway."));
    }
}
