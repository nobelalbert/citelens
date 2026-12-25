use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JournalSource {
    OpenAlex,
    Crossref,
    EuropePmc,
    Arxiv,
    Elsevier,
    Springer,
    LocalImport,
}

impl JournalSource {
    pub fn label(&self) -> &'static str {
        match self {
            JournalSource::OpenAlex => "OpenAlex",
            JournalSource::Crossref => "Crossref",
            JournalSource::EuropePmc => "Europe PMC",
            JournalSource::Arxiv => "arXiv",
            JournalSource::Elsevier => "Elsevier API",
            JournalSource::Springer => "Springer API",
            JournalSource::LocalImport => "Local Import",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessStatus {
    OpenAccess,
    GreenOaFound,
    Subscription,
    InstitutionalProxy,
    LocalFile,
}

impl AccessStatus {
    pub fn label(&self) -> &'static str {
        match self {
            AccessStatus::OpenAccess => "Open Access",
            AccessStatus::GreenOaFound => "Legal Green OA",
            AccessStatus::Subscription => "Paid / Subscription",
            AccessStatus::InstitutionalProxy => "Institutional Proxy Ready",
            AccessStatus::LocalFile => "Local Copy",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HighlightColor {
    Answer,
    Finding,
    Method,
    Caveat,
}

impl HighlightColor {
    pub fn label(&self) -> &'static str {
        match self {
            HighlightColor::Answer => "Answer",
            HighlightColor::Finding => "Key Finding",
            HighlightColor::Method => "Methodology",
            HighlightColor::Caveat => "Caveat / Limit",
        }
    }

    pub fn all() -> [HighlightColor; 4] {
        [
            HighlightColor::Answer,
            HighlightColor::Finding,
            HighlightColor::Method,
            HighlightColor::Caveat,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AutoHighlightSpan {
    pub sentence_index: usize,
    pub text: String,
    pub score: f32,
    pub matched_terms: Vec<String>,
    pub reason: String,
}

/// A user-created highlight categorization (study topic) that holds multiple research questions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HighlightCategory {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "default_highlight_cat_color")]
    pub color_hex: String,
    #[serde(default)]
    pub questions: Vec<String>,
    pub created_at: String,
}

fn default_highlight_cat_color() -> String {
    "#D97706".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserHighlight {
    pub id: String,
    pub journal_id: String,
    pub text: String,
    pub color: HighlightColor,
    pub note: String,
    #[serde(default)]
    pub category_id: Option<String>,
    pub question_context: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FullTextSection {
    pub heading: String,
    pub body: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JournalArticle {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub journal_name: String,
    pub publisher: Option<String>,
    pub year: Option<i32>,
    pub published_date: Option<String>,
    pub doi: Option<String>,
    pub url: Option<String>,
    pub pdf_url: Option<String>,
    pub oa_status: AccessStatus,
    pub oa_source_note: Option<String>,
    pub abstract_text: String,
    pub full_text_excerpt: Option<String>,
    #[serde(default)]
    pub full_text_sections: Vec<FullTextSection>,
    #[serde(default)]
    pub full_text_source: Option<String>,
    pub citation_count: u32,
    pub is_peer_reviewed: bool,
    pub credibility_score: u8,
    pub credibility_badges: Vec<String>,
    pub sources: Vec<JournalSource>,
    pub concepts: Vec<String>,
    #[serde(default)]
    pub auto_highlights: Vec<AutoHighlightSpan>,
    #[serde(default)]
    pub relevance_score: u8,
    pub matched_question: Option<String>,
    pub local_file_path: Option<String>,
}

fn default_citation_category() -> String {
    "Primary Citations".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BookmarkRecord {
    pub journal_id: String,
    pub saved_at: String,
    pub question_context: Option<String>,
    pub notes: String,
    pub tags: Vec<String>,
    #[serde(default = "default_citation_category")]
    pub citation_category: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectStatus {
    Active,
    Reviewing,
    Completed,
}

impl ProjectStatus {
    pub fn label(&self) -> &'static str {
        match self {
            ProjectStatus::Active => "Active",
            ProjectStatus::Reviewing => "Reviewing",
            ProjectStatus::Completed => "Completed",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectCategory {
    pub id: String,
    pub name: String,
    pub description: String,
    pub color_hex: String,
    pub status: ProjectStatus,
    pub categories: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProjectJournalLink {
    pub project_id: String,
    pub journal_id: String,
    pub sub_category: String,
    pub added_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchHistoryItem {
    pub id: String,
    pub question: String,
    pub result_count: usize,
    pub timestamp: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessSettings {
    pub unpaywall_email: String,
    pub institutional_proxy_prefix: String,
    pub openurl_resolver_base: String,
    pub institution_name: String,
    pub elsevier_api_key: String,
    pub springer_api_key: String,
    pub enabled_sources: Vec<JournalSource>,
}

impl Default for AccessSettings {
    fn default() -> Self {
        Self {
            unpaywall_email: "researcher@citelens.local".to_string(),
            institutional_proxy_prefix: String::new(),
            openurl_resolver_base: String::new(),
            institution_name: String::new(),
            elsevier_api_key: String::new(),
            springer_api_key: String::new(),
            enabled_sources: vec![
                JournalSource::OpenAlex,
                JournalSource::Crossref,
                JournalSource::EuropePmc,
                JournalSource::Arxiv,
            ],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortBy {
    Relevance,
    Citations,
    Newest,
}

impl SortBy {
    pub fn label(&self) -> &'static str {
        match self {
            SortBy::Relevance => "Answer Relevance",
            SortBy::Citations => "Most Cited",
            SortBy::Newest => "Newest First",
        }
    }
}

#[derive(Debug, Clone)]
pub struct SearchFilters {
    pub year_from: Option<i32>,
    pub year_to: Option<i32>,
    pub open_access_only: bool,
    pub sort_by: SortBy,
}

impl Default for SearchFilters {
    fn default() -> Self {
        Self {
            year_from: None,
            year_to: None,
            open_access_only: false,
            sort_by: SortBy::Relevance,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SourceFetchStat {
    pub source: JournalSource,
    pub count: usize,
    pub ok: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct SearchResponse {
    pub question: String,
    pub extracted_keywords: Vec<String>,
    pub results: Vec<JournalArticle>,
    pub source_stats: Vec<SourceFetchStat>,
    pub took_ms: u128,
}

#[derive(Debug, Clone)]
pub struct UnpaywallResolution {
    pub doi: String,
    pub is_oa: bool,
    pub oa_status_label: String,
    pub best_pdf_url: Option<String>,
    pub best_landing_url: Option<String>,
    pub host_type: Option<String>,
    pub license: Option<String>,
    pub version: Option<String>,
    pub institutional_proxy_url: Option<String>,
    pub openurl_resolver_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct FullTextFetchResult {
    pub journal_id: String,
    pub sections: Vec<FullTextSection>,
    pub plain_text: String,
    pub source_label: String,
    pub success: bool,
    pub note: String,
}

#[derive(Debug, Clone)]
pub struct ImportResult {
    pub imported_articles: Vec<JournalArticle>,
    pub warnings: Vec<String>,
}

pub fn default_bookmark_categories() -> Vec<String> {
    vec![
        "Primary Citations".to_string(),
        "Theoretical Background".to_string(),
        "Methodology & Tools".to_string(),
        "Supporting Evidence".to_string(),
        "To Read Later".to_string(),
    ]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceState {
    pub projects: Vec<ProjectCategory>,
    pub project_links: Vec<ProjectJournalLink>,
    pub bookmarks: Vec<BookmarkRecord>,
    #[serde(default = "default_bookmark_categories")]
    pub bookmark_categories: Vec<String>,
    pub highlights: Vec<UserHighlight>,
    #[serde(default)]
    pub highlight_categories: Vec<HighlightCategory>,
    pub articles: HashMap<String, JournalArticle>,
    pub search_history: Vec<SearchHistoryItem>,
    pub settings: AccessSettings,
}
