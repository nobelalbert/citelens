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
}

/// Resolves legal Open Access versions of paywalled/subscription DOIs via Unpaywall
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
            best_pdf_url: None,
            best_landing_url: None,
            host_type: None,
            license: None,
            version: None,
            institutional_proxy_url,
            openurl_resolver_url,
        };
    }

    let email = if settings.unpaywall_email.trim().is_empty() {
        "researcher@citelens.local"
    } else {
        settings.unpaywall_email.trim()
    };

    let endpoint = format!(
        "https://api.unpaywall.org/v2/{}?email={}",
        urlencoding::encode(&doi),
        urlencoding::encode(email)
    );

    let client = match Client::builder()
        .timeout(Duration::from_secs(9))
        .user_agent("CiteLensDesktop/1.0 (https://citelens.local)")
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return UnpaywallResolution {
                doi,
                is_oa: false,
                oa_status_label: format!("HTTP client error: {e}"),
                best_pdf_url: None,
                best_landing_url: doi_url,
                host_type: None,
                license: None,
                version: None,
                institutional_proxy_url,
                openurl_resolver_url,
            };
        }
    };

    match client.get(&endpoint).send() {
        Ok(resp) => {
            if !resp.status().is_success() {
                let status = resp.status().as_u16();
                return UnpaywallResolution {
                    doi,
                    is_oa: false,
                    oa_status_label: if status == 404 {
                        "Not in Unpaywall OA index (Use Institutional Proxy or Publisher Site)"
                            .to_string()
                    } else {
                        format!("Unpaywall returned HTTP {status}")
                    },
                    best_pdf_url: None,
                    best_landing_url: doi_url,
                    host_type: None,
                    license: None,
                    version: None,
                    institutional_proxy_url,
                    openurl_resolver_url,
                };
            }

            match resp.json::<UnpaywallApiResp>() {
                Ok(data) => {
                    let is_oa = data.is_oa.unwrap_or(false) && data.best_oa_location.is_some();
                    let label = match data.oa_status.as_deref() {
                        Some("gold") => "Gold Open Access (Publisher OA)",
                        Some("green") => {
                            "Green Open Access (Legal Repository / Accepted Manuscript)"
                        }
                        Some("hybrid") => {
                            "Hybrid Open Access (Open License in Subscription Journal)"
                        }
                        Some("bronze") => "Bronze Open Access (Free to Read on Publisher Site)",
                        _ => {
                            if is_oa {
                                "Open Access Available"
                            } else {
                                "Paid / Subscription Journal (Use Institutional Proxy or Library Access)"
                            }
                        }
                    }
                    .to_string();

                    let loc = data.best_oa_location;
                    let best_pdf_url = loc.as_ref().and_then(|l| l.url_for_pdf.clone());
                    let best_landing_url = loc
                        .as_ref()
                        .and_then(|l| l.url_for_landing_page.clone().or_else(|| l.url.clone()))
                        .or(doi_url);

                    UnpaywallResolution {
                        doi,
                        is_oa,
                        oa_status_label: label,
                        best_pdf_url,
                        best_landing_url,
                        host_type: loc.as_ref().and_then(|l| l.host_type.clone()),
                        license: loc.as_ref().and_then(|l| l.license.clone()),
                        version: loc.as_ref().and_then(|l| l.version.clone()),
                        institutional_proxy_url,
                        openurl_resolver_url,
                    }
                }
                Err(_) => UnpaywallResolution {
                    doi,
                    is_oa: false,
                    oa_status_label: "Could not parse Unpaywall response".to_string(),
                    best_pdf_url: None,
                    best_landing_url: doi_url,
                    host_type: None,
                    license: None,
                    version: None,
                    institutional_proxy_url,
                    openurl_resolver_url,
                },
            }
        }
        Err(_) => UnpaywallResolution {
            doi,
            is_oa: false,
            oa_status_label:
                "Offline or Unpaywall unreachable — open via Publisher DOI or Institutional Proxy"
                    .to_string(),
            best_pdf_url: None,
            best_landing_url: doi_url,
            host_type: None,
            license: None,
            version: None,
            institutional_proxy_url,
            openurl_resolver_url,
        },
    }
}
