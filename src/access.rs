use crate::models::{AccessSettings, UnpaywallResolution};
use reqwest::blocking::Client;
use serde::Deserialize;
use std::time::Duration;

pub fn normalize_doi(raw: &str) -> String {
    let trimmed = raw.trim();
    for prefix in [
        "https://doi.org/",
        "http://doi.org/",
        "https://dx.doi.org/",
        "http://dx.doi.org/",
        "doi:",
        "DOI:",
    ] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            return rest.trim().to_string();
        }
    }
    trimmed.to_string()
}

pub fn build_institutional_proxy_url(
    target_url: Option<&str>,
    doi: Option<&str>,
    settings: &AccessSettings,
) -> Option<String> {
    let prefix = settings.institutional_proxy_prefix.trim();
    if prefix.is_empty() {
        return None;
    }
    let destination = if let Some(u) = target_url.filter(|s| !s.trim().is_empty()) {
        u.to_string()
    } else if let Some(d) = doi.filter(|s| !s.trim().is_empty()) {
        format!("https://doi.org/{}", normalize_doi(d))
    } else {
        return None;
    };

    let encoded = urlencoding::encode(&destination);
    if prefix.contains("{url}") {
        Some(prefix.replace("{url}", &encoded))
    } else if prefix.ends_with('=') || prefix.ends_with('?') || prefix.ends_with('/') {
        Some(format!("{prefix}{encoded}"))
    } else {
        Some(format!("{prefix}?url={encoded}"))
    }
}

pub fn build_openurl_resolver_link(
    doi: Option<&str>,
    settings: &AccessSettings,
) -> Option<String> {
    let base = settings.openurl_resolver_base.trim();
    let doi_str = doi.map(normalize_doi).filter(|d| !d.is_empty())?;
    if base.is_empty() {
        return None;
    }
    let sep = if base.contains('?') { '&' } else { '?' };
    Some(format!(
        "{base}{sep}ctx_ver=Z39.88-2004&rft_val_fmt=info:ofi/fmt:kev:mtx:journal&rft_id=info:doi/{}",
        urlencoding::encode(&doi_str)
    ))
}

#[derive(Debug, Deserialize)]
struct UnpaywallLocation {
    url_for_pdf: Option<String>,
    url_for_landing_page: Option<String>,
    url: Option<String>,
    host_type: Option<String>,
    license: Option<String>,
    version: Option<String>,
}

#[derive(Debug, Deserialize)]
struct UnpaywallApiResp {
    is_oa: Option<bool>,
    oa_status: Option<String>,
    best_oa_location: Option<UnpaywallLocation>,
    #[serde(default)]
    oa_locations: Vec<UnpaywallLocation>,
}

#[derive(Debug, Deserialize)]
struct OpenAlexSourceInfo {
    display_name: Option<String>,
    #[serde(rename = "type")]
    source_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenAlexLocation {
    is_oa: Option<bool>,
    pdf_url: Option<String>,
    landing_page_url: Option<String>,
    license: Option<String>,
    version: Option<String>,
    source: Option<OpenAlexSourceInfo>,
}

#[derive(Debug, Deserialize)]
struct OpenAlexOpenAccess {
    is_oa: Option<bool>,
    oa_status: Option<String>,
    oa_url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct OpenAlexWorkResp {
    open_access: Option<OpenAlexOpenAccess>,
    best_oa_location: Option<OpenAlexLocation>,
    #[serde(default)]
    locations: Vec<OpenAlexLocation>,
}

#[derive(Debug, Deserialize)]
struct SemanticScholarOaPdf {
    url: Option<String>,
    status: Option<String>,
    license: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SemanticScholarExternalIds {
    #[serde(rename = "PubMedCentral")]
    pub_med_central: Option<String>,
    #[serde(rename = "ArXiv")]
    arxiv: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SemanticScholarPaperResp {
    url: Option<String>,
    #[serde(rename = "openAccessPdf")]
    open_access_pdf: Option<SemanticScholarOaPdf>,
    #[serde(rename = "externalIds")]
    external_ids: Option<SemanticScholarExternalIds>,
}

#[derive(Debug, Deserialize)]
struct EuropePmcFullTextUrl {
    availability: Option<String>,
    #[serde(rename = "availabilityCode")]
    availability_code: Option<String>,
    #[serde(rename = "documentStyle")]
    document_style: Option<String>,
    site: Option<String>,
    url: Option<String>,
}

#[derive(Debug, Deserialize)]
struct EuropePmcFullTextUrlList {
    #[serde(rename = "fullTextUrl", default)]
    full_text_url: Vec<EuropePmcFullTextUrl>,
}

#[derive(Debug, Deserialize)]
struct EuropePmcResultItem {
    pmcid: Option<String>,
    #[serde(rename = "isOpenAccess")]
    is_open_access: Option<String>,
    #[serde(rename = "fullTextUrlList")]
    full_text_url_list: Option<EuropePmcFullTextUrlList>,
}

#[derive(Debug, Deserialize)]
struct EuropePmcResultList {
    #[serde(default)]
    result: Vec<EuropePmcResultItem>,
}

#[derive(Debug, Deserialize)]
struct EuropePmcSearchResp {
    #[serde(rename = "resultList")]
    result_list: Option<EuropePmcResultList>,
}

#[derive(Debug, Default, Clone)]
struct UnpaywallFinding {
    is_oa: bool,
    oa_status: Option<String>,
    pdf_url: Option<String>,
    landing_url: Option<String>,
    host_type: Option<String>,
    license: Option<String>,
    version: Option<String>,
    extra_oa_links: Vec<(String, String)>,
    reachable: bool,
}

#[derive(Debug, Default, Clone)]
struct OpenAlexFinding {
    is_oa: bool,
    oa_status: Option<String>,
    pdf_url: Option<String>,
    landing_url: Option<String>,
    host_type: Option<String>,
    license: Option<String>,
    version: Option<String>,
    extra_oa_links: Vec<(String, String)>,
    reachable: bool,
}

#[derive(Debug, Default, Clone)]
struct SemanticScholarFinding {
    open_access_pdf_url: Option<String>,
    paper_url: Option<String>,
    pmcid: Option<String>,
    arxiv_id: Option<String>,
    license: Option<String>,
    reachable: bool,
}

#[derive(Debug, Default, Clone)]
struct EuropePmcFinding {
    is_oa: bool,
    pmcid: Option<String>,
    pdf_url: Option<String>,
    landing_url: Option<String>,
    extra_oa_links: Vec<(String, String)>,
    reachable: bool,
}

fn clean_http_url(raw: Option<String>) -> Option<String> {
    let url = raw?.trim().to_string();
    if url.starts_with("http://") || url.starts_with("https://") {
        Some(url)
    } else {
        None
    }
}

fn clean_non_empty(raw: Option<String>) -> Option<String> {
    raw.map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn encode_doi_path(doi: &str) -> String {
    urlencoding::encode(doi).replace("%2F", "/")
}

fn normalize_pmcid(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let digits = if trimmed.len() >= 3 && trimmed[..3].eq_ignore_ascii_case("PMC") {
        &trimmed[3..]
    } else {
        trimmed
    };
    if !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()) {
        Some(format!("PMC{digits}"))
    } else {
        None
    }
}

fn normalize_arxiv_id(raw: &str) -> Option<String> {
    let mut s = raw.trim();
    for prefix in [
        "arXiv:",
        "arxiv:",
        "ARXIV:",
        "https://arxiv.org/abs/",
        "http://arxiv.org/abs/",
        "https://arxiv.org/pdf/",
        "http://arxiv.org/pdf/",
    ] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.trim();
            break;
        }
    }
    s = s.trim_end_matches(".pdf").trim();
    if s.is_empty() || s.chars().any(char::is_whitespace) {
        None
    } else {
        Some(s.to_string())
    }
}

fn looks_like_pdf_url(url: &str) -> bool {
    let lower = url.to_lowercase();
    lower.ends_with(".pdf")
        || lower.contains(".pdf?")
        || lower.contains("/pdf/")
        || lower.contains("pdf=render")
}

fn parse_unpaywall_resp(data: UnpaywallApiResp) -> UnpaywallFinding {
    let best = data.best_oa_location;
    let mut pdf_url = best.as_ref().and_then(|l| clean_http_url(l.url_for_pdf.clone()));
    let mut landing_url = best.as_ref().and_then(|l| {
        clean_http_url(l.url_for_landing_page.clone())
            .or_else(|| clean_http_url(l.url.clone()))
    });
    let host_type = best.as_ref().and_then(|l| clean_non_empty(l.host_type.clone()));
    let license = best.as_ref().and_then(|l| clean_non_empty(l.license.clone()));
    let version = best.as_ref().and_then(|l| clean_non_empty(l.version.clone()));

    let mut extra_oa_links = Vec::new();
    for loc in &data.oa_locations {
        if let Some(pdf) = clean_http_url(loc.url_for_pdf.clone()) {
            if pdf_url.is_none() {
                pdf_url = Some(pdf);
            } else if pdf_url.as_deref() != Some(pdf.as_str()) {
                extra_oa_links.push(("Unpaywall Repository PDF".to_string(), pdf));
            }
        }
        if let Some(land) = clean_http_url(loc.url_for_landing_page.clone())
            .or_else(|| clean_http_url(loc.url.clone()))
        {
            if landing_url.is_none() {
                landing_url = Some(land);
            } else if landing_url.as_deref() != Some(land.as_str()) {
                extra_oa_links.push(("Unpaywall Repository Copy".to_string(), land));
            }
        }
    }

    let is_oa = data.is_oa.unwrap_or(false) && (pdf_url.is_some() || landing_url.is_some());
    UnpaywallFinding {
        is_oa,
        oa_status: clean_non_empty(data.oa_status),
        pdf_url,
        landing_url,
        host_type,
        license,
        version,
        extra_oa_links,
        reachable: true,
    }
}

fn fetch_unpaywall(client: &Client, doi: &str, email: &str) -> UnpaywallFinding {
    let endpoint = format!(
        "https://api.unpaywall.org/v2/{}?email={}",
        urlencoding::encode(doi),
        urlencoding::encode(email)
    );
    match client.get(&endpoint).send() {
        Ok(resp) => {
            if !resp.status().is_success() {
                return UnpaywallFinding {
                    reachable: true,
                    ..Default::default()
                };
            }
            match resp.json::<UnpaywallApiResp>() {
                Ok(data) => parse_unpaywall_resp(data),
                Err(_) => UnpaywallFinding {
                    reachable: true,
                    ..Default::default()
                },
            }
        }
        Err(_) => UnpaywallFinding::default(),
    }
}

fn parse_openalex_resp(data: OpenAlexWorkResp) -> OpenAlexFinding {
    let mut pdf_url: Option<String> = None;
    let mut landing_url: Option<String> = None;
    let mut host_type: Option<String> = None;
    let mut license: Option<String> = None;
    let mut version: Option<String> = None;
    let mut extra_oa_links: Vec<(String, String)> = Vec::new();

    if let Some(best) = data.best_oa_location {
        if best.is_oa != Some(false) {
            pdf_url = clean_http_url(best.pdf_url);
            landing_url = clean_http_url(best.landing_page_url);
            license = clean_non_empty(best.license);
            version = clean_non_empty(best.version);
            host_type = best
                .source
                .as_ref()
                .and_then(|s| clean_non_empty(s.source_type.clone()));
        }
    }

    for loc in data.locations {
        if !loc.is_oa.unwrap_or(false) {
            continue;
        }
        let source_name = loc
            .source
            .as_ref()
            .and_then(|s| clean_non_empty(s.display_name.clone()));
        let loc_host_type = loc
            .source
            .as_ref()
            .and_then(|s| clean_non_empty(s.source_type.clone()));

        if let Some(pdf) = clean_http_url(loc.pdf_url) {
            if pdf_url.is_none() {
                pdf_url = Some(pdf);
                if host_type.is_none() {
                    host_type = loc_host_type.clone();
                }
                if license.is_none() {
                    license = clean_non_empty(loc.license.clone());
                }
                if version.is_none() {
                    version = clean_non_empty(loc.version.clone());
                }
            } else if pdf_url.as_deref() != Some(pdf.as_str()) {
                let label = match &source_name {
                    Some(name) => format!("OpenAlex Repository PDF ({name})"),
                    None => "OpenAlex Repository PDF".to_string(),
                };
                extra_oa_links.push((label, pdf));
            }
        }

        if let Some(land) = clean_http_url(loc.landing_page_url) {
            if landing_url.is_none() {
                landing_url = Some(land);
                if host_type.is_none() {
                    host_type = loc_host_type;
                }
                if license.is_none() {
                    license = clean_non_empty(loc.license);
                }
                if version.is_none() {
                    version = clean_non_empty(loc.version);
                }
            } else if landing_url.as_deref() != Some(land.as_str()) {
                let label = match &source_name {
                    Some(name) => format!("OpenAlex OA Copy ({name})"),
                    None => "OpenAlex OA Repository".to_string(),
                };
                extra_oa_links.push((label, land));
            }
        }
    }

    let oa_status = data
        .open_access
        .as_ref()
        .and_then(|oa| clean_non_empty(oa.oa_status.clone()));

    if let Some(oa) = data.open_access.as_ref() {
        if oa.is_oa != Some(false) {
            if let Some(oa_url) = clean_http_url(oa.oa_url.clone()) {
                if looks_like_pdf_url(&oa_url) {
                    if pdf_url.is_none() {
                        pdf_url = Some(oa_url);
                    } else if pdf_url.as_deref() != Some(oa_url.as_str()) {
                        extra_oa_links.push(("OpenAlex OA PDF".to_string(), oa_url));
                    }
                } else if landing_url.is_none() {
                    landing_url = Some(oa_url);
                } else if landing_url.as_deref() != Some(oa_url.as_str()) {
                    extra_oa_links.push(("OpenAlex OA Landing Page".to_string(), oa_url));
                }
            }
        }
    }

    let is_oa = pdf_url.is_some() || landing_url.is_some();
    OpenAlexFinding {
        is_oa,
        oa_status,
        pdf_url,
        landing_url,
        host_type,
        license,
        version,
        extra_oa_links,
        reachable: true,
    }
}

fn fetch_openalex(client: &Client, doi: &str, email: &str) -> OpenAlexFinding {
    let endpoint = format!(
        "https://api.openalex.org/works/https://doi.org/{}?mailto={}",
        encode_doi_path(doi),
        urlencoding::encode(email)
    );
    match client.get(&endpoint).send() {
        Ok(resp) => {
            if !resp.status().is_success() {
                return OpenAlexFinding {
                    reachable: true,
                    ..Default::default()
                };
            }
            match resp.json::<OpenAlexWorkResp>() {
                Ok(data) => parse_openalex_resp(data),
                Err(_) => OpenAlexFinding {
                    reachable: true,
                    ..Default::default()
                },
            }
        }
        Err(_) => OpenAlexFinding::default(),
    }
}

fn parse_semantic_scholar_resp(data: SemanticScholarPaperResp) -> SemanticScholarFinding {
    let paper_url = clean_http_url(data.url);
    let (open_access_pdf_url, license) = match data.open_access_pdf {
        Some(oa_pdf) => {
            let is_closed = oa_pdf
                .status
                .as_deref()
                .map(|s| s.eq_ignore_ascii_case("closed"))
                .unwrap_or(false);
            if is_closed {
                (None, None)
            } else {
                (clean_http_url(oa_pdf.url), clean_non_empty(oa_pdf.license))
            }
        }
        None => (None, None),
    };

    let (pmcid, arxiv_id) = match data.external_ids {
        Some(ext) => (
            ext.pub_med_central.as_deref().and_then(normalize_pmcid),
            ext.arxiv.as_deref().and_then(normalize_arxiv_id),
        ),
        None => (None, None),
    };

    SemanticScholarFinding {
        open_access_pdf_url,
        paper_url,
        pmcid,
        arxiv_id,
        license,
        reachable: true,
    }
}

fn fetch_semantic_scholar(client: &Client, doi: &str) -> SemanticScholarFinding {
    let endpoint = format!(
        "https://api.semanticscholar.org/graph/v1/paper/DOI:{}?fields=openAccessPdf,url,externalIds",
        encode_doi_path(doi)
    );
    match client.get(&endpoint).send() {
        Ok(resp) => {
            if !resp.status().is_success() {
                return SemanticScholarFinding {
                    reachable: true,
                    ..Default::default()
                };
            }
            match resp.json::<SemanticScholarPaperResp>() {
                Ok(data) => parse_semantic_scholar_resp(data),
                Err(_) => SemanticScholarFinding {
                    reachable: true,
                    ..Default::default()
                },
            }
        }
        Err(_) => SemanticScholarFinding::default(),
    }
}

fn parse_europe_pmc_resp(data: EuropePmcSearchResp) -> EuropePmcFinding {
    let Some(item) = data
        .result_list
        .and_then(|rl| rl.result.into_iter().next())
    else {
        return EuropePmcFinding {
            reachable: true,
            ..Default::default()
        };
    };

    let pmcid = item.pmcid.as_deref().and_then(normalize_pmcid);
    let is_oa_flag = item
        .is_open_access
        .as_deref()
        .map(|s| s.eq_ignore_ascii_case("Y"))
        .unwrap_or(false);

    let mut pdf_url: Option<String> = None;
    let mut landing_url: Option<String> = None;
    let mut extra_oa_links: Vec<(String, String)> = Vec::new();

    if let Some(url_list) = item.full_text_url_list {
        for entry in url_list.full_text_url {
            let code_ok = entry
                .availability_code
                .as_deref()
                .map(|c| c.eq_ignore_ascii_case("OA") || c.eq_ignore_ascii_case("F"))
                .unwrap_or(false);
            let avail_ok = entry
                .availability
                .as_deref()
                .map(|a| {
                    let lower = a.to_lowercase();
                    lower.contains("open access") || lower.contains("free")
                })
                .unwrap_or(false);

            if !code_ok && !avail_ok {
                continue;
            }
            let Some(url) = clean_http_url(entry.url) else {
                continue;
            };
            let style = entry.document_style.as_deref().unwrap_or("").to_lowercase();
            let site = clean_non_empty(entry.site);

            if style == "pdf" || looks_like_pdf_url(&url) {
                if pdf_url.is_none() {
                    pdf_url = Some(url);
                } else if pdf_url.as_deref() != Some(url.as_str()) {
                    let label = match site {
                        Some(s) => format!("Europe PMC PDF ({s})"),
                        None => "Europe PMC Open Access PDF".to_string(),
                    };
                    extra_oa_links.push((label, url));
                }
            } else if landing_url.is_none() {
                landing_url = Some(url);
            } else if landing_url.as_deref() != Some(url.as_str()) {
                let label = match site {
                    Some(s) => format!("Europe PMC OA Link ({s})"),
                    None => "Europe PMC OA Link".to_string(),
                };
                extra_oa_links.push((label, url));
            }
        }
    }

    if let Some(ref pmc) = pmcid {
        let pmc_page = format!("https://europepmc.org/article/PMC/{pmc}");
        let pmc_pdf = format!("https://europepmc.org/articles/{pmc}?pdf=render");
        if is_oa_flag {
            if pdf_url.is_none() {
                pdf_url = Some(pmc_pdf);
            }
            if landing_url.is_none() {
                landing_url = Some(pmc_page);
            } else if landing_url.as_deref() != Some(pmc_page.as_str()) {
                extra_oa_links.push((format!("Europe PMC ({pmc})"), pmc_page));
            }
        } else if pdf_url.is_some() && landing_url.is_none() {
            landing_url = Some(pmc_page);
        }
    }

    let is_oa = is_oa_flag || pdf_url.is_some() || landing_url.is_some();
    EuropePmcFinding {
        is_oa,
        pmcid,
        pdf_url,
        landing_url,
        extra_oa_links,
        reachable: true,
    }
}

fn fetch_europe_pmc(client: &Client, doi: &str) -> EuropePmcFinding {
    let query = format!("DOI:\"{doi}\"");
    let endpoint = format!(
        "https://www.ebi.ac.uk/europepmc/webservices/rest/search?query={}&format=json&resultType=core&pageSize=1",
        urlencoding::encode(&query)
    );
    match client.get(&endpoint).send() {
        Ok(resp) => {
            if !resp.status().is_success() {
                return EuropePmcFinding {
                    reachable: true,
                    ..Default::default()
                };
            }
            match resp.json::<EuropePmcSearchResp>() {
                Ok(data) => parse_europe_pmc_resp(data),
                Err(_) => EuropePmcFinding {
                    reachable: true,
                    ..Default::default()
                },
            }
        }
        Err(_) => EuropePmcFinding::default(),
    }
}

fn push_unique_link(links: &mut Vec<(String, String)>, label: impl Into<String>, url: impl Into<String>) {
    let url_str = url.into().trim().to_string();
    if url_str.is_empty() {
        return;
    }
    if !links.iter().any(|(_, existing)| existing == &url_str) {
        links.push((label.into(), url_str));
    }
}

fn build_standard_discovery_links(
    doi: &str,
    s2_paper_url: Option<&str>,
    links: &mut Vec<(String, String)>,
) {
    if doi.is_empty() {
        return;
    }
    let encoded_doi = urlencoding::encode(doi);
    push_unique_link(
        links,
        "Google Scholar (All Legal Versions)",
        format!("https://scholar.google.com/scholar?q={encoded_doi}"),
    );
    push_unique_link(
        links,
        "CORE Open Repository Search",
        format!("https://core.ac.uk/search?q={encoded_doi}"),
    );
    let s2_url = s2_paper_url
        .map(str::to_string)
        .unwrap_or_else(|| format!("https://www.semanticscholar.org/search?q={encoded_doi}"));
    push_unique_link(links, "Semantic Scholar Paper Page", s2_url);
    push_unique_link(
        links,
        "Perpusnas RI e-Resources (Free ID Library)",
        "https://e-resources.perpusnas.go.id/",
    );
}

fn merge_resolution_sources(
    doi: String,
    doi_url: Option<String>,
    institutional_proxy_url: Option<String>,
    openurl_resolver_url: Option<String>,
    unpaywall: UnpaywallFinding,
    openalex: OpenAlexFinding,
    s2: SemanticScholarFinding,
    europe_pmc: EuropePmcFinding,
) -> UnpaywallResolution {
    let arxiv_pdf_url = s2
        .arxiv_id
        .as_ref()
        .map(|id| format!("https://arxiv.org/pdf/{id}.pdf"));
    let arxiv_abs_url = s2
        .arxiv_id
        .as_ref()
        .map(|id| format!("https://arxiv.org/abs/{id}"));

    let pmcid = europe_pmc.pmcid.clone().or_else(|| s2.pmcid.clone());

    // Priority order for best legal PDF URL:
    // Unpaywall PDF -> Europe PMC OA PDF -> arXiv PDF -> Semantic Scholar openAccessPdf -> OpenAlex location PDF
    let best_pdf_url = unpaywall
        .pdf_url
        .clone()
        .or_else(|| europe_pmc.pdf_url.clone())
        .or_else(|| arxiv_pdf_url.clone())
        .or_else(|| s2.open_access_pdf_url.clone())
        .or_else(|| openalex.pdf_url.clone());

    // Priority order for best legal landing URL:
    // Unpaywall OA landing -> Europe PMC PMC page -> OpenAlex OA landing -> DOI URL
    let best_landing_url = unpaywall
        .landing_url
        .clone()
        .or_else(|| europe_pmc.landing_url.clone())
        .or_else(|| openalex.landing_url.clone())
        .or(doi_url);

    let unpaywall_hit = unpaywall.is_oa;
    let epmc_hit = europe_pmc.is_oa;
    let arxiv_hit = arxiv_pdf_url.is_some();
    let s2_hit = s2.open_access_pdf_url.is_some();
    let openalex_hit = openalex.is_oa;

    let is_oa = unpaywall_hit || epmc_hit || arxiv_hit || s2_hit || openalex_hit;

    let mut hit_names: Vec<&str> = Vec::new();
    if unpaywall_hit {
        hit_names.push("Unpaywall");
    }
    if epmc_hit {
        hit_names.push("Europe PMC");
    }
    if arxiv_hit {
        hit_names.push("arXiv");
    }
    if s2_hit {
        hit_names.push("Semantic Scholar");
    }
    if openalex_hit {
        hit_names.push("OpenAlex");
    }

    let resolved_via = match hit_names.len() {
        0 => None,
        1 => Some(match hit_names[0] {
            "Unpaywall" => "Unpaywall".to_string(),
            "Europe PMC" => "Europe PMC".to_string(),
            "arXiv" => "arXiv (via Semantic Scholar)".to_string(),
            "Semantic Scholar" => "Semantic Scholar (Legal OA PDF)".to_string(),
            "OpenAlex" => {
                if openalex.host_type.as_deref() == Some("repository") {
                    "OpenAlex Repository".to_string()
                } else {
                    "OpenAlex Open Access".to_string()
                }
            }
            other => other.to_string(),
        }),
        _ => Some(hit_names.join(" + ")),
    };

    let any_reachable = unpaywall.reachable
        || openalex.reachable
        || s2.reachable
        || europe_pmc.reachable;

    let oa_status_label = if unpaywall_hit {
        match unpaywall.oa_status.as_deref() {
            Some("gold") => "Gold Open Access (Publisher OA)".to_string(),
            Some("green") => {
                "Green Open Access (Legal Repository / Accepted Manuscript)".to_string()
            }
            Some("hybrid") => {
                "Hybrid Open Access (Open License in Subscription Journal)".to_string()
            }
            Some("bronze") => "Bronze Open Access (Free to Read on Publisher Site)".to_string(),
            _ => "Open Access Available".to_string(),
        }
    } else if is_oa {
        if epmc_hit {
            match &pmcid {
                Some(pmc) => format!("Open Access Available via Europe PMC ({pmc})"),
                None => "Open Access Available via Europe PMC".to_string(),
            }
        } else if arxiv_hit {
            "Open Access Preprint Available (arXiv)".to_string()
        } else if s2_hit {
            "Legal Open Access PDF Available (Semantic Scholar)".to_string()
        } else {
            match openalex.oa_status.as_deref() {
                Some("gold") => "Gold Open Access (via OpenAlex)".to_string(),
                Some("green") => "Green Open Access (OpenAlex Repository)".to_string(),
                Some("hybrid") => "Hybrid Open Access (via OpenAlex)".to_string(),
                Some("bronze") => "Bronze Open Access (via OpenAlex)".to_string(),
                _ => "Legal Open Access Available (OpenAlex Repository)".to_string(),
            }
        }
    } else if !any_reachable {
        "Offline or scholarly OA APIs unreachable — open via Publisher DOI or Institutional Proxy"
            .to_string()
    } else {
        "Paid / Subscription Journal — No free OA copy found across Unpaywall, OpenAlex, Semantic Scholar, or Europe PMC"
            .to_string()
    };

    let host_type = unpaywall
        .host_type
        .or(openalex.host_type)
        .or_else(|| {
            if epmc_hit || arxiv_hit || s2_hit {
                Some("repository".to_string())
            } else {
                None
            }
        });
    let license = unpaywall.license.or(openalex.license).or(s2.license);
    let version = unpaywall.version.or(openalex.version);

    // Collect additional legal OA PDFs / repository links, deduplicated
    let mut alternative_links: Vec<(String, String)> = Vec::new();
    let best_pdf_ref = best_pdf_url.as_deref();
    let best_land_ref = best_landing_url.as_deref();

    if let Some(ref url) = europe_pmc.pdf_url {
        if Some(url.as_str()) != best_pdf_ref {
            push_unique_link(&mut alternative_links, "Europe PMC Open Access PDF", url);
        }
    }
    if let Some(ref url) = europe_pmc.landing_url {
        if Some(url.as_str()) != best_land_ref {
            let label = match &pmcid {
                Some(pmc) => format!("Europe PMC Full Text ({pmc})"),
                None => "Europe PMC Full Text".to_string(),
            };
            push_unique_link(&mut alternative_links, label, url);
        }
    } else if let Some(ref pmc) = pmcid {
        push_unique_link(
            &mut alternative_links,
            format!("Europe PMC Article ({pmc})"),
            format!("https://europepmc.org/article/PMC/{pmc}"),
        );
    }

    if let Some(ref url) = arxiv_pdf_url {
        if Some(url.as_str()) != best_pdf_ref {
            push_unique_link(&mut alternative_links, "arXiv Legal PDF", url);
        }
    }
    if let Some(ref url) = arxiv_abs_url {
        push_unique_link(&mut alternative_links, "arXiv Preprint Page", url);
    }

    if let Some(ref url) = s2.open_access_pdf_url {
        if Some(url.as_str()) != best_pdf_ref {
            push_unique_link(
                &mut alternative_links,
                "Semantic Scholar Legal OA PDF",
                url,
            );
        }
    }

    if let Some(ref url) = openalex.pdf_url {
        if Some(url.as_str()) != best_pdf_ref {
            push_unique_link(&mut alternative_links, "OpenAlex Repository PDF", url);
        }
    }
    if let Some(ref url) = openalex.landing_url {
        if Some(url.as_str()) != best_land_ref {
            push_unique_link(&mut alternative_links, "OpenAlex OA Repository Page", url);
        }
    }

    let mut extra_count = 0usize;
    for (label, url) in unpaywall
        .extra_oa_links
        .into_iter()
        .chain(europe_pmc.extra_oa_links)
        .chain(openalex.extra_oa_links)
    {
        if extra_count >= 4 {
            break;
        }
        if Some(url.as_str()) == best_pdf_ref || Some(url.as_str()) == best_land_ref {
            continue;
        }
        let before = alternative_links.len();
        push_unique_link(&mut alternative_links, label, url);
        if alternative_links.len() > before {
            extra_count += 1;
        }
    }

    build_standard_discovery_links(&doi, s2.paper_url.as_deref(), &mut alternative_links);

    UnpaywallResolution {
        doi,
        is_oa,
        oa_status_label,
        resolved_via,
        best_pdf_url,
        best_landing_url,
        pmcid,
        host_type,
        license,
        version,
        institutional_proxy_url,
        openurl_resolver_url,
        alternative_links,
    }
}

/// Resolves legal Open Access versions of DOIs in parallel across 4 documented,
/// public scholarly APIs (Unpaywall, OpenAlex, Semantic Scholar, and Europe PMC)
/// and constructs sanctioned institutional EZproxy / OpenURL links configured by the user.
pub fn resolve_legitimate_journal_access(
    raw_doi: &str,
    settings: &AccessSettings,
) -> UnpaywallResolution {
    let doi = normalize_doi(raw_doi);
    let doi_url = if doi.is_empty() {
        None
    } else {
        Some(format!("https://doi.org/{doi}"))
    };
    let institutional_proxy_url =
        build_institutional_proxy_url(doi_url.as_deref(), Some(&doi), settings);
    let openurl_resolver_url = build_openurl_resolver_link(Some(&doi), settings);

    if doi.is_empty() {
        return UnpaywallResolution {
            doi,
            is_oa: false,
            oa_status_label: "No DOI available for this record".to_string(),
            resolved_via: None,
            best_pdf_url: None,
            best_landing_url: None,
            pmcid: None,
            host_type: None,
            license: None,
            version: None,
            institutional_proxy_url,
            openurl_resolver_url,
            alternative_links: Vec::new(),
        };
    }

    let email = if settings.unpaywall_email.trim().is_empty() {
        "researcher@citelens.local"
    } else {
        settings.unpaywall_email.trim()
    };

    let client = match Client::builder()
        .connect_timeout(Duration::from_secs(4))
        .timeout(Duration::from_secs(8))
        .user_agent("CiteLensDesktop/1.0 (https://citelens.local)")
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            let mut alternative_links = Vec::new();
            build_standard_discovery_links(&doi, None, &mut alternative_links);
            return UnpaywallResolution {
                doi,
                is_oa: false,
                oa_status_label: format!("HTTP client error: {e}"),
                resolved_via: None,
                best_pdf_url: None,
                best_landing_url: doi_url,
                pmcid: None,
                host_type: None,
                license: None,
                version: None,
                institutional_proxy_url,
                openurl_resolver_url,
                alternative_links,
            };
        }
    };

    let (unpaywall, openalex, s2, europe_pmc) = std::thread::scope(|s| {
        let h_unpaywall = s.spawn(|| fetch_unpaywall(&client, &doi, email));
        let h_openalex = s.spawn(|| fetch_openalex(&client, &doi, email));
        let h_s2 = s.spawn(|| fetch_semantic_scholar(&client, &doi));
        let h_epmc = s.spawn(|| fetch_europe_pmc(&client, &doi));

        (
            h_unpaywall.join().unwrap_or_default(),
            h_openalex.join().unwrap_or_default(),
            h_s2.join().unwrap_or_default(),
            h_epmc.join().unwrap_or_default(),
        )
    });

    merge_resolution_sources(
        doi,
        doi_url,
        institutional_proxy_url,
        openurl_resolver_url,
        unpaywall,
        openalex,
        s2,
        europe_pmc,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_doi_pmcid_and_arxiv_ids() {
        assert_eq!(normalize_doi("https://doi.org/10.1038/nature12373"), "10.1038/nature12373");
        assert_eq!(normalize_doi("DOI: 10.1145/12345"), "10.1145/12345");
        assert_eq!(normalize_pmcid("1234567"), Some("PMC1234567".to_string()));
        assert_eq!(normalize_pmcid("pmc98765"), Some("PMC98765".to_string()));
        assert_eq!(normalize_pmcid("invalid"), None);
        assert_eq!(
            normalize_arxiv_id("arXiv:2301.01234v2"),
            Some("2301.01234v2".to_string())
        );
        assert_eq!(
            normalize_arxiv_id("https://arxiv.org/pdf/2301.01234.pdf"),
            Some("2301.01234".to_string())
        );

        let settings = AccessSettings {
            institutional_proxy_prefix: "https://ezproxy.uni.edu/login?url=".to_string(),
            openurl_resolver_base: "https://resolver.uni.edu/openurl".to_string(),
            ..Default::default()
        };
        let proxy = build_institutional_proxy_url(None, Some("10.1038/nature12373"), &settings)
            .expect("proxy URL");
        assert!(proxy.starts_with("https://ezproxy.uni.edu/login?url="));
        assert!(proxy.contains("10.1038"));

        let openurl =
            build_openurl_resolver_link(Some("10.1038/nature12373"), &settings).expect("OpenURL");
        assert!(openurl.starts_with("https://resolver.uni.edu/openurl?ctx_ver=Z39.88-2004"));
        assert!(openurl.contains("info:doi/10.1038"));
    }

    #[test]
    fn merges_pdf_and_landing_in_strict_priority_order() {
        let doi = "10.1000/test-paper".to_string();
        let doi_url = Some(format!("https://doi.org/{doi}"));

        let unpaywall = UnpaywallFinding {
            is_oa: true,
            oa_status: Some("green".to_string()),
            pdf_url: Some("https://repo.example.edu/unpaywall.pdf".to_string()),
            landing_url: Some("https://repo.example.edu/landing".to_string()),
            host_type: Some("repository".to_string()),
            license: Some("cc-by".to_string()),
            version: Some("acceptedVersion".to_string()),
            extra_oa_links: Vec::new(),
            reachable: true,
        };
        let openalex = OpenAlexFinding {
            is_oa: true,
            oa_status: Some("green".to_string()),
            pdf_url: Some("https://openalex-repo.example.org/paper.pdf".to_string()),
            landing_url: Some("https://openalex-repo.example.org/paper".to_string()),
            host_type: Some("repository".to_string()),
            license: Some("cc-by".to_string()),
            version: Some("acceptedVersion".to_string()),
            extra_oa_links: Vec::new(),
            reachable: true,
        };
        let s2 = SemanticScholarFinding {
            open_access_pdf_url: Some("https://s2.example.org/oa.pdf".to_string()),
            paper_url: Some("https://www.semanticscholar.org/paper/abc123".to_string()),
            pmcid: Some("PMC7654321".to_string()),
            arxiv_id: Some("2401.00001".to_string()),
            license: None,
            reachable: true,
        };
        let europe_pmc = EuropePmcFinding {
            is_oa: true,
            pmcid: Some("PMC1234567".to_string()),
            pdf_url: Some("https://europepmc.org/articles/PMC1234567?pdf=render".to_string()),
            landing_url: Some("https://europepmc.org/article/PMC/PMC1234567".to_string()),
            extra_oa_links: Vec::new(),
            reachable: true,
        };

        let merged = merge_resolution_sources(
            doi.clone(),
            doi_url,
            None,
            None,
            unpaywall,
            openalex,
            s2,
            europe_pmc,
        );

        assert!(merged.is_oa);
        assert_eq!(
            merged.best_pdf_url.as_deref(),
            Some("https://repo.example.edu/unpaywall.pdf")
        );
        assert_eq!(
            merged.best_landing_url.as_deref(),
            Some("https://repo.example.edu/landing")
        );
        assert_eq!(merged.pmcid.as_deref(), Some("PMC1234567"));
        assert_eq!(
            merged.resolved_via.as_deref(),
            Some("Unpaywall + Europe PMC + arXiv + Semantic Scholar + OpenAlex")
        );

        // Extra legal PDFs & discovery links should be present and deduplicated
        let urls: Vec<&str> = merged
            .alternative_links
            .iter()
            .map(|(_, u)| u.as_str())
            .collect();
        assert!(urls.contains(&"https://europepmc.org/articles/PMC1234567?pdf=render"));
        assert!(urls.contains(&"https://arxiv.org/pdf/2401.00001.pdf"));
        assert!(urls.contains(&"https://s2.example.org/oa.pdf"));
        assert!(urls.contains(&"https://openalex-repo.example.org/paper.pdf"));
        assert!(urls.contains(&"https://www.semanticscholar.org/paper/abc123"));
        assert!(urls.contains(&"https://e-resources.perpusnas.go.id/"));
        assert!(merged
            .alternative_links
            .iter()
            .any(|(label, _)| label.contains("Google Scholar")));
        assert!(merged
            .alternative_links
            .iter()
            .any(|(label, _)| label.contains("CORE")));
    }

    #[test]
    fn falls_back_from_closed_unpaywall_to_epmc_arxiv_s2_and_openalex() {
        let doi = "10.1000/closed-in-unpaywall".to_string();
        let doi_url = Some(format!("https://doi.org/{doi}"));
        let closed_unpaywall = UnpaywallFinding {
            is_oa: false,
            reachable: true,
            ..Default::default()
        };

        // 1. Europe PMC beats arXiv / S2 / OpenAlex when Unpaywall misses
        let with_epmc = merge_resolution_sources(
            doi.clone(),
            doi_url.clone(),
            None,
            None,
            closed_unpaywall.clone(),
            OpenAlexFinding {
                is_oa: true,
                pdf_url: Some("https://hal.science/paper.pdf".to_string()),
                landing_url: Some("https://hal.science/paper".to_string()),
                host_type: Some("repository".to_string()),
                reachable: true,
                ..Default::default()
            },
            SemanticScholarFinding {
                open_access_pdf_url: Some("https://s2.org/paper.pdf".to_string()),
                arxiv_id: Some("2305.00001".to_string()),
                reachable: true,
                ..Default::default()
            },
            EuropePmcFinding {
                is_oa: true,
                pmcid: Some("PMC9999999".to_string()),
                pdf_url: Some("https://europepmc.org/articles/PMC9999999?pdf=render".to_string()),
                landing_url: Some("https://europepmc.org/article/PMC/PMC9999999".to_string()),
                reachable: true,
                ..Default::default()
            },
        );
        assert!(with_epmc.is_oa);
        assert_eq!(
            with_epmc.best_pdf_url.as_deref(),
            Some("https://europepmc.org/articles/PMC9999999?pdf=render")
        );
        assert_eq!(
            with_epmc.best_landing_url.as_deref(),
            Some("https://europepmc.org/article/PMC/PMC9999999")
        );

        // 2. Semantic Scholar OA PDF alone works when others miss
        let s2_only = merge_resolution_sources(
            doi.clone(),
            doi_url.clone(),
            None,
            None,
            closed_unpaywall.clone(),
            OpenAlexFinding {
                reachable: true,
                ..Default::default()
            },
            SemanticScholarFinding {
                open_access_pdf_url: Some("https://author.edu/manuscript.pdf".to_string()),
                pmcid: Some("PMC4444444".to_string()),
                reachable: true,
                ..Default::default()
            },
            EuropePmcFinding {
                reachable: true,
                ..Default::default()
            },
        );
        assert!(s2_only.is_oa);
        assert_eq!(
            s2_only.best_pdf_url.as_deref(),
            Some("https://author.edu/manuscript.pdf")
        );
        assert_eq!(
            s2_only.resolved_via.as_deref(),
            Some("Semantic Scholar (Legal OA PDF)")
        );
        assert_eq!(s2_only.pmcid.as_deref(), Some("PMC4444444"));
        assert_eq!(s2_only.best_landing_url, doi_url);

        // 3. OpenAlex repository alone works when others miss
        let openalex_only = merge_resolution_sources(
            doi.clone(),
            doi_url.clone(),
            None,
            None,
            closed_unpaywall,
            OpenAlexFinding {
                is_oa: true,
                oa_status: Some("green".to_string()),
                pdf_url: Some("https://garuda.kemdikbud.go.id/doc.pdf".to_string()),
                landing_url: Some("https://garuda.kemdikbud.go.id/doc".to_string()),
                host_type: Some("repository".to_string()),
                reachable: true,
                ..Default::default()
            },
            SemanticScholarFinding {
                reachable: true,
                ..Default::default()
            },
            EuropePmcFinding {
                reachable: true,
                ..Default::default()
            },
        );
        assert!(openalex_only.is_oa);
        assert_eq!(
            openalex_only.best_pdf_url.as_deref(),
            Some("https://garuda.kemdikbud.go.id/doc.pdf")
        );
        assert_eq!(
            openalex_only.resolved_via.as_deref(),
            Some("OpenAlex Repository")
        );
        assert_eq!(
            openalex_only.best_landing_url.as_deref(),
            Some("https://garuda.kemdikbud.go.id/doc")
        );
    }

    #[test]
    fn paywalled_article_populates_deduplicated_legal_discovery_links() {
        let doi = "10.1016/j.cell.2024.01.001".to_string();
        let doi_url = Some(format!("https://doi.org/{doi}"));
        let merged = merge_resolution_sources(
            doi.clone(),
            doi_url.clone(),
            Some("https://ezproxy.uni.edu/login?url=https%3A%2F%2Fdoi.org%2F10.1016%2Fj.cell.2024.01.001".to_string()),
            None,
            UnpaywallFinding {
                reachable: true,
                ..Default::default()
            },
            OpenAlexFinding {
                reachable: true,
                ..Default::default()
            },
            SemanticScholarFinding {
                reachable: true,
                ..Default::default()
            },
            EuropePmcFinding {
                reachable: true,
                ..Default::default()
            },
        );

        assert!(!merged.is_oa);
        assert!(merged.resolved_via.is_none());
        assert!(merged.best_pdf_url.is_none());
        assert_eq!(merged.best_landing_url, doi_url);
        assert_eq!(merged.alternative_links.len(), 4);
        assert_eq!(
            merged.alternative_links[0].0,
            "Google Scholar (All Legal Versions)"
        );
        assert_eq!(merged.alternative_links[1].0, "CORE Open Repository Search");
        assert_eq!(merged.alternative_links[2].0, "Semantic Scholar Paper Page");
        assert_eq!(
            merged.alternative_links[3].0,
            "Perpusnas RI e-Resources (Free ID Library)"
        );
        assert_eq!(
            merged.alternative_links[3].1,
            "https://e-resources.perpusnas.go.id/"
        );
    }

    #[test]
    fn parses_openalex_and_s2_and_epmc_json_payloads() {
        let oa_json = r#"{
            "open_access": {"is_oa": true, "oa_status": "green", "oa_url": "https://zenodo.org/record/1/files/paper.pdf"},
            "best_oa_location": null,
            "locations": [
                {"is_oa": false, "landing_page_url": "https://closed.publisher.com/1", "pdf_url": "https://closed.publisher.com/1.pdf"},
                {"is_oa": true, "landing_page_url": "https://hal.science/hal-1", "pdf_url": "https://hal.science/hal-1/document", "source": {"display_name": "HAL", "type": "repository"}}
            ]
        }"#;
        let oa_parsed: OpenAlexWorkResp = serde_json::from_str(oa_json).unwrap();
        let oa = parse_openalex_resp(oa_parsed);
        assert!(oa.is_oa);
        assert_eq!(oa.pdf_url.as_deref(), Some("https://hal.science/hal-1/document"));
        assert_eq!(oa.landing_url.as_deref(), Some("https://hal.science/hal-1"));
        assert_eq!(oa.host_type.as_deref(), Some("repository"));
        assert!(!oa.extra_oa_links.iter().any(|(_, u)| u.contains("closed.publisher.com")));

        let s2_json = r#"{
            "url": "https://www.semanticscholar.org/paper/xyz",
            "openAccessPdf": {"url": "https://arxiv.org/pdf/2402.12345.pdf", "status": "GREEN", "license": "CCBY"},
            "externalIds": {"PubMedCentral": "10987654", "ArXiv": "2402.12345"}
        }"#;
        let s2_parsed: SemanticScholarPaperResp = serde_json::from_str(s2_json).unwrap();
        let s2 = parse_semantic_scholar_resp(s2_parsed);
        assert_eq!(s2.pmcid.as_deref(), Some("PMC10987654"));
        assert_eq!(s2.arxiv_id.as_deref(), Some("2402.12345"));
        assert_eq!(s2.open_access_pdf_url.as_deref(), Some("https://arxiv.org/pdf/2402.12345.pdf"));

        let epmc_json = r#"{
            "resultList": {
                "result": [{
                    "pmcid": "PMC8765432",
                    "isOpenAccess": "Y",
                    "fullTextUrlList": {
                        "fullTextUrl": [
                            {"availability": "Open access", "availabilityCode": "OA", "documentStyle": "pdf", "site": "Europe_PMC", "url": "https://europepmc.org/articles/PMC8765432?pdf=render"}
                        ]
                    }
                }]
            }
        }"#;
        let epmc_parsed: EuropePmcSearchResp = serde_json::from_str(epmc_json).unwrap();
        let epmc = parse_europe_pmc_resp(epmc_parsed);
        assert!(epmc.is_oa);
        assert_eq!(epmc.pmcid.as_deref(), Some("PMC8765432"));
        assert_eq!(
            epmc.pdf_url.as_deref(),
            Some("https://europepmc.org/articles/PMC8765432?pdf=render")
        );
        assert_eq!(
            epmc.landing_url.as_deref(),
            Some("https://europepmc.org/article/PMC/PMC8765432")
        );
    }
}
