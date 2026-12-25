use crate::access::{build_institutional_proxy_url, normalize_doi};
use crate::highlighter::{
    analyze_question_context, compute_answer_highlights, extract_question_keywords,
    match_term_in_tokens, strip_html_and_jats, tokenize_text, QuestionContext,
};
use crate::models::{
    AccessSettings, AccessStatus, JournalArticle, JournalSource, SearchFilters, SearchResponse,
    SortBy, SourceFetchStat,
};
use regex::Regex;
use reqwest::blocking::Client;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

fn build_client() -> Result<Client, String> {
    Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .user_agent("CiteLensDesktop/1.0 (mailto:researcher@citelens.local)")
        .build()
        .map_err(|e| e.to_string())
}

fn normalize_title_key(title: &str) -> String {
    title
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn compute_credibility(
    doi: Option<&str>,
    is_peer_reviewed: bool,
    citation_count: u32,
    sources_len: usize,
    oa_status: AccessStatus,
) -> (u8, Vec<String>) {
    let mut score: u16 = 45;
    let mut badges = Vec::new();

    if doi.is_some() {
        score += 18;
        badges.push("DOI Verified".to_string());
    }
    if is_peer_reviewed {
        score += 16;
        badges.push("Peer-Reviewed".to_string());
    }
    if sources_len >= 2 {
        score += 8;
        badges.push(format!("Cross-Indexed ({sources_len})"));
    }
    if citation_count >= 100 {
        score += 13;
        badges.push(format!("Highly Cited ({citation_count})"));
    } else if citation_count >= 20 {
        score += 8;
        badges.push(format!("Cited ({citation_count})"));
    } else if citation_count > 0 {
        score += 4;
    }

    match oa_status {
        AccessStatus::OpenAccess | AccessStatus::GreenOaFound => {
            badges.push("Open Access".to_string())
        }
        AccessStatus::Subscription | AccessStatus::InstitutionalProxy => {
            badges.push("Subscription Journal".to_string())
        }
        AccessStatus::LocalFile => badges.push("Local Copy".to_string()),
    }

    (score.min(100) as u8, badges)
}

fn reconstruct_openalex_abstract(inv: Option<&Value>) -> String {
    let Some(map) = inv.and_then(|v| v.as_object()) else {
        return String::new();
    };
    let mut max_pos: usize = 0;
    let mut has_any = false;
    for positions in map.values() {
        if let Some(arr) = positions.as_array() {
            for p in arr {
                if let Some(idx) = p.as_u64() {
                    let Ok(u) = usize::try_from(idx) else {
                        return String::new();
                    };
                    if u > 20_000 {
                        return String::new();
                    }
                    if u > max_pos {
                        max_pos = u;
                    }
                    has_any = true;
                }
            }
        }
    }
    if !has_any {
        return String::new();
    }
    let mut words = vec![""; max_pos + 1];
    for (word, positions) in map {
        if let Some(arr) = positions.as_array() {
            for p in arr {
                if let Some(idx) = p.as_u64() {
                    if let Ok(u) = usize::try_from(idx) {
                        if u < words.len() {
                            words[u] = word.as_str();
                        }
                    }
                }
            }
        }
    }
    words
        .into_iter()
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

fn search_openalex(
    client: &Client,
    query: &str,
    settings: &AccessSettings,
) -> Result<Vec<JournalArticle>, String> {
    let url = format!(
        "https://api.openalex.org/works?search={}&per-page=12&filter=type:article|review|preprint",
        urlencoding::encode(query)
    );
    let resp = client.get(&url).send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let json: Value = resp.json().map_err(|e| e.to_string())?;
    let Some(items) = json.get("results").and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };

    let has_proxy = !settings.institutional_proxy_prefix.trim().is_empty();
    let mut out = Vec::new();

    for w in items {
        let Some(title) = w.get("title").and_then(|v| v.as_str()).map(str::trim) else {
            continue;
        };
        if title.is_empty() {
            continue;
        }
        let doi = w
            .get("doi")
            .and_then(|v| v.as_str())
            .map(normalize_doi)
            .filter(|d| !d.is_empty());

        let abstract_text = reconstruct_openalex_abstract(w.get("abstract_inverted_index"));
        let source_obj = w.pointer("/primary_location/source");
        let venue = source_obj
            .and_then(|s| s.get("display_name"))
            .and_then(|v| v.as_str())
            .unwrap_or("Scholarly Journal (OpenAlex)")
            .to_string();
        let publisher = source_obj
            .and_then(|s| s.get("host_organization_name"))
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let is_peer_reviewed = source_obj
            .and_then(|s| s.get("type"))
            .and_then(|v| v.as_str())
            == Some("journal")
            || doi.is_some();

        let is_oa = w
            .pointer("/open_access/is_oa")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let oa_kind = w
            .pointer("/open_access/oa_status")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let pdf_url = w
            .pointer("/primary_location/pdf_url")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or_else(|| {
                if is_oa {
                    w.pointer("/open_access/oa_url")
                        .and_then(|v| v.as_str())
                        .map(str::to_string)
                } else {
                    None
                }
            });
        let landing_url = w
            .pointer("/primary_location/landing_page_url")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or_else(|| doi.as_ref().map(|d| format!("https://doi.org/{d}")))
            .or_else(|| w.get("id").and_then(|v| v.as_str()).map(str::to_string));

        let oa_status = if is_oa {
            if oa_kind == "green" {
                AccessStatus::GreenOaFound
            } else {
                AccessStatus::OpenAccess
            }
        } else if has_proxy {
            AccessStatus::InstitutionalProxy
        } else {
            AccessStatus::Subscription
        };

        let oa_note = if is_oa {
            format!("Open Access ({oa_kind}) via OpenAlex")
        } else if has_proxy {
            format!(
                "Subscription journal — Institutional Proxy ready ({})",
                if settings.institution_name.is_empty() {
                    "Configured"
                } else {
                    &settings.institution_name
                }
            )
        } else {
            "Paid / subscription journal — click 'Find Legal Access' to check Unpaywall OA or Institutional Proxy"
                .to_string()
        };

        let authors = w
            .get("authorships")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| a.pointer("/author/display_name").and_then(|s| s.as_str()))
                    .map(str::to_string)
                    .take(8)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let concepts = w
            .get("concepts")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|c| c.get("display_name").and_then(|s| s.as_str()))
                    .map(str::to_string)
                    .take(6)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let year = w
            .get("publication_year")
            .and_then(|v| v.as_i64())
            .and_then(|y| i32::try_from(y).ok());
        let published_date = w
            .get("publication_date")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let citation_count = w
            .get("cited_by_count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32;

        let (cred_score, cred_badges) =
            compute_credibility(doi.as_deref(), is_peer_reviewed, citation_count, 1, oa_status);

        let id = doi
            .as_ref()
            .map(|d| format!("doi:{}", d.to_lowercase()))
            .unwrap_or_else(|| {
                format!(
                    "openalex:{}",
                    w.get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&normalize_title_key(title))
                )
            });

        out.push(JournalArticle {
            id,
            title: title.to_string(),
            authors,
            journal_name: venue,
            publisher,
            year,
            published_date,
            doi,
            url: landing_url,
            pdf_url,
            oa_status,
            oa_source_note: Some(oa_note),
            abstract_text,
            full_text_excerpt: None,
            full_text_sections: Vec::new(),
            full_text_source: None,
            citation_count,
            is_peer_reviewed,
            credibility_score: cred_score,
            credibility_badges: cred_badges,
            sources: vec![JournalSource::OpenAlex],
            concepts,
            auto_highlights: Vec::new(),
            relevance_score: 0,
            matched_question: None,
            local_file_path: None,
        });
    }

    Ok(out)
}

fn search_crossref(
    client: &Client,
    query: &str,
    settings: &AccessSettings,
) -> Result<Vec<JournalArticle>, String> {
    let url = format!(
        "https://api.crossref.org/works?query={}&rows=10&filter=type:journal-article",
        urlencoding::encode(query)
    );
    let resp = client.get(&url).send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let json: Value = resp.json().map_err(|e| e.to_string())?;
    let Some(items) = json.pointer("/message/items").and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };

    let has_proxy = !settings.institutional_proxy_prefix.trim().is_empty();
    let mut out = Vec::new();

    for item in items {
        let Some(title) = item
            .pointer("/title/0")
            .and_then(|v| v.as_str())
            .map(strip_html_and_jats)
        else {
            continue;
        };
        if title.is_empty() {
            continue;
        }
        let doi = item
            .get("DOI")
            .and_then(|v| v.as_str())
            .map(normalize_doi)
            .filter(|d| !d.is_empty());

        let authors = item
            .get("author")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|a| {
                        if let Some(name) = a.get("name").and_then(|v| v.as_str()) {
                            return Some(name.to_string());
                        }
                        let given = a.get("given").and_then(|v| v.as_str()).unwrap_or("");
                        let family = a.get("family").and_then(|v| v.as_str()).unwrap_or("");
                        let full = format!("{given} {family}").trim().to_string();
                        if full.is_empty() { None } else { Some(full) }
                    })
                    .take(8)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let year = item
            .pointer("/published/date-parts/0/0")
            .or_else(|| item.pointer("/issued/date-parts/0/0"))
            .and_then(|v| v.as_i64())
            .and_then(|y| i32::try_from(y).ok());

        let publisher = item
            .get("publisher")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        let journal_name = item
            .pointer("/container-title/0")
            .and_then(|v| v.as_str())
            .map(str::to_string)
            .or_else(|| publisher.clone())
            .unwrap_or_else(|| "Crossref Registered Journal".to_string());

        let abstract_text = item
            .get("abstract")
            .and_then(|v| v.as_str())
            .map(strip_html_and_jats)
            .unwrap_or_default();

        let has_cc = item
            .get("license")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter().any(|l| {
                    l.get("URL")
                        .and_then(|u| u.as_str())
                        .map(|s| s.to_lowercase().contains("creativecommons.org"))
                        .unwrap_or(false)
                })
            })
            .unwrap_or(false);

        let oa_status = if has_cc {
            AccessStatus::OpenAccess
        } else if has_proxy {
            AccessStatus::InstitutionalProxy
        } else {
            AccessStatus::Subscription
        };

        let citation_count = item
            .get("is-referenced-by-count")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32;

        let (cred_score, cred_badges) =
            compute_credibility(doi.as_deref(), true, citation_count, 1, oa_status);

        let id = doi
            .as_ref()
            .map(|d| format!("doi:{}", d.to_lowercase()))
            .unwrap_or_else(|| format!("crossref:{}", normalize_title_key(&title)));

        let pub_label = publisher.as_deref().unwrap_or("Crossref Publisher");
        let oa_note = if has_cc {
            "Open License (Crossref)".to_string()
        } else if has_proxy {
            format!("Publisher journal ({pub_label}) — Institutional Proxy ready")
        } else {
            format!("Publisher journal ({pub_label}) — click 'Find Legal Access' for Unpaywall OA or Proxy")
        };

        let concepts = item
            .get("subject")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|s| s.as_str().map(str::to_string))
                    .take(6)
                    .collect()
            })
            .unwrap_or_default();

        out.push(JournalArticle {
            id,
            title,
            authors,
            journal_name,
            publisher,
            year,
            published_date: None,
            url: item
                .get("URL")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .or_else(|| doi.as_ref().map(|d| format!("https://doi.org/{d}"))),
            pdf_url: None,
            doi,
            oa_status,
            oa_source_note: Some(oa_note),
            abstract_text,
            full_text_excerpt: None,
            full_text_sections: Vec::new(),
            full_text_source: None,
            citation_count,
            is_peer_reviewed: true,
            credibility_score: cred_score,
            credibility_badges: cred_badges,
            sources: vec![JournalSource::Crossref],
            concepts,
            auto_highlights: Vec::new(),
            relevance_score: 0,
            matched_question: None,
            local_file_path: None,
        });
    }

    Ok(out)
}

fn search_europe_pmc(client: &Client, query: &str) -> Result<Vec<JournalArticle>, String> {
    let url = format!(
        "https://www.ebi.ac.uk/europepmc/webservices/rest/search?query={}&format=json&pageSize=10&resultType=core",
        urlencoding::encode(query)
    );
    let resp = client.get(&url).send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let json: Value = resp.json().map_err(|e| e.to_string())?;
    let Some(items) = json.pointer("/resultList/result").and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };

    let mut out = Vec::new();
    for item in items {
        let title = item
            .get("title")
            .and_then(|v| v.as_str())
            .map(strip_html_and_jats)
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let doi = item
            .get("doi")
            .and_then(|v| v.as_str())
            .map(normalize_doi)
            .filter(|d| !d.is_empty());

        let authors = item
            .get("authorString")
            .and_then(|v| v.as_str())
            .map(|s| {
                s.trim_end_matches('.')
                    .split(',')
                    .map(|a| a.trim().to_string())
                    .filter(|a| !a.is_empty())
                    .take(8)
                    .collect()
            })
            .unwrap_or_default();

        let year = item
            .get("pubYear")
            .and_then(|v| v.as_str())
            .and_then(|s| s.parse::<i32>().ok());
        let pmcid = item.get("pmcid").and_then(|v| v.as_str());
        let is_oa = item.get("isOpenAccess").and_then(|v| v.as_str()) == Some("Y") || pmcid.is_some();
        let oa_status = if is_oa {
            AccessStatus::OpenAccess
        } else {
            AccessStatus::Subscription
        };

        let pdf_url = pmcid.map(|id| format!("https://europepmc.org/articles/{id}?pdf=render"));
        let landing_url = pmcid
            .map(|id| format!("https://europepmc.org/article/PMC/{id}"))
            .or_else(|| doi.as_ref().map(|d| format!("https://doi.org/{d}")));

        let citation_count = item
            .get("citedByCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .min(u32::MAX as u64) as u32;
        let (cred_score, cred_badges) =
            compute_credibility(doi.as_deref(), true, citation_count, 1, oa_status);

        let id = doi
            .as_ref()
            .map(|d| format!("doi:{}", d.to_lowercase()))
            .unwrap_or_else(|| {
                format!(
                    "epmc:{}",
                    item.get("id")
                        .and_then(|v| v.as_str())
                        .unwrap_or(&normalize_title_key(&title))
                )
            });

        let concepts = item
            .pointer("/keywordList/keyword")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .filter_map(|k| k.as_str().map(str::to_string))
                    .take(6)
                    .collect()
            })
            .unwrap_or_default();

        out.push(JournalArticle {
            id,
            title,
            authors,
            journal_name: item
                .get("journalTitle")
                .and_then(|v| v.as_str())
                .unwrap_or("PubMed / Europe PMC")
                .to_string(),
            publisher: None,
            year,
            published_date: None,
            doi,
            url: landing_url,
            pdf_url,
            oa_status,
            oa_source_note: Some(if is_oa {
                "Open Access full text via Europe PMC / PubMed Central".to_string()
            } else {
                "Peer-reviewed abstract via PubMed / Europe PMC".to_string()
            }),
            abstract_text: item
                .get("abstractText")
                .and_then(|v| v.as_str())
                .map(strip_html_and_jats)
                .unwrap_or_default(),
            full_text_excerpt: None,
            full_text_sections: Vec::new(),
            full_text_source: None,
            citation_count,
            is_peer_reviewed: true,
            credibility_score: cred_score,
            credibility_badges: cred_badges,
            sources: vec![JournalSource::EuropePmc],
            concepts,
            auto_highlights: Vec::new(),
            relevance_score: 0,
            matched_question: None,
            local_file_path: None,
        });
    }

    Ok(out)
}

fn build_arxiv_search_query(query: &str) -> String {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|w| w.trim_matches(|c: char| !c.is_alphanumeric() && c != '-'))
        .filter(|w| w.len() >= 2)
        .take(4)
        .map(|w| format!("all:{}", urlencoding::encode(w)))
        .collect();
    if terms.is_empty() {
        format!("all:{}", urlencoding::encode(query))
    } else {
        terms.join("+AND+")
    }
}

struct ArxivRegexes {
    entry: Regex,
    title: Regex,
    summary: Regex,
    id: Regex,
    published: Regex,
    doi: Regex,
    journal_ref: Regex,
    author: Regex,
    category: Regex,
}

fn arxiv_regexes() -> &'static ArxivRegexes {
    static RE: OnceLock<ArxivRegexes> = OnceLock::new();
    RE.get_or_init(|| ArxivRegexes {
        entry: Regex::new(r"(?s)<entry(?:\s[^>]*)?>(.*?)</entry>").unwrap(),
        title: Regex::new(r"(?s)<title[^>]*>(.*?)</title>").unwrap(),
        summary: Regex::new(r"(?s)<summary[^>]*>(.*?)</summary>").unwrap(),
        id: Regex::new(r"(?s)<id[^>]*>(.*?)</id>").unwrap(),
        published: Regex::new(r"(?s)<published[^>]*>(.*?)</published>").unwrap(),
        doi: Regex::new(r"(?s)<arxiv:doi[^>]*>(.*?)</arxiv:doi>").unwrap(),
        journal_ref: Regex::new(r"(?s)<arxiv:journal_ref[^>]*>(.*?)</arxiv:journal_ref>").unwrap(),
        author: Regex::new(r"(?s)<author>\s*<name>(.*?)</name>").unwrap(),
        category: Regex::new(r#"<category[^>]+term="([^"]+)""#).unwrap(),
    })
}

fn search_arxiv(client: &Client, query: &str) -> Result<Vec<JournalArticle>, String> {
    let arxiv_query = build_arxiv_search_query(query);
    let url = format!(
        "https://export.arxiv.org/api/query?search_query={arxiv_query}&start=0&max_results=8"
    );
    let resp = client.get(&url).send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let xml = resp.text().map_err(|e| e.to_string())?;
    let re = arxiv_regexes();

    let mut out = Vec::new();
    for cap in re.entry.captures_iter(&xml) {
        let Some(entry) = cap.get(1).map(|m| m.as_str()) else {
            continue;
        };
        let title = re
            .title
            .captures(entry)
            .and_then(|c| c.get(1))
            .map(|m| strip_html_and_jats(m.as_str()))
            .unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let abstract_text = re
            .summary
            .captures(entry)
            .and_then(|c| c.get(1))
            .map(|m| strip_html_and_jats(m.as_str()))
            .unwrap_or_default();
        let id_url = re
            .id
            .captures(entry)
            .and_then(|c| c.get(1))
            .map(|m| strip_html_and_jats(m.as_str()))
            .unwrap_or_default();
        let published = re
            .published
            .captures(entry)
            .and_then(|c| c.get(1))
            .map(|m| strip_html_and_jats(m.as_str()))
            .unwrap_or_default();
        let year = published.get(0..4).and_then(|s| s.parse::<i32>().ok());
        let doi = re
            .doi
            .captures(entry)
            .and_then(|c| c.get(1))
            .map(|m| normalize_doi(&strip_html_and_jats(m.as_str())))
            .filter(|d| !d.is_empty());
        let journal_ref = re
            .journal_ref
            .captures(entry)
            .and_then(|c| c.get(1))
            .map(|m| strip_html_and_jats(m.as_str()))
            .filter(|s| !s.is_empty());

        let authors: Vec<String> = re
            .author
            .captures_iter(entry)
            .filter_map(|c| c.get(1))
            .map(|m| strip_html_and_jats(m.as_str()))
            .filter(|a| !a.is_empty())
            .take(8)
            .collect();
        let concepts: Vec<String> = re
            .category
            .captures_iter(entry)
            .filter_map(|c| c.get(1))
            .map(|m| m.as_str().to_string())
            .take(5)
            .collect();

        let pdf_url = if !id_url.is_empty() {
            Some(format!("{}.pdf", id_url.replace("/abs/", "/pdf/")))
        } else {
            None
        };
        let is_peer_reviewed = journal_ref.is_some() || doi.is_some();
        let (cred_score, mut cred_badges) = compute_credibility(
            doi.as_deref(),
            is_peer_reviewed,
            0,
            1,
            AccessStatus::OpenAccess,
        );
        if !is_peer_reviewed {
            cred_badges.push("Preprint".to_string());
        }

        let id = doi
            .as_ref()
            .map(|d| format!("doi:{}", d.to_lowercase()))
            .unwrap_or_else(|| format!("arxiv:{}", if id_url.is_empty() { normalize_title_key(&title) } else { id_url.clone() }));

        out.push(JournalArticle {
            id,
            title,
            authors,
            journal_name: journal_ref.unwrap_or_else(|| "arXiv (Cornell University)".to_string()),
            publisher: Some("arXiv".to_string()),
            year,
            published_date: published.get(0..10).map(str::to_string),
            doi,
            url: if id_url.is_empty() { None } else { Some(id_url) },
            pdf_url,
            oa_status: AccessStatus::OpenAccess,
            oa_source_note: Some("Open Access PDF via arXiv".to_string()),
            abstract_text,
            full_text_excerpt: None,
            full_text_sections: Vec::new(),
            full_text_source: None,
            citation_count: 0,
            is_peer_reviewed,
            credibility_score: cred_score,
            credibility_badges: cred_badges,
            sources: vec![JournalSource::Arxiv],
            concepts,
            auto_highlights: Vec::new(),
            relevance_score: 0,
            matched_question: None,
            local_file_path: None,
        });
    }

    Ok(out)
}

fn search_elsevier_authorized(
    client: &Client,
    query: &str,
    settings: &AccessSettings,
) -> Result<Vec<JournalArticle>, String> {
    let key = settings.elsevier_api_key.trim();
    if key.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!(
        "https://api.elsevier.com/content/search/sciencedirect?query={}&count=8",
        urlencoding::encode(query)
    );
    let resp = client
        .get(&url)
        .header("X-ELS-APIKey", key)
        .header("Accept", "application/json")
        .send()
        .map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let json: Value = resp.json().map_err(|e| e.to_string())?;
    let Some(entries) = json
        .pointer("/search-results/entry")
        .and_then(|v| v.as_array())
    else {
        return Ok(Vec::new());
    };

    let has_proxy = !settings.institutional_proxy_prefix.trim().is_empty();
    let mut out = Vec::new();
    for e in entries {
        let Some(title) = e.get("dc:title").and_then(|v| v.as_str()).map(str::trim) else {
            continue;
        };
        if title.is_empty() {
            continue;
        }
        let doi = e
            .get("prism:doi")
            .and_then(|v| v.as_str())
            .map(normalize_doi)
            .filter(|d| !d.is_empty());
        let year = e
            .get("prism:coverDate")
            .and_then(|v| v.as_str())
            .and_then(|d| d.get(0..4))
            .and_then(|y| y.parse::<i32>().ok());
        let is_oa = e.get("openaccess").and_then(|v| v.as_bool()).unwrap_or(false);
        let oa_status = if is_oa {
            AccessStatus::OpenAccess
        } else if has_proxy {
            AccessStatus::InstitutionalProxy
        } else {
            AccessStatus::Subscription
        };
        let (cred_score, mut cred_badges) =
            compute_credibility(doi.as_deref(), true, 0, 1, oa_status);
        cred_badges.push("Elsevier API".to_string());

        let id = doi
            .as_ref()
            .map(|d| format!("doi:{}", d.to_lowercase()))
            .unwrap_or_else(|| format!("elsevier:{}", normalize_title_key(title)));

        out.push(JournalArticle {
            id,
            title: title.to_string(),
            authors: e
                .get("dc:creator")
                .and_then(|v| v.as_str())
                .map(|a| vec![a.to_string()])
                .unwrap_or_default(),
            journal_name: e
                .get("prism:publicationName")
                .and_then(|v| v.as_str())
                .unwrap_or("Elsevier ScienceDirect")
                .to_string(),
            publisher: Some("Elsevier".to_string()),
            year,
            published_date: None,
            url: doi
                .as_ref()
                .map(|d| format!("https://doi.org/{d}"))
                .or_else(|| e.get("prism:url").and_then(|v| v.as_str()).map(str::to_string)),
            pdf_url: None,
            doi,
            oa_status,
            oa_source_note: Some("Retrieved via authorized Elsevier ScienceDirect API key".to_string()),
            abstract_text: e
                .get("dc:description")
                .and_then(|v| v.as_str())
                .map(strip_html_and_jats)
                .unwrap_or_default(),
            full_text_excerpt: None,
            full_text_sections: Vec::new(),
            full_text_source: None,
            citation_count: 0,
            is_peer_reviewed: true,
            credibility_score: cred_score,
            credibility_badges: cred_badges,
            sources: vec![JournalSource::Elsevier],
            concepts: Vec::new(),
            auto_highlights: Vec::new(),
            relevance_score: 0,
            matched_question: None,
            local_file_path: None,
        });
    }
    Ok(out)
}

fn search_springer_authorized(
    client: &Client,
    query: &str,
    settings: &AccessSettings,
) -> Result<Vec<JournalArticle>, String> {
    let key = settings.springer_api_key.trim();
    if key.is_empty() {
        return Ok(Vec::new());
    }
    let url = format!(
        "https://api.springernature.com/meta/v2/json?q={}&p=8&api_key={}",
        urlencoding::encode(query),
        urlencoding::encode(key)
    );
    let resp = client.get(&url).send().map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status().as_u16()));
    }
    let json: Value = resp.json().map_err(|e| e.to_string())?;
    let Some(records) = json.get("records").and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };

    let has_proxy = !settings.institutional_proxy_prefix.trim().is_empty();
    let mut out = Vec::new();
    for r in records {
        let Some(title) = r.get("title").and_then(|v| v.as_str()).map(str::trim) else {
            continue;
        };
        if title.is_empty() {
            continue;
        }
        let doi = r
            .get("doi")
            .and_then(|v| v.as_str())
            .map(normalize_doi)
            .filter(|d| !d.is_empty());
        let year = r
            .get("publicationDate")
            .and_then(|v| v.as_str())
            .and_then(|d| d.get(0..4))
            .and_then(|y| y.parse::<i32>().ok());
        let is_oa = r.get("openaccess").and_then(|v| v.as_str()) == Some("true");
        let oa_status = if is_oa {
            AccessStatus::OpenAccess
        } else if has_proxy {
            AccessStatus::InstitutionalProxy
        } else {
            AccessStatus::Subscription
        };
        let (cred_score, mut cred_badges) =
            compute_credibility(doi.as_deref(), true, 0, 1, oa_status);
        cred_badges.push("Springer Nature API".to_string());

        let id = doi
            .as_ref()
            .map(|d| format!("doi:{}", d.to_lowercase()))
            .unwrap_or_else(|| format!("springer:{}", normalize_title_key(title)));

        out.push(JournalArticle {
            id,
            title: title.to_string(),
            authors: r
                .get("creators")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|c| c.get("creator").and_then(|s| s.as_str()))
                        .map(str::to_string)
                        .take(8)
                        .collect()
                })
                .unwrap_or_default(),
            journal_name: r
                .get("publicationName")
                .and_then(|v| v.as_str())
                .unwrap_or("Springer Nature")
                .to_string(),
            publisher: Some(
                r.get("publisher")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Springer Nature")
                    .to_string(),
            ),
            year,
            published_date: None,
            url: r
                .pointer("/url/0/value")
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .or_else(|| doi.as_ref().map(|d| format!("https://doi.org/{d}"))),
            pdf_url: None,
            doi,
            oa_status,
            oa_source_note: Some("Retrieved via authorized Springer Nature Meta API key".to_string()),
            abstract_text: r
                .get("abstract")
                .and_then(|v| v.as_str())
                .map(strip_html_and_jats)
                .unwrap_or_default(),
            full_text_excerpt: None,
            full_text_sections: Vec::new(),
            full_text_source: None,
            citation_count: 0,
            is_peer_reviewed: true,
            credibility_score: cred_score,
            credibility_badges: cred_badges,
            sources: vec![JournalSource::Springer],
            concepts: Vec::new(),
            auto_highlights: Vec::new(),
            relevance_score: 0,
            matched_question: None,
            local_file_path: None,
        });
    }
    Ok(out)
}

fn merge_articles(incoming: Vec<JournalArticle>) -> Vec<JournalArticle> {
    let mut by_key: HashMap<String, JournalArticle> = HashMap::new();

    for art in incoming {
        let key = art
            .doi
            .as_ref()
            .map(|d| format!("doi:{}", d.to_lowercase()))
            .unwrap_or_else(|| format!("title:{}", normalize_title_key(&art.title)));

        if let Some(existing) = by_key.get_mut(&key) {
            let mut src_set: HashSet<JournalSource> = existing.sources.iter().copied().collect();
            for s in &art.sources {
                if src_set.insert(*s) {
                    existing.sources.push(*s);
                }
            }
            if art.abstract_text.len() > existing.abstract_text.len() {
                existing.abstract_text = art.abstract_text;
            }
            if existing.full_text_sections.is_empty() && !art.full_text_sections.is_empty() {
                existing.full_text_sections = art.full_text_sections;
                existing.full_text_source = art.full_text_source;
            }
            if existing.doi.is_none() {
                existing.doi = art.doi;
            }
            if existing.publisher.is_none() {
                existing.publisher = art.publisher;
            }
            if existing.year.is_none() {
                existing.year = art.year;
            }
            if existing.url.is_none() {
                existing.url = art.url;
            }
            if existing.pdf_url.is_none() && art.pdf_url.is_some() {
                existing.pdf_url = art.pdf_url;
                existing.oa_source_note = art.oa_source_note;
            }
            if art.authors.len() > existing.authors.len() {
                existing.authors = art.authors;
            }
            existing.citation_count = existing.citation_count.max(art.citation_count);
            existing.is_peer_reviewed |= art.is_peer_reviewed;
            if matches!(art.oa_status, AccessStatus::OpenAccess | AccessStatus::GreenOaFound)
                && !matches!(existing.oa_status, AccessStatus::OpenAccess)
            {
                existing.oa_status = art.oa_status;
            }
            for c in art.concepts {
                if !existing.concepts.contains(&c) && existing.concepts.len() < 8 {
                    existing.concepts.push(c);
                }
            }
            let (cred_score, cred_badges) = compute_credibility(
                existing.doi.as_deref(),
                existing.is_peer_reviewed,
                existing.citation_count,
                existing.sources.len(),
                existing.oa_status,
            );
            existing.credibility_score = cred_score;
            existing.credibility_badges = cred_badges;
        } else {
            by_key.insert(key, art);
        }
    }

    by_key.into_values().collect()
}

fn count_term_hits(
    terms: &[String],
    padded: &str,
    exact_set: &HashSet<String>,
    stem_set: &HashSet<String>,
) -> usize {
    terms
        .iter()
        .filter(|t| match_term_in_tokens(t, padded, exact_set, stem_set).is_some())
        .count()
}

fn count_phrase_hits(phrases: &[String], padded: &str) -> usize {
    phrases
        .iter()
        .filter(|p| padded.contains(&format!(" {} ", p.to_lowercase())))
        .count()
}

fn article_matches_local_context(art: &JournalArticle, ctx: &QuestionContext) -> bool {
    let combined = format!(
        "{} {} {}",
        art.title,
        art.concepts.join(" "),
        art.abstract_text
    );
    let (padded, exact_set, stem_set) = tokenize_text(&combined);

    let distinctive = if ctx.has_distinctive_core_terms() {
        ctx.distinctive_core_terms()
    } else {
        Vec::new()
    };

    if !distinctive.is_empty() {
        count_term_hits(&distinctive, &padded, &exact_set, &stem_set) > 0
            || count_phrase_hits(&ctx.subject_phrases, &padded) > 0
            || (!ctx.expanded_domain_terms.is_empty()
                && count_term_hits(&ctx.expanded_domain_terms, &padded, &exact_set, &stem_set) >= 2)
    } else {
        count_term_hits(&ctx.core_terms, &padded, &exact_set, &stem_set) > 0
            || count_term_hits(&ctx.expanded_domain_terms, &padded, &exact_set, &stem_set) > 0
    }
}

fn score_and_filter_articles(
    articles: Vec<JournalArticle>,
    question: &str,
    ctx: &QuestionContext,
    filters: &SearchFilters,
    settings: &AccessSettings,
) -> Vec<JournalArticle> {
    let has_distinctive = ctx.has_distinctive_core_terms();
    let distinctive_terms: Vec<String> = if has_distinctive {
        ctx.distinctive_core_terms()
    } else {
        Vec::new()
    };
    let broad_terms: Vec<String> = if has_distinctive {
        ctx.broad_core_terms()
    } else {
        ctx.core_terms.clone()
    };
    let has_domain_expansions = !ctx.expanded_domain_terms.is_empty();
    let has_any_query_terms = !ctx.core_terms.is_empty() || has_domain_expansions;

    struct ScoredArticle {
        article: JournalArticle,
        tier: u8,
        title_distinctive_hits: usize,
        any_signal_hits: usize,
    }

    let mut scored: Vec<ScoredArticle> = Vec::with_capacity(articles.len());

    for mut art in articles {
        let body_text = if !art.abstract_text.is_empty() {
            art.abstract_text.as_str()
        } else {
            art.full_text_excerpt.as_deref().unwrap_or("")
        };
        let (highlights, answer_score) = compute_answer_highlights(question, body_text, 2);

        let concepts_joined = art.concepts.join(" ");
        let combined_text = format!("{} {} {}", art.title, concepts_joined, body_text);

        let (title_pad, title_exact, title_stem) = tokenize_text(&art.title);
        let (comb_pad, comb_exact, comb_stem) = tokenize_text(&combined_text);

        let title_distinctive_hits =
            count_term_hits(&distinctive_terms, &title_pad, &title_exact, &title_stem);
        let any_distinctive_hits =
            count_term_hits(&distinctive_terms, &comb_pad, &comb_exact, &comb_stem);

        let title_broad_hits = count_term_hits(&broad_terms, &title_pad, &title_exact, &title_stem);
        let any_broad_hits = count_term_hits(&broad_terms, &comb_pad, &comb_exact, &comb_stem);

        let title_phrase_hits = count_phrase_hits(&ctx.subject_phrases, &title_pad);
        let any_phrase_hits = count_phrase_hits(&ctx.subject_phrases, &comb_pad);

        let title_domain_hits = count_term_hits(
            &ctx.expanded_domain_terms,
            &title_pad,
            &title_exact,
            &title_stem,
        );
        let any_domain_hits = count_term_hits(
            &ctx.expanded_domain_terms,
            &comb_pad,
            &comb_exact,
            &comb_stem,
        );

        // Strict Core-Subject Relevance Gating Tier:
        // Tier 2 = matches core subject AND domain context (highest confidence)
        // Tier 1 = matches core subject without extra domain alignment
        // Tier 0 = fails core-subject gate (0 distinctive core terms, 0 phrases, <2 domain terms)
        let tier: u8 = if !has_any_query_terms {
            2
        } else if has_distinctive {
            let core_matched = any_distinctive_hits >= 1
                || any_phrase_hits >= 1
                || (has_domain_expansions && any_domain_hits >= 2);

            if !core_matched {
                0
            } else if has_domain_expansions {
                let domain_aligned =
                    any_domain_hits >= 1 || any_phrase_hits >= 1 || any_broad_hits >= 1;
                if domain_aligned { 2 } else { 1 }
            } else if any_distinctive_hits >= 2
                || any_phrase_hits >= 1
                || (distinctive_terms.len() == 1 && any_distinctive_hits >= 1)
            {
                2
            } else {
                1
            }
        } else if any_phrase_hits >= 1 || any_broad_hits >= 2 || any_domain_hits >= 1 {
            2
        } else if any_broad_hits >= 1 {
            1
        } else {
            0
        };

        let core_score: f32 = if has_distinctive {
            let denom = distinctive_terms.len().max(1) as f32;
            let dist_title = (title_distinctive_hits as f32 / denom) * 34.0;
            let dist_any = (any_distinctive_hits as f32 / denom) * 18.0;
            let broad_modest = if tier >= 1 {
                (title_broad_hits as f32 * 4.0 + any_broad_hits as f32 * 2.0).min(8.0)
            } else {
                (any_broad_hits as f32 * 2.0).min(4.0)
            };
            dist_title + dist_any + broad_modest
        } else if !broad_terms.is_empty() {
            let denom = broad_terms.len() as f32;
            (title_broad_hits as f32 / denom) * 30.0 + (any_broad_hits as f32 / denom) * 18.0
        } else {
            20.0
        };

        let phrase_bonus = (title_phrase_hits as f32 * 16.0
            + any_phrase_hits.saturating_sub(title_phrase_hits) as f32 * 9.0)
            .min(22.0);

        let domain_bonus = if has_domain_expansions {
            (title_domain_hits as f32 * 8.0
                + any_domain_hits.saturating_sub(title_domain_hits) as f32 * 4.5)
                .min(20.0)
        } else {
            0.0
        };

        let highlight_bonus = answer_score as f32 * 0.28;
        let abstract_bonus = if body_text.len() > 80 { 6.0 } else { 0.0 };
        let cred_bonus = art.credibility_score as f32 * 0.10;

        let tier_adjustment: f32 = match tier {
            2 => 0.0,
            1 => {
                if has_domain_expansions {
                    -26.0
                } else {
                    -8.0
                }
            }
            _ => -45.0,
        };

        let raw_relevance = core_score
            + phrase_bonus
            + domain_bonus
            + highlight_bonus
            + abstract_bonus
            + cred_bonus
            + tier_adjustment;

        let relevance = if tier == 0 && has_any_query_terms {
            raw_relevance.round().clamp(0.0, 15.0) as u8
        } else {
            raw_relevance.round().clamp(0.0, 100.0) as u8
        };

        if art.oa_status == AccessStatus::Subscription
            && build_institutional_proxy_url(art.url.as_deref(), art.doi.as_deref(), settings)
                .is_some()
        {
            art.oa_status = AccessStatus::InstitutionalProxy;
        }

        art.auto_highlights = highlights;
        art.relevance_score = relevance;
        art.matched_question = Some(question.to_string());

        let any_signal_hits =
            any_distinctive_hits + any_broad_hits + any_phrase_hits + any_domain_hits;
        scored.push(ScoredArticle {
            article: art,
            tier,
            title_distinctive_hits,
            any_signal_hits,
        });
    }

    if has_any_query_terms {
        let tier2_count = scored.iter().filter(|s| s.tier == 2).count();
        let passing_count = scored.iter().filter(|s| s.tier >= 1).count();

        if passing_count > 0 {
            // Strictly filter out Tier 0 articles (0 distinctive core matches) whenever
            // genuine core-subject matches exist.
            scored.retain(|s| s.tier >= 1);

            // When domain context was expanded (e.g. "kerja assembly" -> manufacturing/mechanical)
            // and we already have strong domain-aligned Tier 2 hits, filter out off-domain Tier 1 hits
            // (e.g. unrelated genome assembly papers).
            if has_domain_expansions && tier2_count >= 8 {
                scored.retain(|s| s.tier == 2);
            }
        } else {
            // Even if no article passed Tier 1+, never keep completely unrelated 0-hit articles.
            scored.retain(|s| s.any_signal_hits > 0);
        }
    }

    match filters.sort_by {
        SortBy::Citations => {
            scored.sort_by(|a, b| {
                b.article
                    .citation_count
                    .cmp(&a.article.citation_count)
                    .then_with(|| b.tier.cmp(&a.tier))
            });
        }
        SortBy::Newest => {
            scored.sort_by(|a, b| {
                b.article
                    .year
                    .unwrap_or(0)
                    .cmp(&a.article.year.unwrap_or(0))
                    .then_with(|| b.tier.cmp(&a.tier))
            });
        }
        SortBy::Relevance => {
            scored.sort_by(|a, b| {
                let a_hl: u16 = if a.article.auto_highlights.is_empty() {
                    0
                } else {
                    10
                };
                let b_hl: u16 = if b.article.auto_highlights.is_empty() {
                    0
                } else {
                    10
                };
                b.tier
                    .cmp(&a.tier)
                    .then_with(|| {
                        (b.article.relevance_score as u16 + b_hl)
                            .cmp(&(a.article.relevance_score as u16 + a_hl))
                    })
                    .then_with(|| b.title_distinctive_hits.cmp(&a.title_distinctive_hits))
                    .then_with(|| b.article.citation_count.cmp(&a.article.citation_count))
            });
        }
    }

    scored.truncate(30);
    scored.into_iter().map(|s| s.article).collect()
}

pub fn run_federated_scholarly_search(
    question: &str,
    filters: &SearchFilters,
    settings: &AccessSettings,
    local_articles: &[JournalArticle],
) -> SearchResponse {
    let started = Instant::now();
    let trimmed_q = question.trim();
    let ctx = analyze_question_context(trimmed_q);
    let extracted_keywords = if !ctx.core_terms.is_empty() {
        ctx.core_terms.clone()
    } else {
        extract_question_keywords(trimmed_q)
    };
    let query_string = if ctx.search_query.is_empty() {
        trimmed_q.to_string()
    } else {
        ctx.search_query.clone()
    };

    let enabled: HashSet<JournalSource> = settings.enabled_sources.iter().copied().collect();
    let mut source_stats: Vec<SourceFetchStat> = Vec::new();
    let mut combined = Vec::new();

    // Run all scholarly API queries in parallel OS threads for maximum speed!
    let results_by_source: Vec<(JournalSource, Result<Vec<JournalArticle>, String>)> =
        thread::scope(|scope| {
            let mut handles = Vec::new();

            if enabled.contains(&JournalSource::OpenAlex) {
                let q = query_string.clone();
                handles.push(scope.spawn(move || {
                    let res = build_client().and_then(|c| search_openalex(&c, &q, settings));
                    (JournalSource::OpenAlex, res)
                }));

                // When the user asked in Indonesian/bilingual with English domain expansions,
                // also query OpenAlex with the clean native subject phrase (no stopwords/meta-words)
                // in parallel so relevant Indonesian papers can surface alongside international ones.
                if let Some(native_q) = ctx.bilingual_native_query.clone() {
                    handles.push(scope.spawn(move || {
                        let res =
                            build_client().and_then(|c| search_openalex(&c, &native_q, settings));
                        (JournalSource::OpenAlex, res)
                    }));
                }
            }
            if enabled.contains(&JournalSource::Crossref) {
                let q = query_string.clone();
                handles.push(scope.spawn(move || {
                    let res = build_client().and_then(|c| search_crossref(&c, &q, settings));
                    (JournalSource::Crossref, res)
                }));
            }
            if enabled.contains(&JournalSource::EuropePmc) {
                let q = query_string.clone();
                handles.push(scope.spawn(move || {
                    let res = build_client().and_then(|c| search_europe_pmc(&c, &q));
                    (JournalSource::EuropePmc, res)
                }));
            }
            if enabled.contains(&JournalSource::Arxiv) {
                let q = query_string.clone();
                handles.push(scope.spawn(move || {
                    let res = build_client().and_then(|c| search_arxiv(&c, &q));
                    (JournalSource::Arxiv, res)
                }));
            }
            if !settings.elsevier_api_key.trim().is_empty() {
                let q = query_string.clone();
                handles.push(scope.spawn(move || {
                    let res =
                        build_client().and_then(|c| search_elsevier_authorized(&c, &q, settings));
                    (JournalSource::Elsevier, res)
                }));
            }
            if !settings.springer_api_key.trim().is_empty() {
                let q = query_string.clone();
                handles.push(scope.spawn(move || {
                    let res =
                        build_client().and_then(|c| search_springer_authorized(&c, &q, settings));
                    (JournalSource::Springer, res)
                }));
            }

            handles
                .into_iter()
                .filter_map(|h| h.join().ok())
                .collect()
        });

    for (src, outcome) in results_by_source {
        match outcome {
            Ok(items) => {
                if let Some(existing) = source_stats.iter_mut().find(|s| s.source == src) {
                    existing.count += items.len();
                    existing.ok = true;
                } else {
                    source_stats.push(SourceFetchStat {
                        source: src,
                        count: items.len(),
                        ok: true,
                        message: None,
                    });
                }
                combined.extend(items);
            }
            Err(err) => {
                if !source_stats.iter().any(|s| s.source == src && s.ok) {
                    if let Some(existing) = source_stats.iter_mut().find(|s| s.source == src) {
                        existing.message = Some(err);
                    } else {
                        source_stats.push(SourceFetchStat {
                            source: src,
                            count: 0,
                            ok: false,
                            message: Some(err),
                        });
                    }
                }
            }
        }
    }

    // Include matching locally imported subscribed PDFs / BibTeX / RIS papers
    if !local_articles.is_empty() && (!ctx.core_terms.is_empty() || !ctx.expanded_domain_terms.is_empty()) {
        let matched_local: Vec<JournalArticle> = local_articles
            .iter()
            .filter(|a| article_matches_local_context(a, &ctx))
            .cloned()
            .collect();
        if !matched_local.is_empty() {
            source_stats.push(SourceFetchStat {
                source: JournalSource::LocalImport,
                count: matched_local.len(),
                ok: true,
                message: None,
            });
            combined.extend(matched_local);
        }
    }

    let mut merged = merge_articles(combined);

    if let Some(y_from) = filters.year_from {
        merged.retain(|a| a.year.map(|y| y >= y_from).unwrap_or(true));
    }
    if let Some(y_to) = filters.year_to {
        merged.retain(|a| a.year.map(|y| y <= y_to).unwrap_or(true));
    }
    if filters.open_access_only {
        merged.retain(|a| {
            matches!(
                a.oa_status,
                AccessStatus::OpenAccess | AccessStatus::GreenOaFound | AccessStatus::LocalFile
            )
        });
    }

    let ranked = score_and_filter_articles(merged, trimmed_q, &ctx, filters, settings);

    SearchResponse {
        question: trimmed_q.to_string(),
        extracted_keywords,
        results: ranked,
        source_stats,
        took_ms: started.elapsed().as_millis(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_article(id: &str, title: &str, abstract_text: &str, concepts: &[&str]) -> JournalArticle {
        JournalArticle {
            id: id.to_string(),
            title: title.to_string(),
            authors: vec!["Test Author".to_string()],
            journal_name: "Test Journal".to_string(),
            publisher: None,
            year: Some(2024),
            published_date: None,
            doi: None,
            url: None,
            pdf_url: None,
            oa_status: AccessStatus::OpenAccess,
            oa_source_note: None,
            abstract_text: abstract_text.to_string(),
            full_text_excerpt: None,
            full_text_sections: Vec::new(),
            full_text_source: None,
            citation_count: 15,
            is_peer_reviewed: true,
            credibility_score: 80,
            credibility_badges: vec!["Peer-Reviewed".to_string()],
            sources: vec![JournalSource::OpenAlex],
            concepts: concepts.iter().map(|s| s.to_string()).collect(),
            auto_highlights: Vec::new(),
            relevance_score: 0,
            matched_question: None,
            local_file_path: None,
        }
    }

    #[test]
    fn filters_corruption_and_hr_papers_and_ranks_mechanical_assembly_first() {
        let q = "definisi kerja assembly dan jenis-jenis nya";
        let ctx = analyze_question_context(q);
        let filters = SearchFilters::default();
        let settings = AccessSettings::default();

        let candidates = vec![
            make_article(
                "bad-corruption",
                "Ragam Korupsi dari Berbagai Definisi: Analisis Jenis dan Bentuknya",
                "Artikel ini membahas definisi korupsi dan jenis-jenisnya di sektor publik secara menyeluruh.",
                &["Law", "Corruption"],
            ),
            make_article(
                "bad-hr",
                "Pengaruh Lingkungan Kerja Terhadap Motivasi dan Kinerja Karyawan",
                "Lingkungan kerja yang baik dapat meningkatkan produktivitas kerja secara signifikan.",
                &["Human Resources", "Management"],
            ),
            make_article(
                "off-domain-bio",
                "De Novo Genome Assembly of Tropical Rice Cultivars",
                "Long-read sequencing improves genome assembly contiguity and gene annotation accuracy.",
                &["Genomics", "Bioinformatics"],
            ),
            make_article(
                "good-eng",
                "Mechanical Assembly Systems in Manufacturing: Definition and Classification",
                "Mechanical assembly is defined as the process of joining parts into a finished product. Assembly systems are classified into manual assembly, semi-automated assembly, and robotic assembly lines.",
                &["Mechanical Engineering", "Manufacturing", "Assembly line"],
            ),
            make_article(
                "good-id",
                "Analisis Proses Kerja Assembly dan Jenis Perakitan pada Industri Manufaktur",
                "Kerja assembly merupakan proses perakitan komponen mekanik yang terdiri dari perakitan manual dan otomatis pada lini produksi.",
                &["Manufacturing", "Perakitan"],
            ),
        ];

        let ranked = score_and_filter_articles(candidates, q, &ctx, &filters, &settings);

        // Corruption & HR papers must be completely filtered out!
        assert!(
            !ranked.iter().any(|a| a.id == "bad-corruption"),
            "Corruption paper must be filtered out"
        );
        assert!(
            !ranked.iter().any(|a| a.id == "bad-hr"),
            "HR paper matching only 'kerja' must be filtered out"
        );

        // Both manufacturing/mechanical assembly papers must rank above the off-domain genome assembly paper!
        assert!(ranked.len() >= 2);
        let top_two_ids: Vec<&str> = ranked.iter().take(2).map(|a| a.id.as_str()).collect();
        assert!(top_two_ids.contains(&"good-eng"), "Expected good-eng in top 2, got {:?}", top_two_ids);
        assert!(top_two_ids.contains(&"good-id"), "Expected good-id in top 2, got {:?}", top_two_ids);

        // Verify highlights on top papers are non-empty and never mention stopwords
        for art in ranked.iter().take(2) {
            assert!(!art.auto_highlights.is_empty(), "Expected highlights on {}", art.id);
            for hl in &art.auto_highlights {
                assert!(!hl.reason.contains(" dan"));
                assert!(!hl.reason.contains(" nya"));
            }
        }
    }

    #[test]
    fn ranks_ppc_production_planning_above_advertising_and_medical() {
        let q = "Apa definisi dari ppc.";
        let ctx = analyze_question_context(q);
        let filters = SearchFilters::default();
        let settings = AccessSettings::default();

        let candidates = vec![
            make_article(
                "off-ads",
                "Pay-Per-Click (PPC) Advertising Optimization in Digital Marketing",
                "PPC campaigns are evaluated by click-through rates and cost per acquisition.",
                &["Marketing", "Advertising"],
            ),
            make_article(
                "off-med",
                "Postoperative Pulmonary Complications (PPC) After Thoracic Surgery",
                "The incidence of PPC was significantly reduced in patients receiving physiotherapy.",
                &["Medicine", "Surgery"],
            ),
            make_article(
                "good-ppc-en",
                "Production Planning and Control (PPC) in Modern Manufacturing Systems",
                "Production planning and control (PPC) is defined as the coordination of manufacturing processes, inventory control, and shop-floor scheduling.",
                &["Manufacturing", "Production planning"],
            ),
            make_article(
                "good-ppc-id",
                "Analisis Sistem Perencanaan dan Pengendalian Produksi (PPC) di Industri Manufaktur",
                "PPC merupakan perencanaan dan pengendalian produksi untuk menjaga efisiensi kapasitas pabrik dan persediaan.",
                &["Teknik Industri", "Manufaktur"],
            ),
        ];

        let ranked = score_and_filter_articles(candidates, q, &ctx, &filters, &settings);
        assert!(ranked.len() >= 2);
        let top_two: Vec<&str> = ranked.iter().take(2).map(|a| a.id.as_str()).collect();
        assert!(top_two.contains(&"good-ppc-en"), "Expected good-ppc-en in top 2, got {:?}", top_two);
        assert!(top_two.contains(&"good-ppc-id"), "Expected good-ppc-id in top 2, got {:?}", top_two);
    }

    #[test]
    fn reconstruct_openalex_abstract_handles_utf8_and_huge_positions_safely() {
        let valid = serde_json::json!({
            "Production": [0],
            "planning": [1],
            "–": [2],
            "PPC": [3],
            "±0.5°C": [4]
        });
        assert_eq!(
            reconstruct_openalex_abstract(Some(&valid)),
            "Production planning – PPC ±0.5°C"
        );

        let huge = serde_json::json!({
            "overflow": [u64::MAX]
        });
        assert_eq!(reconstruct_openalex_abstract(Some(&huge)), "");
        assert_eq!(reconstruct_openalex_abstract(None), "");
    }
}
