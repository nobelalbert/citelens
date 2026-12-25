use crate::models::{
    AccessSettings, BookmarkRecord, HighlightColor, JournalArticle, ProjectCategory,
    ProjectJournalLink, ProjectStatus, SearchHistoryItem, UserHighlight, WorkspaceState,
};
use chrono::Utc;
use directories::ProjectDirs;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use uuid::Uuid;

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
        highlights: Vec::new(),
        articles: HashMap::new(),
        search_history: Vec::new(),
        settings: AccessSettings::default(),
    }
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
                if parsed.settings.enabled_sources.is_empty() {
                    parsed.settings.enabled_sources = AccessSettings::default().enabled_sources;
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
            self.state.articles.insert(merged.id.clone(), merged);
        } else {
            self.state.articles.insert(article.id.clone(), article);
        }
        self.persist();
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
            self.state.bookmarks.insert(
                0,
                BookmarkRecord {
                    journal_id: article.id.clone(),
                    saved_at: Utc::now().to_rfc3339(),
                    question_context: question_context.or_else(|| article.matched_question.clone()),
                    notes: String::new(),
                    tags: article.concepts.iter().take(3).cloned().collect(),
                },
            );
            self.persist();
            true
        }
    }

    pub fn update_bookmark_meta(&mut self, journal_id: &str, notes: String, tags: Vec<String>) {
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
            self.persist();
        }
    }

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

    pub fn add_highlight(
        &mut self,
        article: &JournalArticle,
        text: String,
        color: HighlightColor,
        note: String,
        question_context: Option<String>,
    ) -> UserHighlight {
        self.save_article(article.clone());
        let highlight = UserHighlight {
            id: Uuid::new_v4().to_string(),
            journal_id: article.id.clone(),
            text: text.trim().to_string(),
            color,
            note: note.trim().to_string(),
            question_context: question_context.or_else(|| article.matched_question.clone()),
            created_at: Utc::now().to_rfc3339(),
        };
        self.state.highlights.insert(0, highlight.clone());
        self.persist();
        highlight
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
