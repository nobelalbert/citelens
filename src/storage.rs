use crate::models::{
    default_bookmark_categories, AccessSettings, BookmarkRecord, FullTextSection,
    HighlightCategory, HighlightColor, JournalArticle, ProjectCategory, ProjectJournalLink,
    ProjectStatus, SearchHistoryItem, UserHighlight, WorkspaceState,
};
use chrono::Utc;
use directories::ProjectDirs;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

fn default_highlight_categories() -> Vec<HighlightCategory> {
    let now = Utc::now().to_rfc3339();
    vec![HighlightCategory {
        id: "hlcat-general".to_string(),
        name: "Core Research Study".to_string(),
        description: "Group highlights from one or more journals across multiple research questions."
            .to_string(),
        color_hex: "#D97706".to_string(),
        questions: vec![
            "What are the main definitions and concepts?".to_string(),
            "What are the primary empirical findings?".to_string(),
        ],
        created_at: now,
    }]
}

fn create_starter_state() -> WorkspaceState {
    let now = Utc::now().to_rfc3339();
    let projects = vec![
        ProjectCategory {
            id: "proj-literature-review".to_string(),
            name: "General Literature Review".to_string(),
            description: "Peer-reviewed journal evidence organized by research question."
                .to_string(),
            color_hex: "#4F46E5".to_string(),
            status: ProjectStatus::Active,
            categories: vec![
                "Key Evidence".to_string(),
                "Background".to_string(),
                "Methodology".to_string(),
                "Counter-Evidence".to_string(),
            ],
            created_at: now.clone(),
            updated_at: now.clone(),
        },
        ProjectCategory {
            id: "proj-applied-study".to_string(),
            name: "Applied Research Project".to_string(),
            description: "Empirical papers, benchmarks, and meta-analyses for active project work."
                .to_string(),
            color_hex: "#0D9488".to_string(),
            status: ProjectStatus::Active,
            categories: vec![
                "Primary Studies".to_string(),
                "Meta-Analyses".to_string(),
                "Datasets & Tools".to_string(),
            ],
            created_at: now.clone(),
            updated_at: now,
        },
    ];

    WorkspaceState {
        projects,
        project_links: Vec::new(),
        bookmarks: Vec::new(),
        bookmark_categories: default_bookmark_categories(),
        highlights: Vec::new(),
        highlight_categories: default_highlight_categories(),
        articles: HashMap::new(),
        search_history: Vec::new(),
        settings: AccessSettings::default(),
    }
}

fn normalize_highlight_key(journal_id: &str, text: &str) -> String {
    let clean = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    format!("{journal_id}::{clean}")
}

fn deduplicate_highlights(highlights: &mut Vec<UserHighlight>) -> bool {
    let mut seen = HashSet::new();
    let before = highlights.len();
    highlights.retain(|h| {
        let key = normalize_highlight_key(&h.journal_id, &h.text);
        seen.insert(key)
    });
    highlights.len() != before
}

pub struct WorkspaceStore {
    file_path: PathBuf,
    pub state: WorkspaceState,
}

impl WorkspaceStore {
    pub fn default_storage_dir() -> PathBuf {
        if let Some(dirs) = ProjectDirs::from("com", "CiteLens", "CiteLens") {
            dirs.data_dir().to_path_buf()
        } else {
            PathBuf::from("citelens-data")
        }
    }

    pub fn open(storage_dir: &Path) -> Self {
        let _ = fs::create_dir_all(storage_dir);
        let file_path = storage_dir.join("workspace.json");
        let state = Self::load_or_init(&file_path);
        Self { file_path, state }
    }

    fn load_or_init(file_path: &Path) -> WorkspaceState {
        if !file_path.exists() {
            let initial = create_starter_state();
            let _ = Self::write_atomic(file_path, &initial);
            return initial;
        }
        match fs::read_to_string(file_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<WorkspaceState>(&raw).ok())
        {
            Some(mut parsed) => {
                let mut migrated = false;
                if parsed.settings.enabled_sources.is_empty() {
                    parsed.settings.enabled_sources = AccessSettings::default().enabled_sources;
                    migrated = true;
                }
                if parsed.bookmark_categories.is_empty() {
                    parsed.bookmark_categories = default_bookmark_categories();
                    migrated = true;
                } else {
                    // Clean up unused legacy preset categories that have 0 bookmarks
                    const LEGACY_PRESETS: &[&str] = &[
                        "Theoretical Background",
                        "Methodology & Tools",
                        "Supporting Evidence",
                        "To Read Later",
                    ];
                    let before_len = parsed.bookmark_categories.len();
                    parsed.bookmark_categories.retain(|cat| {
                        let is_legacy = LEGACY_PRESETS
                            .iter()
                            .any(|p| p.eq_ignore_ascii_case(cat));
                        if !is_legacy {
                            return true;
                        }
                        parsed
                            .bookmarks
                            .iter()
                            .any(|b| b.citation_category.eq_ignore_ascii_case(cat))
                    });
                    if parsed.bookmark_categories.is_empty() {
                        parsed.bookmark_categories = default_bookmark_categories();
                    }
                    if parsed.bookmark_categories.len() != before_len {
                        migrated = true;
                    }
                }
                if parsed.highlight_categories.is_empty() {
                    parsed.highlight_categories = default_highlight_categories();
                    migrated = true;
                }
                // Automatically clean up any duplicate highlights from earlier versions
                if deduplicate_highlights(&mut parsed.highlights) {
                    migrated = true;
                }
                if migrated {
                    let _ = Self::write_atomic(file_path, &parsed);
                }
                parsed
            }
            None => {
                let backup = file_path.with_extension("json.bak");
                let _ = fs::copy(file_path, backup);
                let fresh = create_starter_state();
                let _ = Self::write_atomic(file_path, &fresh);
                fresh
            }
        }
    }

    fn write_atomic(file_path: &Path, state: &WorkspaceState) -> Result<(), String> {
        let tmp = file_path.with_extension("json.tmp");
        let serialized = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
        fs::write(&tmp, serialized).map_err(|e| e.to_string())?;
        fs::rename(&tmp, file_path).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn persist(&self) {
        let _ = Self::write_atomic(&self.file_path, &self.state);
    }

    pub fn storage_path(&self) -> &Path {
        &self.file_path
    }

    pub fn save_article(&mut self, article: JournalArticle) {
        if let Some(existing) = self.state.articles.get(&article.id) {
            let mut merged = article.clone();
            if merged.abstract_text.is_empty() {
                merged.abstract_text = existing.abstract_text.clone();
            }
            if merged.pdf_url.is_none() {
                merged.pdf_url = existing.pdf_url.clone();
            }
            if merged.oa_source_note.is_none() {
                merged.oa_source_note = existing.oa_source_note.clone();
            }
            if merged.full_text_excerpt.is_none() {
                merged.full_text_excerpt = existing.full_text_excerpt.clone();
            }
            if merged.full_text_sections.is_empty() && !existing.full_text_sections.is_empty() {
                merged.full_text_sections = existing.full_text_sections.clone();
                merged.full_text_source = existing.full_text_source.clone();
            }
            self.state.articles.insert(merged.id.clone(), merged);
        } else {
            self.state.articles.insert(article.id.clone(), article);
        }
        self.persist();
    }

    pub fn update_article_full_text(
        &mut self,
        journal_id: &str,
        sections: Vec<FullTextSection>,
        plain_text: String,
        source_label: String,
    ) {
        if let Some(art) = self.state.articles.get_mut(journal_id) {
            art.full_text_sections = sections;
            if !plain_text.is_empty() {
                art.full_text_excerpt = Some(plain_text);
            }
            art.full_text_source = Some(source_label);
            self.persist();
        }
    }

    pub fn attach_local_pdf_to_article(
        &mut self,
        article: &JournalArticle,
        local_path: String,
        sections: Vec<FullTextSection>,
        plain_text: String,
        source_label: String,
    ) -> JournalArticle {
        self.save_article(article.clone());
        let file_url = format!("file:///{}", local_path.replace('\\', "/"));
        if let Some(art) = self.state.articles.get_mut(&article.id) {
            art.local_file_path = Some(local_path);
            art.pdf_url = Some(file_url);
            art.oa_status = crate::models::AccessStatus::LocalFile;
            art.oa_source_note = Some(source_label.clone());
            art.full_text_sections = sections;
            if !plain_text.is_empty() {
                art.full_text_excerpt = Some(plain_text);
            }
            art.full_text_source = Some(source_label);
            let updated = art.clone();
            self.persist();
            updated
        } else {
            article.clone()
        }
    }

    pub fn record_search_history(&mut self, question: &str, result_count: usize) {
        let trimmed = question.trim();
        if trimmed.is_empty() {
            return;
        }
        self.state
            .search_history
            .retain(|h| !h.question.eq_ignore_ascii_case(trimmed));
        self.state.search_history.insert(
            0,
            SearchHistoryItem {
                id: Uuid::new_v4().to_string(),
                question: trimmed.to_string(),
                result_count,
                timestamp: Utc::now().to_rfc3339(),
            },
        );
        self.state.search_history.truncate(40);
        self.persist();
    }

    // ─── Bookmarks & Citation Categorization ─────────────────────────────

    pub fn is_bookmarked(&self, journal_id: &str) -> bool {
        self.state
            .bookmarks
            .iter()
            .any(|b| b.journal_id == journal_id)
    }

    pub fn toggle_bookmark(
        &mut self,
        article: &JournalArticle,
        question_context: Option<String>,
    ) -> bool {
        self.toggle_bookmark_in_category(article, question_context, None)
    }

    pub fn toggle_bookmark_in_category(
        &mut self,
        article: &JournalArticle,
        question_context: Option<String>,
        citation_category: Option<&str>,
    ) -> bool {
        self.save_article(article.clone());
        if let Some(idx) = self
            .state
            .bookmarks
            .iter()
            .position(|b| b.journal_id == article.id)
        {
            self.state.bookmarks.remove(idx);
            self.persist();
            false
        } else {
            let category = citation_category
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .unwrap_or_else(|| {
                    self.state
                        .bookmark_categories
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "Primary Citations".to_string())
                });
            if !self
                .state
                .bookmark_categories
                .iter()
                .any(|c| c.eq_ignore_ascii_case(&category))
            {
                self.state.bookmark_categories.push(category.clone());
            }
            self.state.bookmarks.insert(
                0,
                BookmarkRecord {
                    journal_id: article.id.clone(),
                    saved_at: Utc::now().to_rfc3339(),
                    question_context: question_context.or_else(|| article.matched_question.clone()),
                    notes: String::new(),
                    tags: article.concepts.iter().take(3).cloned().collect(),
                    citation_category: category,
                },
            );
            self.persist();
            true
        }
    }

    pub fn add_bookmark_category(&mut self, name: &str) {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return;
        }
        if !self
            .state
            .bookmark_categories
            .iter()
            .any(|c| c.eq_ignore_ascii_case(trimmed))
        {
            self.state.bookmark_categories.push(trimmed.to_string());
            self.persist();
        }
    }

    pub fn rename_bookmark_category(&mut self, old_name: &str, new_name: &str) {
        let trimmed = new_name.trim();
        if trimmed.is_empty() || old_name.eq_ignore_ascii_case(trimmed) {
            return;
        }
        if let Some(cat) = self
            .state
            .bookmark_categories
            .iter_mut()
            .find(|c| c.eq_ignore_ascii_case(old_name))
        {
            *cat = trimmed.to_string();
        } else if !self
            .state
            .bookmark_categories
            .iter()
            .any(|c| c.eq_ignore_ascii_case(trimmed))
        {
            self.state.bookmark_categories.push(trimmed.to_string());
        }
        // Deduplicate category names preserving order
        let mut seen = HashSet::new();
        self.state
            .bookmark_categories
            .retain(|c| seen.insert(c.to_lowercase()));

        for bm in &mut self.state.bookmarks {
            if bm.citation_category.eq_ignore_ascii_case(old_name) {
                bm.citation_category = trimmed.to_string();
            }
        }
        self.persist();
    }

    pub fn delete_bookmark_category(&mut self, name: &str) {
        self.state
            .bookmark_categories
            .retain(|c| !c.eq_ignore_ascii_case(name));
        if self.state.bookmark_categories.is_empty() {
            self.state.bookmark_categories.push("General".to_string());
        }
        let fallback = self
            .state
            .bookmark_categories
            .first()
            .cloned()
            .unwrap_or_else(|| "General".to_string());
        for bm in &mut self.state.bookmarks {
            if bm.citation_category.eq_ignore_ascii_case(name) {
                bm.citation_category = fallback.clone();
            }
        }
        self.persist();
    }

    pub fn set_bookmark_category(&mut self, journal_id: &str, category: &str) {
        let trimmed = category.trim();
        if trimmed.is_empty() {
            return;
        }
        if !self
            .state
            .bookmark_categories
            .iter()
            .any(|c| c.eq_ignore_ascii_case(trimmed))
        {
            self.state.bookmark_categories.push(trimmed.to_string());
        }
        if let Some(bm) = self
            .state
            .bookmarks
            .iter_mut()
            .find(|b| b.journal_id == journal_id)
        {
            bm.citation_category = trimmed.to_string();
            self.persist();
        }
    }

    pub fn update_bookmark_meta(
        &mut self,
        journal_id: &str,
        notes: String,
        tags: Vec<String>,
        citation_category: Option<String>,
    ) {
        if let Some(bm) = self
            .state
            .bookmarks
            .iter_mut()
            .find(|b| b.journal_id == journal_id)
        {
            bm.notes = notes;
            bm.tags = tags
                .into_iter()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect();
            if let Some(cat) = citation_category {
                let c = cat.trim().to_string();
                if !c.is_empty() {
                    bm.citation_category = c;
                }
            }
            self.persist();
        }
    }

    // ─── Projects ────────────────────────────────────────────────────────

    pub fn create_project(
        &mut self,
        name: String,
        description: String,
        color_hex: String,
        categories: Vec<String>,
    ) -> ProjectCategory {
        let now = Utc::now().to_rfc3339();
        let cleaned_cats: Vec<String> = categories
            .into_iter()
            .map(|c| c.trim().to_string())
            .filter(|c| !c.is_empty())
            .collect();
        let project = ProjectCategory {
            id: Uuid::new_v4().to_string(),
            name: if name.trim().is_empty() {
                "Untitled Project".to_string()
            } else {
                name.trim().to_string()
            },
            description: description.trim().to_string(),
            color_hex: if color_hex.trim().is_empty() {
                "#4F46E5".to_string()
            } else {
                color_hex
            },
            status: ProjectStatus::Active,
            categories: if cleaned_cats.is_empty() {
                vec![
                    "Key Evidence".to_string(),
                    "Background".to_string(),
                    "Methodology".to_string(),
                ]
            } else {
                cleaned_cats
            },
            created_at: now.clone(),
            updated_at: now,
        };
        self.state.projects.insert(0, project.clone());
        self.persist();
        project
    }

    pub fn rename_project(
        &mut self,
        project_id: &str,
        new_name: String,
        new_description: Option<String>,
        new_color_hex: Option<String>,
    ) {
        if let Some(proj) = self.state.projects.iter_mut().find(|p| p.id == project_id) {
            if !new_name.trim().is_empty() {
                proj.name = new_name.trim().to_string();
            }
            if let Some(desc) = new_description {
                proj.description = desc.trim().to_string();
            }
            if let Some(col) = new_color_hex {
                if !col.trim().is_empty() {
                    proj.color_hex = col;
                }
            }
            proj.updated_at = Utc::now().to_rfc3339();
            self.persist();
        }
    }

    pub fn duplicate_project(&mut self, project_id: &str) -> Option<ProjectCategory> {
        let orig = self
            .state
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .cloned()?;
        let now = Utc::now().to_rfc3339();
        let copy = ProjectCategory {
            id: Uuid::new_v4().to_string(),
            name: format!("{} (Copy)", orig.name),
            description: orig.description,
            color_hex: orig.color_hex,
            status: orig.status,
            categories: orig.categories,
            created_at: now.clone(),
            updated_at: now.clone(),
        };
        let orig_links: Vec<ProjectJournalLink> = self
            .state
            .project_links
            .iter()
            .filter(|l| l.project_id == project_id)
            .map(|l| ProjectJournalLink {
                project_id: copy.id.clone(),
                journal_id: l.journal_id.clone(),
                sub_category: l.sub_category.clone(),
                added_at: now.clone(),
            })
            .collect();
        self.state.projects.insert(0, copy.clone());
        self.state.project_links.extend(orig_links);
        self.persist();
        Some(copy)
    }

    pub fn delete_project(&mut self, project_id: &str) {
        self.state.projects.retain(|p| p.id != project_id);
        self.state
            .project_links
            .retain(|l| l.project_id != project_id);
        self.persist();
    }

    pub fn add_project_subcategory(&mut self, project_id: &str, category_name: &str) {
        let trimmed = category_name.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(proj) = self.state.projects.iter_mut().find(|p| p.id == project_id) {
            if !proj
                .categories
                .iter()
                .any(|c| c.eq_ignore_ascii_case(trimmed))
            {
                proj.categories.push(trimmed.to_string());
                proj.updated_at = Utc::now().to_rfc3339();
                self.persist();
            }
        }
    }

    pub fn set_project_status(&mut self, project_id: &str, status: ProjectStatus) {
        if let Some(proj) = self.state.projects.iter_mut().find(|p| p.id == project_id) {
            proj.status = status;
            proj.updated_at = Utc::now().to_rfc3339();
            self.persist();
        }
    }

    pub fn assign_journal_to_project(
        &mut self,
        project_id: &str,
        article: &JournalArticle,
        sub_category: Option<&str>,
    ) {
        self.save_article(article.clone());
        let default_cat = self
            .state
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .and_then(|p| p.categories.first())
            .cloned()
            .unwrap_or_else(|| "Key Evidence".to_string());

        let chosen_cat = sub_category
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or(default_cat);

        if let Some(proj) = self.state.projects.iter_mut().find(|p| p.id == project_id) {
            if !proj.categories.contains(&chosen_cat) {
                proj.categories.push(chosen_cat.clone());
            }
            proj.updated_at = Utc::now().to_rfc3339();
        }

        if let Some(existing) = self
            .state
            .project_links
            .iter_mut()
            .find(|l| l.project_id == project_id && l.journal_id == article.id)
        {
            existing.sub_category = chosen_cat;
        } else {
            self.state.project_links.push(ProjectJournalLink {
                project_id: project_id.to_string(),
                journal_id: article.id.clone(),
                sub_category: chosen_cat,
                added_at: Utc::now().to_rfc3339(),
            });
        }
        self.persist();
    }

    pub fn remove_journal_from_project(&mut self, project_id: &str, journal_id: &str) {
        self.state
            .project_links
            .retain(|l| !(l.project_id == project_id && l.journal_id == journal_id));
        self.persist();
    }

    // ─── Highlights & Multi-Question Study Categorization ────────────────

    pub fn create_highlight_category(
        &mut self,
        name: String,
        description: String,
        color_hex: String,
        initial_questions: Vec<String>,
    ) -> HighlightCategory {
        let cat = HighlightCategory {
            id: Uuid::new_v4().to_string(),
            name: if name.trim().is_empty() {
                "Untitled Study Topic".to_string()
            } else {
                name.trim().to_string()
            },
            description: description.trim().to_string(),
            color_hex: if color_hex.trim().is_empty() {
                "#D97706".to_string()
            } else {
                color_hex
            },
            questions: initial_questions
                .into_iter()
                .map(|q| q.trim().to_string())
                .filter(|q| !q.is_empty())
                .collect(),
            created_at: Utc::now().to_rfc3339(),
        };
        self.state.highlight_categories.insert(0, cat.clone());
        self.persist();
        cat
    }

    pub fn delete_highlight_category(&mut self, category_id: &str) {
        self.state
            .highlight_categories
            .retain(|c| c.id != category_id);
        for h in &mut self.state.highlights {
            if h.category_id.as_deref() == Some(category_id) {
                h.category_id = None;
            }
        }
        self.persist();
    }

    pub fn add_question_to_highlight_category(&mut self, category_id: &str, question: &str) {
        let trimmed = question.trim();
        if trimmed.is_empty() {
            return;
        }
        if let Some(cat) = self
            .state
            .highlight_categories
            .iter_mut()
            .find(|c| c.id == category_id)
        {
            if !cat
                .questions
                .iter()
                .any(|q| q.eq_ignore_ascii_case(trimmed))
            {
                cat.questions.push(trimmed.to_string());
                self.persist();
            }
        }
    }

    pub fn remove_question_from_highlight_category(&mut self, category_id: &str, question: &str) {
        if let Some(cat) = self
            .state
            .highlight_categories
            .iter_mut()
            .find(|c| c.id == category_id)
        {
            cat.questions.retain(|q| !q.eq_ignore_ascii_case(question));
            self.persist();
        }
    }

    /// Adds or updates a highlight (strictly deduplicated by journal_id + normalized text
    /// so clicking or re-highlighting the same passage NEVER creates duplicate entries!).
    pub fn add_highlight(
        &mut self,
        article: &JournalArticle,
        text: String,
        color: HighlightColor,
        note: String,
        question_context: Option<String>,
    ) -> UserHighlight {
        self.add_highlight_categorized(article, text, color, note, None, question_context)
    }

    pub fn add_highlight_categorized(
        &mut self,
        article: &JournalArticle,
        text: String,
        color: HighlightColor,
        note: String,
        category_id: Option<String>,
        question_context: Option<String>,
    ) -> UserHighlight {
        self.save_article(article.clone());
        let cleaned_text = text.trim().to_string();
        let cleaned_note = note.trim().to_string();
        let q_ctx = question_context
            .map(|q| q.trim().to_string())
            .filter(|q| !q.is_empty())
            .or_else(|| article.matched_question.clone());

        // If a category and question were provided, ensure the question is listed in that category
        if let (Some(cid), Some(q)) = (category_id.as_deref(), q_ctx.as_deref()) {
            self.add_question_to_highlight_category(cid, q);
        }

        let target_key = normalize_highlight_key(&article.id, &cleaned_text);
        if let Some(existing) = self
            .state
            .highlights
            .iter_mut()
            .find(|h| normalize_highlight_key(&h.journal_id, &h.text) == target_key)
        {
            existing.color = color;
            if !cleaned_note.is_empty() {
                existing.note = cleaned_note;
            }
            if category_id.is_some() {
                existing.category_id = category_id;
            }
            if q_ctx.is_some() {
                existing.question_context = q_ctx;
            }
            let updated = existing.clone();
            self.persist();
            return updated;
        }

        let highlight = UserHighlight {
            id: Uuid::new_v4().to_string(),
            journal_id: article.id.clone(),
            text: cleaned_text,
            color,
            note: cleaned_note,
            category_id,
            question_context: q_ctx,
            created_at: Utc::now().to_rfc3339(),
        };
        self.state.highlights.insert(0, highlight.clone());
        self.persist();
        highlight
    }

    pub fn update_highlight_assignment(
        &mut self,
        highlight_id: &str,
        category_id: Option<String>,
        question_context: Option<String>,
        color: Option<HighlightColor>,
    ) {
        if let (Some(cid), Some(q)) = (category_id.as_deref(), question_context.as_deref()) {
            if !q.trim().is_empty() {
                self.add_question_to_highlight_category(cid, q);
            }
        }
        if let Some(h) = self
            .state
            .highlights
            .iter_mut()
            .find(|item| item.id == highlight_id)
        {
            h.category_id = category_id;
            if let Some(q) = question_context {
                let qt = q.trim().to_string();
                h.question_context = if qt.is_empty() { None } else { Some(qt) };
            }
            if let Some(c) = color {
                h.color = c;
            }
            self.persist();
        }
    }

    pub fn delete_highlight(&mut self, highlight_id: &str) {
        self.state.highlights.retain(|h| h.id != highlight_id);
        self.persist();
    }

    pub fn project_ids_for_journal(&self, journal_id: &str) -> Vec<String> {
        self.state
            .project_links
            .iter()
            .filter(|l| l.journal_id == journal_id)
            .map(|l| l.project_id.clone())
            .collect()
    }

    pub fn highlights_for_journal(&self, journal_id: &str) -> Vec<&UserHighlight> {
        self.state
            .highlights
            .iter()
            .filter(|h| h.journal_id == journal_id)
            .collect()
    }
}
