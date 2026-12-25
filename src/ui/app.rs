use crate::access::resolve_legitimate_journal_access;
use crate::citations::{
    build_project_markdown_report, format_apa_citation, format_bibtex_citation,
    format_ris_citation, ProjectExportEntry,
};
use crate::importer::import_local_reference_files;
use crate::models::{
    AccessStatus, FullTextFetchResult, JournalArticle, JournalSource, ProjectStatus,
    SearchFilters, SearchResponse, SortBy, UnpaywallResolution,
};
use crate::reader::fetch_article_full_text;
use crate::search::run_federated_scholarly_search;
use crate::storage::WorkspaceStore;
use crate::ui::bookmarks_view::{render_bookmarks_view, BookmarkAction, BookmarksViewState};
use crate::ui::highlights_view::{render_highlights_view, HighlightAction, HighlightsViewState};
use crate::ui::reader_view::{render_reader_pane, ReaderAction, ReaderViewState};
use crate::ui::sidebar_projects::{
    render_edit_project_modal, render_sidebar_projects, ProjectEditModalState,
    SidebarProjectAction,
};
use crate::ui::theme::{apply_theme, parse_hex_color, render_pill, Palette};
use eframe::egui;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke};
use std::collections::HashMap;
use std::fs;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

#[derive(Debug, Clone, PartialEq, Eq)]
enum ActiveView {
    Search,
    Bookmarks,
    Highlights,
    Project(String),
    Settings,
}

enum WorkerEvent {
    SearchComplete(SearchResponse),
    AccessResolved {
        journal_id: String,
        resolution: UnpaywallResolution,
    },
    FullTextLoaded(FullTextFetchResult),
}

const PROJECT_COLORS: &[(&str, &str)] = &[
    ("Indigo", "#4F46E5"),
    ("Teal", "#0D9488"),
    ("Amber", "#D97706"),
    ("Rose", "#E11D48"),
    ("Emerald", "#059669"),
    ("Sky", "#0284C7"),
    ("Violet", "#7C3AED"),
];

const EXAMPLE_QUESTIONS: &[&str] = &[
    "definisi kerja assembly dan jenis-jenis nya",
    "How does intermittent fasting affect insulin sensitivity in adults?",
    "How do transformer attention mechanisms scale to long context reasoning?",
    "What materials improve solid-state lithium battery ionic conductivity?",
];

pub struct CiteLensApp {
    store: WorkspaceStore,
    dark_mode: bool,
    active_view: ActiveView,

    // Search state
    question_input: String,
    filters: SearchFilters,
    year_from_input: String,
    year_to_input: String,
    searching: bool,
    last_search: Option<SearchResponse>,

    // Selected journal reader state
    selected_article: Option<JournalArticle>,
    reader_state: ReaderViewState,
    resolving_access_id: Option<String>,
    fetching_full_text_id: Option<String>,
    access_resolutions: HashMap<String, UnpaywallResolution>,

    // Dedicated View States
    bookmarks_state: BookmarksViewState,
    highlights_state: HighlightsViewState,
    project_edit_modal: ProjectEditModalState,

    // Project view / create modal state
    show_new_project_modal: bool,
    new_project_name: String,
    new_project_desc: String,
    new_project_color: String,
    new_project_cats: String,
    project_subcat_filter: String,
    new_subcat_input: String,

    // Status banner / toast
    toast_message: Option<String>,

    // Background worker channel
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,
}

impl CiteLensApp {
    pub fn new(store: WorkspaceStore) -> Self {
        let (tx, rx) = mpsc::channel();
        let mut reader_state = ReaderViewState::default();
        if let Some(first_proj) = store.state.projects.first() {
            reader_state.assign_project_id = first_proj.id.clone();
            reader_state.assign_subcat = first_proj
                .categories
                .first()
                .cloned()
                .unwrap_or_else(|| "Key Evidence".to_string());
        }
        if let Some(first_bm_cat) = store.state.bookmark_categories.first() {
            reader_state.bookmark_category = first_bm_cat.clone();
        }
        if let Some(first_hl_cat) = store.state.highlight_categories.first() {
            reader_state.selected_hl_category_id = Some(first_hl_cat.id.clone());
        }

        Self {
            store,
            dark_mode: false,
            active_view: ActiveView::Search,
            question_input: String::new(),
            filters: SearchFilters::default(),
            year_from_input: String::new(),
            year_to_input: String::new(),
            searching: false,
            last_search: None,
            selected_article: None,
            reader_state,
            resolving_access_id: None,
            fetching_full_text_id: None,
            access_resolutions: HashMap::new(),
            bookmarks_state: BookmarksViewState::default(),
            highlights_state: HighlightsViewState::default(),
            project_edit_modal: ProjectEditModalState::default(),
            show_new_project_modal: false,
            new_project_name: String::new(),
            new_project_desc: String::new(),
            new_project_color: "#4F46E5".to_string(),
            new_project_cats: "Key Evidence, Background, Methodology".to_string(),
            project_subcat_filter: "All".to_string(),
            new_subcat_input: String::new(),
            toast_message: None,
            tx,
            rx,
        }
    }

    fn select_article_for_reading(&mut self, article: JournalArticle, ctx: &egui::Context) {
        // Prefer stored copy if it already has cached full text
        let merged = if let Some(stored) = self.store.state.articles.get(&article.id) {
            let mut next = article;
            if next.full_text_sections.is_empty() && !stored.full_text_sections.is_empty() {
                next.full_text_sections = stored.full_text_sections.clone();
                next.full_text_source = stored.full_text_source.clone();
                if next.full_text_excerpt.is_none() {
                    next.full_text_excerpt = stored.full_text_excerpt.clone();
                }
            }
            next
        } else {
            article
        };

        let should_auto_fetch = merged.full_text_sections.is_empty()
            && (matches!(
                merged.oa_status,
                AccessStatus::OpenAccess | AccessStatus::GreenOaFound | AccessStatus::LocalFile
            ) || merged.pdf_url.is_some());

        self.reader_state.show_selection_popup = false;
        self.reader_state.active_selection_text = None;
        self.selected_article = Some(merged.clone());

        if should_auto_fetch {
            self.trigger_full_text_fetch(&merged, ctx);
        }
    }

    fn trigger_search(&mut self, ctx: &egui::Context) {
        let q = self.question_input.trim().to_string();
        if q.is_empty() || self.searching {
            return;
        }
        self.filters.year_from = self.year_from_input.trim().parse::<i32>().ok();
        self.filters.year_to = self.year_to_input.trim().parse::<i32>().ok();

        self.searching = true;
        self.toast_message = Some(
            "Searching credible journals across OpenAlex, Crossref, Europe PMC & arXiv..."
                .to_string(),
        );

        let filters = self.filters.clone();
        let settings = self.store.state.settings.clone();
        let local_articles: Vec<JournalArticle> = self
            .store
            .state
            .articles
            .values()
            .filter(|a| a.sources.contains(&JournalSource::LocalImport))
            .cloned()
            .collect();
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();

        thread::spawn(move || {
            let response = match catch_unwind(AssertUnwindSafe(|| {
                run_federated_scholarly_search(&q, &filters, &settings, &local_articles)
            })) {
                Ok(resp) => resp,
                Err(payload) => {
                    let msg = if let Some(s) = payload.downcast_ref::<&str>() {
                        (*s).to_string()
                    } else if let Some(s) = payload.downcast_ref::<String>() {
                        s.clone()
                    } else {
                        "Unexpected error during scholarly search".to_string()
                    };
                    SearchResponse {
                        question: q,
                        extracted_keywords: Vec::new(),
                        results: Vec::new(),
                        source_stats: vec![crate::models::SourceFetchStat {
                            source: JournalSource::OpenAlex,
                            count: 0,
                            ok: false,
                            message: Some(format!("Search worker recovered from error: {msg}")),
                        }],
                        took_ms: 0,
                    }
                }
            };
            let _ = tx.send(WorkerEvent::SearchComplete(response));
            ctx_clone.request_repaint();
        });
    }

    fn trigger_access_resolution(&mut self, article: &JournalArticle, ctx: &egui::Context) {
        let Some(doi) = article.doi.clone() else {
            self.toast_message =
                Some("This reference does not have a DOI to resolve via Unpaywall.".to_string());
            return;
        };
        let journal_id = article.id.clone();
        self.resolving_access_id = Some(journal_id.clone());
        let settings = self.store.state.settings.clone();
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();

        thread::spawn(move || {
            let resolution = match catch_unwind(AssertUnwindSafe(|| {
                resolve_legitimate_journal_access(&doi, &settings)
            })) {
                Ok(res) => res,
                Err(_) => UnpaywallResolution {
                    doi,
                    is_oa: false,
                    oa_status_label: "Access resolution failed unexpectedly; try again or open DOI directly.".to_string(),
                    best_pdf_url: None,
                    best_landing_url: None,
                    host_type: None,
                    license: None,
                    version: None,
                    institutional_proxy_url: None,
                    openurl_resolver_url: None,
                },
            };
            let _ = tx.send(WorkerEvent::AccessResolved {
                journal_id,
                resolution,
            });
            ctx_clone.request_repaint();
        });
    }

    fn trigger_full_text_fetch(&mut self, article: &JournalArticle, ctx: &egui::Context) {
        if self.fetching_full_text_id.as_deref() == Some(article.id.as_str()) {
            return;
        }
        self.fetching_full_text_id = Some(article.id.clone());
        self.toast_message = Some("Loading full journal text in app...".to_string());

        let article_clone = article.clone();
        let settings = self.store.state.settings.clone();
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();

        thread::spawn(move || {
            let fallback_id = article_clone.id.clone();
            let result = match catch_unwind(AssertUnwindSafe(|| {
                fetch_article_full_text(&article_clone, &settings)
            })) {
                Ok(res) => res,
                Err(_) => FullTextFetchResult {
                    journal_id: fallback_id,
                    sections: Vec::new(),
                    plain_text: String::new(),
                    source_label: "Abstract Fallback".to_string(),
                    success: false,
                    note: "Full-text loader recovered from an unexpected error; showing abstract."
                        .to_string(),
                },
            };
            let _ = tx.send(WorkerEvent::FullTextLoaded(result));
            ctx_clone.request_repaint();
        });
    }

    fn poll_worker_events(&mut self, ctx: &egui::Context) {
        while let Ok(evt) = self.rx.try_recv() {
            match evt {
                WorkerEvent::SearchComplete(resp) => {
                    self.searching = false;
                    self.store
                        .record_search_history(&resp.question, resp.results.len());
                    let first_art = resp.results.first().cloned();
                    self.toast_message = Some(format!(
                        "Found {} credible journal references in {} ms.",
                        resp.results.len(),
                        resp.took_ms
                    ));
                    self.last_search = Some(resp);
                    if let Some(first) = first_art {
                        self.select_article_for_reading(first, ctx);
                    }
                }
                WorkerEvent::AccessResolved {
                    journal_id,
                    resolution,
                } => {
                    self.resolving_access_id = None;
                    if resolution.is_oa {
                        if let Some(sel) = &mut self.selected_article {
                            if sel.id == journal_id {
                                sel.oa_status = AccessStatus::GreenOaFound;
                                if resolution.best_pdf_url.is_some() {
                                    sel.pdf_url = resolution.best_pdf_url.clone();
                                }
                                sel.oa_source_note = Some(resolution.oa_status_label.clone());
                                self.store.save_article(sel.clone());
                            }
                        }
                        if let Some(sr) = &mut self.last_search {
                            for art in &mut sr.results {
                                if art.id == journal_id {
                                    art.oa_status = AccessStatus::GreenOaFound;
                                    if resolution.best_pdf_url.is_some() {
                                        art.pdf_url = resolution.best_pdf_url.clone();
                                    }
                                    art.oa_source_note = Some(resolution.oa_status_label.clone());
                                }
                            }
                        }
                    }
                    self.toast_message = Some(resolution.oa_status_label.clone());
                    self.access_resolutions.insert(journal_id, resolution);
                }
                WorkerEvent::FullTextLoaded(ft) => {
                    if self.fetching_full_text_id.as_deref() == Some(ft.journal_id.as_str()) {
                        self.fetching_full_text_id = None;
                    }
                    if ft.success {
                        self.store.update_article_full_text(
                            &ft.journal_id,
                            ft.sections.clone(),
                            ft.plain_text.clone(),
                            ft.source_label.clone(),
                        );
                        if let Some(sel) = &mut self.selected_article {
                            if sel.id == ft.journal_id {
                                sel.full_text_sections = ft.sections.clone();
                                sel.full_text_excerpt = Some(ft.plain_text.clone());
                                sel.full_text_source = Some(ft.source_label.clone());
                            }
                        }
                        if let Some(sr) = &mut self.last_search {
                            for art in &mut sr.results {
                                if art.id == ft.journal_id {
                                    art.full_text_sections = ft.sections.clone();
                                    art.full_text_excerpt = Some(ft.plain_text.clone());
                                    art.full_text_source = Some(ft.source_label.clone());
                                }
                            }
                        }
                    }
                    self.toast_message = Some(ft.note);
                }
            }
        }
    }

    fn import_files_dialog(&mut self, target_project_id: Option<String>, ctx: &egui::Context) {
        let picked = rfd::FileDialog::new()
            .set_title("Import Subscribed PDFs or Reference Files (.pdf, .bib, .ris, .txt, .md)")
            .add_filter(
                "Journal & Reference Files",
                &["pdf", "bib", "ris", "txt", "md"],
            )
            .pick_files();

        let Some(paths) = picked else { return };
        let res = import_local_reference_files(&paths);
        let count = res.imported_articles.len();

        for art in &res.imported_articles {
            self.store.save_article(art.clone());
            if let Some(pid) = &target_project_id {
                self.store.assign_journal_to_project(pid, art, None);
            }
        }
        if let Some(first) = res.imported_articles.first() {
            self.select_article_for_reading(first.clone(), ctx);
        }

        if res.warnings.is_empty() {
            self.toast_message = Some(format!(
                "Imported {count} local journal file(s) into your workspace."
            ));
        } else {
            self.toast_message = Some(format!(
                "Imported {count} file(s). Notes: {}",
                res.warnings.join(" | ")
            ));
        }
    }

    fn export_project_dialog(&mut self, project_id: &str, format: &str) {
        let Some(project) = self
            .store
            .state
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .cloned()
        else {
            return;
        };

        let (ext, filter_name) = match format {
            "bibtex" => ("bib", "BibTeX Bibliography"),
            "ris" => ("ris", "RIS Reference File"),
            _ => ("md", "Markdown Research Report"),
        };

        let slug: String = project
            .name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() {
                    c.to_ascii_lowercase()
                } else {
                    '-'
                }
            })
            .collect();

        let save_path = rfd::FileDialog::new()
            .set_title(format!("Export {} ({})", project.name, ext.to_uppercase()))
            .set_file_name(format!("{slug}.{ext}"))
            .add_filter(filter_name, &[ext])
            .save_file();

        let Some(path) = save_path else { return };

        let links: Vec<_> = self
            .store
            .state
            .project_links
            .iter()
            .filter(|l| l.project_id == project_id)
            .collect();

        let output = match format {
            "bibtex" => links
                .iter()
                .filter_map(|l| self.store.state.articles.get(&l.journal_id))
                .map(format_bibtex_citation)
                .collect::<Vec<_>>()
                .join("\n\n"),
            "ris" => links
                .iter()
                .filter_map(|l| self.store.state.articles.get(&l.journal_id))
                .map(format_ris_citation)
                .collect::<Vec<_>>()
                .join("\n\n"),
            _ => {
                let entries: Vec<ProjectExportEntry<'_>> = links
                    .iter()
                    .filter_map(|l| {
                        let article = self.store.state.articles.get(&l.journal_id)?;
                        let highlights = self.store.highlights_for_journal(&l.journal_id);
                        let bm = self
                            .store
                            .state
                            .bookmarks
                            .iter()
                            .find(|b| b.journal_id == l.journal_id);
                        Some(ProjectExportEntry {
                            article,
                            sub_category: &l.sub_category,
                            highlights,
                            question_context: bm
                                .and_then(|b| b.question_context.as_deref())
                                .or(article.matched_question.as_deref()),
                            notes: bm.map(|b| b.notes.as_str()),
                        })
                    })
                    .collect();
                build_project_markdown_report(&project, &entries)
            }
        };

        match fs::write(&path, output) {
            Ok(_) => {
                self.toast_message = Some(format!("Exported project to {}", path.display()));
            }
            Err(e) => {
                self.toast_message = Some(format!("Export failed: {e}"));
            }
        }
    }

    fn copy_to_clipboard(&mut self, ctx: &egui::Context, text: String, label: &str) {
        ctx.copy_text(text);
        self.toast_message = Some(format!("Copied {label} to clipboard."));
    }

    fn open_url(&mut self, url: &str) {
        if let Err(e) = open::that(url) {
            self.toast_message = Some(format!("Could not open link: {e}"));
        }
    }

    fn render_sidebar(&mut self, ctx: &egui::Context, palette: Palette) {
        let mut deferred_project_actions: Vec<SidebarProjectAction> = Vec::new();
        let mut rerun_question: Option<String> = None;

        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(252.0)
            .frame(
                egui::Frame::NONE
                    .fill(palette.bg_sidebar)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                // Brand Header
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new("CiteLens")
                                .size(21.0)
                                .strong()
                                .color(palette.accent),
                        );
                        ui.label(
                            RichText::new("Rust Scholarly Q&A Workspace")
                                .size(11.0)
                                .color(palette.text_muted),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let toggle_label = if self.dark_mode { "Light" } else { "Dark" };
                        if ui.small_button(toggle_label).clicked() {
                            self.dark_mode = !self.dark_mode;
                        }
                    });
                });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);

                // Primary Nav
                let bm_count = self.store.state.bookmarks.len();
                let hl_count = self.store.state.highlights.len();

                self.nav_button(ui, palette, "Ask & Search", ActiveView::Search, None);
                self.nav_button(
                    ui,
                    palette,
                    "Bookmarks",
                    ActiveView::Bookmarks,
                    Some(bm_count),
                );
                self.nav_button(
                    ui,
                    palette,
                    "Highlights",
                    ActiveView::Highlights,
                    Some(hl_count),
                );
                self.nav_button(
                    ui,
                    palette,
                    "Paid & Sources",
                    ActiveView::Settings,
                    None,
                );

                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("PROJECTS")
                            .size(11.0)
                            .strong()
                            .color(palette.text_muted),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("+ New").clicked() {
                            self.show_new_project_modal = true;
                        }
                    });
                });
                ui.add_space(4.0);

                let active_pid = match &self.active_view {
                    ActiveView::Project(id) => Some(id.as_str()),
                    _ => None,
                };
                egui::ScrollArea::vertical()
                    .id_salt("sidebar_projects")
                    .max_height(240.0)
                    .show(ui, |ui| {
                        deferred_project_actions = render_sidebar_projects(
                            ui,
                            &mut self.store,
                            active_pid,
                            &mut self.project_edit_modal,
                            palette,
                        );
                    });

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(6.0);

                ui.label(
                    RichText::new("RECENT QUESTIONS")
                        .size(11.0)
                        .strong()
                        .color(palette.text_muted),
                );
                ui.add_space(4.0);

                let history = self.store.state.search_history.clone();
                egui::ScrollArea::vertical()
                    .id_salt("sidebar_history")
                    .show(ui, |ui| {
                        if history.is_empty() {
                            ui.label(
                                RichText::new("Your searched research questions appear here.")
                                    .size(11.5)
                                    .color(palette.text_muted),
                            );
                        } else {
                            for h in history.iter().take(12) {
                                let short: String = h.question.chars().take(46).collect();
                                let display = if h.question.chars().count() > 46 {
                                    format!("{short}...")
                                } else {
                                    short
                                };
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(display)
                                                .size(12.0)
                                                .color(palette.text_secondary),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .frame(false),
                                    )
                                    .on_hover_text(&h.question)
                                    .clicked()
                                {
                                    rerun_question = Some(h.question.clone());
                                }
                            }
                        }
                    });
            });

        // Apply sidebar project context menu actions
        for act in deferred_project_actions {
            match act {
                SidebarProjectAction::SelectProject(pid) => {
                    self.active_view = ActiveView::Project(pid);
                    self.project_subcat_filter = "All".to_string();
                }
                SidebarProjectAction::ImportIntoProject(pid) => {
                    self.import_files_dialog(Some(pid), ctx);
                }
                SidebarProjectAction::ExportProject { project_id, format } => {
                    self.export_project_dialog(&project_id, format);
                }
                SidebarProjectAction::DeletedProject(pid) => {
                    if self.active_view == ActiveView::Project(pid) {
                        self.active_view = ActiveView::Search;
                    }
                }
                SidebarProjectAction::Toast(msg) => {
                    self.toast_message = Some(msg);
                }
            }
        }

        if let Some(q) = rerun_question {
            self.question_input = q;
            self.active_view = ActiveView::Search;
            self.trigger_search(ctx);
        }
    }

    fn nav_button(
        &mut self,
        ui: &mut egui::Ui,
        palette: Palette,
        label: &str,
        target: ActiveView,
        badge: Option<usize>,
    ) {
        let active = self.active_view == target;
        let fill = if active {
            palette.accent_soft
        } else {
            Color32::TRANSPARENT
        };
        let text_color = if active {
            palette.accent
        } else {
            palette.text_primary
        };

        let resp = egui::Frame::NONE
            .fill(fill)
            .corner_radius(CornerRadius::same(7))
            .inner_margin(Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(label).size(13.5).strong().color(text_color));
                    if let Some(count) = badge {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            render_pill(
                                ui,
                                &count.to_string(),
                                if active {
                                    palette.accent
                                } else {
                                    palette.bg_subtle
                                },
                                if active {
                                    Color32::WHITE
                                } else {
                                    palette.text_secondary
                                },
                            );
                        });
                    }
                });
            })
            .response
            .interact(egui::Sense::click());

        if resp.clicked() {
            self.active_view = target;
        }
    }

    fn render_search_view(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, palette: Palette) {
        // Question Search Header Card
        egui::Frame::NONE
            .fill(palette.bg_card)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Ask a Research Question")
                            .size(16.5)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Import Local PDF / BibTeX / RIS").clicked() {
                            self.import_files_dialog(None, ctx);
                        }
                    });
                });
                ui.label(
                    RichText::new("Context-aware bilingual (EN/ID) scholarly search. Highlights exact passages answering your question and lets you read papers in-app.")
                        .size(12.0)
                        .color(palette.text_muted),
                );
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    let edit = ui.add_sized(
                        [ui.available_width() - 124.0, 34.0],
                        egui::TextEdit::singleline(&mut self.question_input)
                            .hint_text("e.g., definisi kerja assembly dan jenis-jenis nya  OR  How does intermittent fasting affect insulin sensitivity?")
                            .font(egui::TextStyle::Body),
                    );
                    let enter_pressed =
                        edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                    let btn_label = if self.searching {
                        "Searching..."
                    } else {
                        "Find Journals"
                    };
                    let search_clicked = ui
                        .add_enabled(
                            !self.searching && !self.question_input.trim().is_empty(),
                            egui::Button::new(
                                RichText::new(btn_label).strong().color(Color32::WHITE),
                            )
                            .fill(palette.accent)
                            .min_size(egui::vec2(114.0, 34.0)),
                        )
                        .clicked();

                    if enter_pressed || search_clicked {
                        self.trigger_search(ctx);
                    }
                });

                ui.add_space(6.0);
                // Filter Row
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Sort:").size(12.0).color(palette.text_muted));
                    egui::ComboBox::from_id_salt("sort_combo")
                        .selected_text(self.filters.sort_by.label())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.filters.sort_by,
                                SortBy::Relevance,
                                SortBy::Relevance.label(),
                            );
                            ui.selectable_value(
                                &mut self.filters.sort_by,
                                SortBy::Citations,
                                SortBy::Citations.label(),
                            );
                            ui.selectable_value(
                                &mut self.filters.sort_by,
                                SortBy::Newest,
                                SortBy::Newest.label(),
                            );
                        });

                    ui.separator();
                    ui.label(RichText::new("Year:").size(12.0).color(palette.text_muted));
                    ui.add_sized(
                        [56.0, 22.0],
                        egui::TextEdit::singleline(&mut self.year_from_input).hint_text("From"),
                    );
                    ui.label("-");
                    ui.add_sized(
                        [56.0, 22.0],
                        egui::TextEdit::singleline(&mut self.year_to_input).hint_text("To"),
                    );

                    ui.separator();
                    ui.checkbox(&mut self.filters.open_access_only, "Open Access / Local only");
                });
            });

        ui.add_space(10.0);

        // Source stats bar if search completed
        if let Some(resp) = &self.last_search {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} journals matched in {} ms",
                        resp.results.len(),
                        resp.took_ms
                    ))
                    .size(12.0)
                    .strong()
                    .color(palette.text_secondary),
                );
                if !resp.extracted_keywords.is_empty() {
                    render_pill(
                        ui,
                        &format!("Focus: {}", resp.extracted_keywords.join(", ")),
                        palette.accent_soft,
                        palette.accent,
                    );
                }
                for stat in &resp.source_stats {
                    let (bg, fg) = if stat.ok {
                        (palette.bg_subtle, palette.text_secondary)
                    } else {
                        (palette.danger.linear_multiply(0.18), palette.danger)
                    };
                    let label = if stat.ok {
                        format!("{}: {}", stat.source.label(), stat.count)
                    } else {
                        format!("{}: offline", stat.source.label())
                    };
                    render_pill(ui, &label, bg, fg);
                }
            });
            ui.add_space(6.0);
        }

        // Empty state with example questions
        if self.last_search.is_none() && !self.searching && self.selected_article.is_none() {
            egui::Frame::NONE
                .fill(palette.bg_card)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("Try asking a research question:")
                            .size(14.5)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.add_space(8.0);
                    let mut chosen: Option<String> = None;
                    for q in EXAMPLE_QUESTIONS {
                        if ui.button(RichText::new(*q).color(palette.accent)).clicked() {
                            chosen = Some((*q).to_string());
                        }
                    }
                    if let Some(q) = chosen {
                        self.question_input = q;
                        self.trigger_search(ctx);
                    }
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("Credible Sources Enabled: OpenAlex, Crossref (Nature, Science, Elsevier, Springer, Wiley, IEEE, Lancet), Europe PMC / PubMed, arXiv — plus Unpaywall Legal OA, In-App Full Paper Reader & Institutional Proxy support.")
                            .size(12.0)
                            .color(palette.text_muted),
                    );
                });
            return;
        }

        // Split Pane: Results List (left) + Full In-App Journal Reader (right)
        let avail_w = ui.available_width();
        let avail_h = ui.available_height();
        let has_results = self.last_search.is_some() || self.searching;
        let left_w = if self.selected_article.is_some() && has_results {
            (avail_w * 0.42).max(320.0)
        } else if has_results {
            avail_w
        } else {
            0.0
        };

        let mut reader_actions: Vec<ReaderAction> = Vec::new();
        let mut clicked_article: Option<JournalArticle> = None;

        ui.horizontal_top(|ui| {
            // Results Column
            if has_results {
                ui.allocate_ui_with_layout(
                    egui::vec2(left_w, avail_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("search_results_list")
                            .show(ui, |ui| {
                                if self.searching {
                                    ui.add_space(24.0);
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(
                                            RichText::new("Querying peer-reviewed sources & scoring context-aware answer highlights...")
                                                .color(palette.text_secondary),
                                        );
                                    });
                                } else if let Some(resp) = self.last_search.clone() {
                                    if resp.results.is_empty() {
                                        ui.label(
                                            RichText::new("No journals matched this query. Try broadening your question or disabling the Open Access filter.")
                                                .color(palette.text_muted),
                                        );
                                    }
                                    for article in &resp.results {
                                        if let Some(sel) =
                                            self.render_result_card(ctx, ui, palette, article)
                                        {
                                            clicked_article = Some(sel);
                                        }
                                        ui.add_space(8.0);
                                    }
                                }
                            });
                    },
                );
            }

            // Full In-App Reader & Block-Text Highlighter Column
            if let Some(selected) = self.selected_article.clone() {
                if has_results {
                    ui.add_space(10.0);
                }
                let right_w = if has_results {
                    (avail_w - left_w - 14.0).max(340.0)
                } else {
                    avail_w
                };
                let is_resolving =
                    self.resolving_access_id.as_deref() == Some(selected.id.as_str());
                let is_fetching_ft =
                    self.fetching_full_text_id.as_deref() == Some(selected.id.as_str());
                let res_opt = self.access_resolutions.get(&selected.id).cloned();
                let cur_q = self.question_input.clone();

                ui.allocate_ui_with_layout(
                    egui::vec2(right_w, avail_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        reader_actions = render_reader_pane(
                            ctx,
                            ui,
                            &mut self.store,
                            &mut self.reader_state,
                            &selected,
                            is_resolving,
                            is_fetching_ft,
                            res_opt.as_ref(),
                            &cur_q,
                            palette,
                        );
                    },
                );
            }
        });

        if let Some(art) = clicked_article {
            self.select_article_for_reading(art, ctx);
        }

        for act in reader_actions {
            match act {
                ReaderAction::ResolveAccess(art) => self.trigger_access_resolution(&art, ctx),
                ReaderAction::FetchFullText(art) => self.trigger_full_text_fetch(&art, ctx),
                ReaderAction::OpenUrl(url) => self.open_url(&url),
                ReaderAction::CopyText { text, label } => {
                    self.copy_to_clipboard(ctx, text, &label)
                }
                ReaderAction::Toast(msg) => self.toast_message = Some(msg),
            }
        }
    }

    fn render_result_card(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        palette: Palette,
        article: &JournalArticle,
    ) -> Option<JournalArticle> {
        let mut clicked = None;
        let is_selected = self
            .selected_article
            .as_ref()
            .map(|a| a.id == article.id)
            .unwrap_or(false);
        let is_bookmarked = self.store.is_bookmarked(&article.id);
        let border_color = if is_selected {
            palette.accent
        } else {
            palette.border
        };

        egui::Frame::NONE
            .fill(if is_selected {
                palette.bg_card_hover
            } else {
                palette.bg_card
            })
            .stroke(Stroke::new(
                if is_selected { 1.6_f32 } else { 1.0_f32 },
                border_color,
            ))
            .corner_radius(CornerRadius::same(9))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                // Top Metadata Pills
                ui.horizontal_wrapped(|ui| {
                    let (abg, afg) = palette.access_badge_colors(article.oa_status);
                    render_pill(ui, article.oa_status.label(), abg, afg);
                    render_pill(
                        ui,
                        &format!("Credibility {}/100", article.credibility_score),
                        palette.bg_subtle,
                        palette.text_secondary,
                    );
                    if article.citation_count > 0 {
                        render_pill(
                            ui,
                            &format!("{} citations", article.citation_count),
                            palette.bg_subtle,
                            palette.text_muted,
                        );
                    }
                });

                ui.add_space(4.0);
                // Clickable Title
                if ui
                    .add(
                        egui::Label::new(
                            RichText::new(&article.title)
                                .size(14.5)
                                .strong()
                                .color(palette.text_primary),
                        )
                        .sense(egui::Sense::click()),
                    )
                    .clicked()
                {
                    clicked = Some(article.clone());
                }

                // Venue + Year + Authors
                let year_str = article
                    .year
                    .map(|y| y.to_string())
                    .unwrap_or_else(|| "n.d.".to_string());
                let authors_str = if article.authors.is_empty() {
                    "Unknown Author".to_string()
                } else if article.authors.len() > 3 {
                    format!("{} et al.", article.authors[..3].join(", "))
                } else {
                    article.authors.join(", ")
                };
                ui.label(
                    RichText::new(format!(
                        "{} ({}) — {}",
                        article.journal_name, year_str, authors_str
                    ))
                    .size(11.5)
                    .color(palette.text_muted),
                );

                // Highlighted Answer Preview right inside the search card
                if let Some(top_hl) = article.auto_highlights.first() {
                    ui.add_space(6.0);
                    egui::Frame::NONE
                        .fill(palette.answer_bg)
                        .stroke(Stroke::new(1.0_f32, palette.answer_border))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!("HIGHLIGHTED ANSWER • {}", top_hl.reason))
                                    .size(10.5)
                                    .strong()
                                    .color(palette.answer_border),
                            );
                            ui.label(
                                RichText::new(format!("\"{}\"", top_hl.text))
                                    .size(12.2)
                                    .color(palette.answer_text),
                            );
                        });
                }

                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button("Read & Highlight").clicked() {
                        clicked = Some(article.clone());
                    }
                    let bm_label = if is_bookmarked {
                        "Bookmarked"
                    } else {
                        "Bookmark"
                    };
                    if ui.small_button(bm_label).clicked() {
                        let added = self.store.toggle_bookmark_in_category(
                            article,
                            article
                                .matched_question
                                .clone()
                                .or_else(|| Some(self.question_input.clone())),
                            Some(&self.reader_state.bookmark_category),
                        );
                        self.toast_message = Some(if added {
                            format!(
                                "Saved to Bookmarks ({}).",
                                self.reader_state.bookmark_category
                            )
                        } else {
                            "Removed from Bookmarks.".to_string()
                        });
                    }
                    if ui.small_button("Copy APA").clicked() {
                        self.copy_to_clipboard(ctx, format_apa_citation(article), "APA citation");
                    }
                });
            });

        clicked
    }

    fn render_project_view(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        palette: Palette,
        project_id: &str,
    ) {
        let Some(project) = self
            .store
            .state
            .projects
            .iter()
            .find(|p| p.id == project_id)
            .cloned()
        else {
            self.active_view = ActiveView::Search;
            return;
        };

        let accent_dot = parse_hex_color(&project.color_hex);

        // Project Header Card
        egui::Frame::NONE
            .fill(palette.bg_card)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 7.0, accent_dot);
                    ui.label(
                        RichText::new(&project.name)
                            .size(19.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Delete Project").clicked() {
                            self.store.delete_project(&project.id);
                            self.active_view = ActiveView::Search;
                            self.toast_message =
                                Some(format!("Deleted project '{}'.", project.name));
                        }
                        let mut status = project.status;
                        egui::ComboBox::from_id_salt("proj_status_combo")
                            .selected_text(status.label())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut status, ProjectStatus::Active, "Active");
                                ui.selectable_value(
                                    &mut status,
                                    ProjectStatus::Reviewing,
                                    "Reviewing",
                                );
                                ui.selectable_value(
                                    &mut status,
                                    ProjectStatus::Completed,
                                    "Completed",
                                );
                            });
                        if status != project.status {
                            self.store.set_project_status(&project.id, status);
                        }
                    });
                });

                if !project.description.is_empty() {
                    ui.label(
                        RichText::new(&project.description)
                            .size(12.5)
                            .color(palette.text_secondary),
                    );
                }

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Import PDF / BibTeX / RIS into Project").clicked() {
                        self.import_files_dialog(Some(project.id.clone()), ctx);
                    }
                    if ui.button("Export Markdown Report").clicked() {
                        self.export_project_dialog(&project.id, "markdown");
                    }
                    if ui.button("Export BibTeX").clicked() {
                        self.export_project_dialog(&project.id, "bibtex");
                    }
                    if ui.button("Export RIS").clicked() {
                        self.export_project_dialog(&project.id, "ris");
                    }
                });

                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("Categories:").size(12.0).color(palette.text_muted));
                    if ui
                        .selectable_label(self.project_subcat_filter == "All", "All")
                        .clicked()
                    {
                        self.project_subcat_filter = "All".to_string();
                    }
                    for cat in &project.categories {
                        if ui
                            .selectable_label(self.project_subcat_filter == *cat, cat)
                            .clicked()
                        {
                            self.project_subcat_filter = cat.clone();
                        }
                    }

                    ui.add_sized(
                        [140.0, 24.0],
                        egui::TextEdit::singleline(&mut self.new_subcat_input)
                            .hint_text("New category..."),
                    );
                    if ui.small_button("+ Add").clicked()
                        && !self.new_subcat_input.trim().is_empty()
                    {
                        self.store
                            .add_project_subcategory(&project.id, &self.new_subcat_input);
                        self.new_subcat_input.clear();
                    }
                });
            });

        ui.add_space(10.0);

        let links: Vec<_> = self
            .store
            .state
            .project_links
            .iter()
            .filter(|l| {
                l.project_id == project.id
                    && (self.project_subcat_filter == "All"
                        || l.sub_category == self.project_subcat_filter)
            })
            .cloned()
            .collect();

        if links.is_empty() {
            egui::Frame::NONE
                .fill(palette.bg_card)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(22))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("No journals in this project category yet.")
                            .size(14.5)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.label(
                        RichText::new("Search for questions in 'Ask & Search', open any journal, and assign it here — or click 'Import PDF / BibTeX / RIS into Project' above.")
                            .color(palette.text_muted),
                    );
                });
            return;
        }

        let mut remove_jid: Option<String> = None;
        let mut open_art: Option<JournalArticle> = None;

        egui::ScrollArea::vertical()
            .id_salt("project_journals_scroll")
            .show(ui, |ui| {
                for link in &links {
                    let Some(article) = self.store.state.articles.get(&link.journal_id).cloned()
                    else {
                        continue;
                    };
                    let hl_count = self.store.highlights_for_journal(&article.id).len();

                    egui::Frame::NONE
                        .fill(palette.bg_card)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                render_pill(
                                    ui,
                                    &link.sub_category,
                                    accent_dot.linear_multiply(0.18),
                                    accent_dot,
                                );
                                let (abg, afg) = palette.access_badge_colors(article.oa_status);
                                render_pill(ui, article.oa_status.label(), abg, afg);
                                if hl_count > 0 {
                                    render_pill(
                                        ui,
                                        &format!("{hl_count} highlights"),
                                        palette.answer_bg,
                                        palette.answer_text,
                                    );
                                }
                            });

                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(&article.title)
                                    .size(14.5)
                                    .strong()
                                    .color(palette.text_primary),
                            );
                            ui.label(
                                RichText::new(format_apa_citation(&article))
                                    .size(11.5)
                                    .color(palette.text_muted),
                            );

                            if let Some(ah) = article.auto_highlights.first() {
                                ui.add_space(4.0);
                                egui::Frame::NONE
                                    .fill(palette.answer_bg)
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::same(7))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!("\"{}\"", ah.text))
                                                .size(12.0)
                                                .color(palette.answer_text),
                                        );
                                    });
                            }

                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                if ui.small_button("Open in Reader").clicked() {
                                    open_art = Some(article.clone());
                                }
                                if ui.small_button("Copy APA").clicked() {
                                    self.copy_to_clipboard(
                                        ctx,
                                        format_apa_citation(&article),
                                        "APA citation",
                                    );
                                }
                                let mut cat = link.sub_category.clone();
                                egui::ComboBox::from_id_salt(format!("recat_{}", article.id))
                                    .selected_text(&cat)
                                    .show_ui(ui, |ui| {
                                        for c in &project.categories {
                                            ui.selectable_value(&mut cat, c.clone(), c);
                                        }
                                    });
                                if cat != link.sub_category {
                                    self.store.assign_journal_to_project(
                                        &project.id,
                                        &article,
                                        Some(&cat),
                                    );
                                }
                                if ui.small_button("Remove").clicked() {
                                    remove_jid = Some(article.id.clone());
                                }
                            });
                        });
                    ui.add_space(8.0);
                }
            });

        if let Some(jid) = remove_jid {
            self.store.remove_journal_from_project(&project.id, &jid);
        }
        if let Some(art) = open_art {
            self.select_article_for_reading(art, ctx);
            self.active_view = ActiveView::Search;
        }
    }

    fn render_settings_view(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, palette: Palette) {
        egui::ScrollArea::vertical()
            .id_salt("settings_scroll")
            .show(ui, |ui| {
                ui.label(
                    RichText::new("Credible Sources & Legitimate Paid Journal Access")
                        .size(19.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.label(
                    RichText::new("CiteLens indexes both Open Access and subscription/paid journals (Nature, Science, Elsevier, Springer, Wiley, IEEE, The Lancet) via authoritative APIs and provides 100% legal access paths — never bypassing paywalls.")
                        .size(12.5)
                        .color(palette.text_secondary),
                );
                ui.add_space(12.0);

                // Card 1: Credible Web Sources
                egui::Frame::NONE
                    .fill(palette.bg_card)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("1. Active Scholarly Indexes")
                                .size(14.5)
                                .strong()
                                .color(palette.text_primary),
                        );
                        ui.add_space(6.0);
                        let sources = [
                            (
                                JournalSource::OpenAlex,
                                "OpenAlex — 250M+ peer-reviewed works, abstracts, citation counts & OA links",
                            ),
                            (
                                JournalSource::Crossref,
                                "Crossref — Authoritative DOI registry covering paid & OA publishers globally",
                            ),
                            (
                                JournalSource::EuropePmc,
                                "Europe PMC / PubMed — Peer-reviewed biomedical & life sciences full abstracts & XML",
                            ),
                            (
                                JournalSource::Arxiv,
                                "arXiv (Cornell) — Open-access CS, physics, math & quantitative biology papers",
                            ),
                        ];

                        let mut changed = false;
                        for (src, desc) in sources {
                            let mut enabled =
                                self.store.state.settings.enabled_sources.contains(&src);
                            if ui.checkbox(&mut enabled, desc).changed() {
                                if enabled {
                                    if !self.store.state.settings.enabled_sources.contains(&src) {
                                        self.store.state.settings.enabled_sources.push(src);
                                    }
                                } else if self.store.state.settings.enabled_sources.len() > 1 {
                                    self.store
                                        .state
                                        .settings
                                        .enabled_sources
                                        .retain(|s| *s != src);
                                }
                                changed = true;
                            }
                        }
                        if changed {
                            self.store.persist();
                        }
                    });

                ui.add_space(10.0);

                // Card 2: Paid / Subscription Journals via Legal OA + Institutional Proxy
                egui::Frame::NONE
                    .fill(palette.bg_card)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("2. Paid Journals — Unpaywall Legal OA & Institutional Library Proxy")
                                .size(14.5)
                                .strong()
                                .color(palette.text_primary),
                        );
                        ui.label(
                            RichText::new("When a journal is paywalled, CiteLens first checks Unpaywall for legal Green/Gold/Hybrid Open Access repository copies. You can also connect your university or organization's EZproxy / OpenURL resolver below.")
                                .size(12.0)
                                .color(palette.text_muted),
                        );
                        ui.add_space(8.0);

                        egui::Grid::new("proxy_grid")
                            .num_columns(2)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label("Unpaywall Email (polite pool):");
                                ui.add_sized(
                                    [360.0, 26.0],
                                    egui::TextEdit::singleline(
                                        &mut self.store.state.settings.unpaywall_email,
                                    )
                                    .hint_text("you@university.edu"),
                                );
                                ui.end_row();

                                ui.label("Institution / Library Name:");
                                ui.add_sized(
                                    [360.0, 26.0],
                                    egui::TextEdit::singleline(
                                        &mut self.store.state.settings.institution_name,
                                    )
                                    .hint_text("e.g., State University Library"),
                                );
                                ui.end_row();

                                ui.label("EZproxy Prefix URL:");
                                ui.add_sized(
                                    [360.0, 26.0],
                                    egui::TextEdit::singleline(
                                        &mut self.store.state.settings.institutional_proxy_prefix,
                                    )
                                    .hint_text("https://ezproxy.youruniversity.edu/login?url="),
                                );
                                ui.end_row();

                                ui.label("OpenURL Link Resolver Base:");
                                ui.add_sized(
                                    [360.0, 26.0],
                                    egui::TextEdit::singleline(
                                        &mut self.store.state.settings.openurl_resolver_base,
                                    )
                                    .hint_text("https://university.alma.exlibrisgroup.com/view/uresolver/..."),
                                );
                                ui.end_row();
                            });
                    });

                ui.add_space(10.0);

                // Card 3: Official Publisher API Keys
                egui::Frame::NONE
                    .fill(palette.bg_card)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(14))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new("3. Official Publisher API Keys (Optional)")
                                .size(14.5)
                                .strong()
                                .color(palette.text_primary),
                        );
                        ui.label(
                            RichText::new("Supply your own authorized API keys from dev.elsevier.com or dev.springernature.com to query paid publisher metadata directly.")
                                .size(12.0)
                                .color(palette.text_muted),
                        );
                        ui.add_space(8.0);

                        egui::Grid::new("apikey_grid")
                            .num_columns(2)
                            .spacing([12.0, 8.0])
                            .show(ui, |ui| {
                                ui.label("Elsevier ScienceDirect API Key:");
                                ui.add_sized(
                                    [360.0, 26.0],
                                    egui::TextEdit::singleline(
                                        &mut self.store.state.settings.elsevier_api_key,
                                    )
                                    .password(true)
                                    .hint_text("Optional X-ELS-APIKey"),
                                );
                                ui.end_row();

                                ui.label("Springer Nature Meta API Key:");
                                ui.add_sized(
                                    [360.0, 26.0],
                                    egui::TextEdit::singleline(
                                        &mut self.store.state.settings.springer_api_key,
                                    )
                                    .password(true)
                                    .hint_text("Optional Springer Nature API key"),
                                );
                                ui.end_row();
                            });

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Save Access Settings")
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(palette.accent),
                                )
                                .clicked()
                            {
                                self.store.persist();
                                self.toast_message =
                                    Some("Saved Paid & Institutional Access settings.".to_string());
                            }
                            if ui.button("Import Subscribed Local PDF / BibTeX / RIS").clicked() {
                                self.import_files_dialog(None, ctx);
                            }
                        });
                    });

                ui.add_space(10.0);
                ui.label(
                    RichText::new(format!(
                        "Workspace stored locally at: {}",
                        self.store.storage_path().display()
                    ))
                    .size(11.0)
                    .color(palette.text_muted),
                );
            });
    }

    fn render_new_project_modal(&mut self, ctx: &egui::Context, palette: Palette) {
        if !self.show_new_project_modal {
            return;
        }
        egui::Window::new("Create Research Project")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(380.0);
                ui.label("Project Name:");
                ui.add_sized(
                    [360.0, 28.0],
                    egui::TextEdit::singleline(&mut self.new_project_name)
                        .hint_text("e.g., Thesis: Manufacturing Assembly"),
                );
                ui.add_space(6.0);
                ui.label("Description:");
                ui.add_sized(
                    [360.0, 52.0],
                    egui::TextEdit::multiline(&mut self.new_project_desc)
                        .hint_text("Goals, scope, or primary research questions..."),
                );
                ui.add_space(6.0);
                ui.label("Sub-Categories (comma-separated):");
                ui.add_sized(
                    [360.0, 28.0],
                    egui::TextEdit::singleline(&mut self.new_project_cats),
                );
                ui.add_space(6.0);
                ui.label("Color:");
                ui.horizontal_wrapped(|ui| {
                    for (name, hex) in PROJECT_COLORS {
                        let col = parse_hex_color(hex);
                        let selected = self.new_project_color == *hex;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new(*name).size(11.5).color(Color32::WHITE),
                                )
                                .fill(col)
                                .stroke(Stroke::new(
                                    if selected { 2.0_f32 } else { 0.0_f32 },
                                    palette.text_primary,
                                )),
                            )
                            .clicked()
                        {
                            self.new_project_color = (*hex).to_string();
                        }
                    }
                });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !self.new_project_name.trim().is_empty(),
                            egui::Button::new(
                                RichText::new("Create Project")
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(palette.accent),
                        )
                        .clicked()
                    {
                        let cats: Vec<String> = self
                            .new_project_cats
                            .split(',')
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                        let created = self.store.create_project(
                            self.new_project_name.clone(),
                            self.new_project_desc.clone(),
                            self.new_project_color.clone(),
                            cats,
                        );
                        self.new_project_name.clear();
                        self.new_project_desc.clear();
                        self.show_new_project_modal = false;
                        self.active_view = ActiveView::Project(created.id);
                        self.project_subcat_filter = "All".to_string();
                        self.toast_message = Some(format!("Created project '{}'.", created.name));
                    }
                    if ui.button("Cancel").clicked() {
                        self.show_new_project_modal = false;
                    }
                });
            });
    }
}

impl eframe::App for CiteLensApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker_events(ctx);
        let palette = apply_theme(ctx, self.dark_mode);

        // Bottom status bar toast if present
        if let Some(msg) = self.toast_message.clone() {
            egui::TopBottomPanel::bottom("status_bar")
                .frame(
                    egui::Frame::NONE
                        .fill(palette.bg_sidebar)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .inner_margin(Margin::symmetric(14, 6)),
                )
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(msg).size(12.0).color(palette.text_secondary));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Dismiss").clicked() {
                                self.toast_message = None;
                            }
                        });
                    });
                });
        }

        self.render_sidebar(ctx, palette);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(palette.bg_canvas)
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| match self.active_view.clone() {
                ActiveView::Search => self.render_search_view(ctx, ui, palette),
                ActiveView::Bookmarks => {
                    let actions = render_bookmarks_view(
                        ui,
                        &mut self.store,
                        &mut self.bookmarks_state,
                        palette,
                    );
                    for act in actions {
                        match act {
                            BookmarkAction::OpenInReader(art) => {
                                self.select_article_for_reading(art, ctx);
                                self.active_view = ActiveView::Search;
                            }
                            BookmarkAction::CopyText { text, label } => {
                                self.copy_to_clipboard(ctx, text, &label);
                            }
                            BookmarkAction::Toast(msg) => {
                                self.toast_message = Some(msg);
                            }
                        }
                    }
                }
                ActiveView::Highlights => {
                    let actions = render_highlights_view(
                        ui,
                        &mut self.store,
                        &mut self.highlights_state,
                        palette,
                    );
                    for act in actions {
                        match act {
                            HighlightAction::OpenInReader(art) => {
                                self.select_article_for_reading(art, ctx);
                                self.active_view = ActiveView::Search;
                            }
                            HighlightAction::SearchQuestion(q) => {
                                self.question_input = q;
                                self.active_view = ActiveView::Search;
                                self.trigger_search(ctx);
                            }
                            HighlightAction::Toast(msg) => {
                                self.toast_message = Some(msg);
                            }
                        }
                    }
                }
                ActiveView::Project(pid) => self.render_project_view(ctx, ui, palette, &pid),
                ActiveView::Settings => self.render_settings_view(ctx, ui, palette),
            });

        self.render_new_project_modal(ctx, palette);
        if let Some(toast) =
            render_edit_project_modal(ctx, &mut self.store, &mut self.project_edit_modal, palette)
        {
            self.toast_message = Some(toast);
        }
    }
}
