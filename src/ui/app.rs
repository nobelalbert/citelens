use crate::access::{
    build_institutional_proxy_url, build_openurl_resolver_link, resolve_legitimate_journal_access,
};
use crate::citations::{
    build_project_markdown_report, format_apa_citation, format_bibtex_citation,
    format_ris_citation, ProjectExportEntry,
};
use crate::highlighter::split_into_sentences;
use crate::importer::import_local_reference_files;
use crate::models::{
    AccessStatus, HighlightColor, JournalArticle, JournalSource, ProjectStatus, SearchFilters,
    SearchResponse, SortBy, UnpaywallResolution,
};
use crate::search::run_federated_scholarly_search;
use crate::storage::WorkspaceStore;
use crate::ui::theme::{apply_theme, parse_hex_color, render_pill, Palette};
use eframe::egui;
use egui::{Color32, CornerRadius, Margin, RichText, Stroke};
use std::collections::HashMap;
use std::fs;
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
    "How does intermittent fasting affect insulin sensitivity in adults?",
    "How do transformer attention mechanisms scale to long context reasoning?",
    "What materials improve solid-state lithium battery ionic conductivity?",
    "How does sleep deprivation impact working memory consolidation?",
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
    selected_hl_color: HighlightColor,
    highlight_note_input: String,
    custom_highlight_text: String,
    assign_project_id: String,
    assign_subcat: String,
    resolving_access_id: Option<String>,
    access_resolutions: HashMap<String, UnpaywallResolution>,

    // Bookmarks view state
    bookmark_filter: String,
    editing_bookmark_id: Option<String>,
    editing_bookmark_notes: String,
    editing_bookmark_tags: String,

    // Highlights view state
    highlight_filter_text: String,
    highlight_filter_color: Option<HighlightColor>,

    // Project view / modal state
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
        let default_proj_id = store
            .state
            .projects
            .first()
            .map(|p| p.id.clone())
            .unwrap_or_default();
        let default_subcat = store
            .state
            .projects
            .first()
            .and_then(|p| p.categories.first().cloned())
            .unwrap_or_else(|| "Key Evidence".to_string());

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
            selected_hl_color: HighlightColor::Answer,
            highlight_note_input: String::new(),
            custom_highlight_text: String::new(),
            assign_project_id: default_proj_id,
            assign_subcat: default_subcat,
            resolving_access_id: None,
            access_resolutions: HashMap::new(),
            bookmark_filter: String::new(),
            editing_bookmark_id: None,
            editing_bookmark_notes: String::new(),
            editing_bookmark_tags: String::new(),
            highlight_filter_text: String::new(),
            highlight_filter_color: None,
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

    fn trigger_search(&mut self, ctx: &egui::Context) {
        let q = self.question_input.trim().to_string();
        if q.is_empty() || self.searching {
            return;
        }
        self.filters.year_from = self.year_from_input.trim().parse::<i32>().ok();
        self.filters.year_to = self.year_to_input.trim().parse::<i32>().ok();

        self.searching = true;
        self.toast_message = Some("Searching credible journals across OpenAlex, Crossref, Europe PMC & arXiv...".to_string());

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
            let response =
                run_federated_scholarly_search(&q, &filters, &settings, &local_articles);
            let _ = tx.send(WorkerEvent::SearchComplete(response));
            ctx_clone.request_repaint();
        });
    }

    fn trigger_access_resolution(&mut self, article: &JournalArticle, ctx: &egui::Context) {
        let Some(doi) = article.doi.clone() else {
            self.toast_message = Some("This reference does not have a DOI to resolve via Unpaywall.".to_string());
            return;
        };
        let journal_id = article.id.clone();
        self.resolving_access_id = Some(journal_id.clone());
        let settings = self.store.state.settings.clone();
        let tx = self.tx.clone();
        let ctx_clone = ctx.clone();

        thread::spawn(move || {
            let resolution = resolve_legitimate_journal_access(&doi, &settings);
            let _ = tx.send(WorkerEvent::AccessResolved {
                journal_id,
                resolution,
            });
            ctx_clone.request_repaint();
        });
    }

    fn poll_worker_events(&mut self) {
        while let Ok(evt) = self.rx.try_recv() {
            match evt {
                WorkerEvent::SearchComplete(resp) => {
                    self.searching = false;
                    self.store
                        .record_search_history(&resp.question, resp.results.len());
                    if let Some(first) = resp.results.first() {
                        self.selected_article = Some(first.clone());
                    }
                    self.toast_message = Some(format!(
                        "Found {} credible journal references in {} ms.",
                        resp.results.len(),
                        resp.took_ms
                    ));
                    self.last_search = Some(resp);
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
            }
        }
    }

    fn import_files_dialog(&mut self, target_project_id: Option<String>) {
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
            self.selected_article = Some(first.clone());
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
            .map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' })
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
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(248.0)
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

                egui::ScrollArea::vertical()
                    .id_salt("sidebar_projects")
                    .max_height(240.0)
                    .show(ui, |ui| {
                        let projects = self.store.state.projects.clone();
                        for proj in projects {
                            let count = self
                                .store
                                .state
                                .project_links
                                .iter()
                                .filter(|l| l.project_id == proj.id)
                                .count();
                            let active = self.active_view == ActiveView::Project(proj.id.clone());
                            let dot_color = parse_hex_color(&proj.color_hex);

                            let fill = if active {
                                palette.accent_soft
                            } else {
                                Color32::TRANSPARENT
                            };
                            let resp = egui::Frame::NONE
                                .fill(fill)
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(9.0, 9.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(rect.center(), 4.5, dot_color);
                                        ui.label(
                                            RichText::new(&proj.name)
                                                .size(13.0)
                                                .color(if active {
                                                    palette.accent
                                                } else {
                                                    palette.text_primary
                                                })
                                                .strong(),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(count.to_string())
                                                        .size(11.0)
                                                        .color(palette.text_muted),
                                                );
                                            },
                                        );
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());

                            if resp.clicked() {
                                self.active_view = ActiveView::Project(proj.id.clone());
                                self.project_subcat_filter = "All".to_string();
                            }
                        }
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
                let mut rerun_question: Option<String> = None;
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
                                let display = if h.question.len() > 46 {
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

                if let Some(q) = rerun_question {
                    self.question_input = q;
                    self.active_view = ActiveView::Search;
                    self.trigger_search(ctx);
                }
            });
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
                            self.import_files_dialog(None);
                        }
                    });
                });
                ui.label(
                    RichText::new("Queries credible scholarly journals live and highlights the exact passages answering your question.")
                        .size(12.0)
                        .color(palette.text_muted),
                );
                ui.add_space(8.0);

                ui.horizontal(|ui| {
                    let edit = ui.add_sized(
                        [ui.available_width() - 124.0, 34.0],
                        egui::TextEdit::singleline(&mut self.question_input)
                            .hint_text("e.g., How does intermittent fasting affect insulin sensitivity in adults?")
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
        if self.last_search.is_none() && !self.searching {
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
                        if ui
                            .button(RichText::new(*q).color(palette.accent))
                            .clicked()
                        {
                            chosen = Some((*q).to_string());
                        }
                    }
                    if let Some(q) = chosen {
                        self.question_input = q;
                        self.trigger_search(ctx);
                    }
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("Credible Sources Enabled: OpenAlex, Crossref (Nature, Science, Elsevier, Springer, Wiley, IEEE, Lancet), Europe PMC / PubMed, arXiv — plus Unpaywall Legal OA & Institutional Proxy support for paid journals.")
                            .size(12.0)
                            .color(palette.text_muted),
                    );
                });
            return;
        }

        // Split Pane: Results List (left) + Journal Reader & Highlighter (right)
        let avail_w = ui.available_width();
        let avail_h = ui.available_height();
        let left_w = if self.selected_article.is_some() {
            (avail_w * 0.46).max(340.0)
        } else {
            avail_w
        };

        ui.horizontal_top(|ui| {
            // Results Column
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
                                        RichText::new("Querying peer-reviewed sources & scoring answer highlights...")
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
                                    self.render_result_card(ctx, ui, palette, article);
                                    ui.add_space(8.0);
                                }
                            }
                        });
                },
            );

            // Reader & Answer Highlighter Column
            if let Some(selected) = self.selected_article.clone() {
                ui.add_space(10.0);
                let right_w = (avail_w - left_w - 14.0).max(320.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(right_w, avail_h),
                    egui::Layout::top_down(egui::Align::LEFT),
                    |ui| {
                        self.render_reader_pane(ctx, ui, palette, &selected);
                    },
                );
            }
        });
    }

    fn render_result_card(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        palette: Palette,
        article: &JournalArticle,
    ) {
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
            .stroke(Stroke::new(if is_selected { 1.6_f32 } else { 1.0_f32 }, border_color))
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
                    self.selected_article = Some(article.clone());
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
                    RichText::new(format!("{} ({}) — {}", article.journal_name, year_str, authors_str))
                        .size(11.5)
                        .color(palette.text_muted),
                );

                // Highlighted Answer Preview right inside the search card!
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
                        self.selected_article = Some(article.clone());
                    }
                    let bm_label = if is_bookmarked {
                        "Bookmarked"
                    } else {
                        "Bookmark"
                    };
                    if ui.small_button(bm_label).clicked() {
                        let added = self.store.toggle_bookmark(
                            article,
                            article
                                .matched_question
                                .clone()
                                .or_else(|| Some(self.question_input.clone())),
                        );
                        self.toast_message = Some(if added {
                            "Saved to Bookmarks for quick reference.".to_string()
                        } else {
                            "Removed from Bookmarks.".to_string()
                        });
                    }
                    if ui.small_button("Copy APA").clicked() {
                        self.copy_to_clipboard(ctx, format_apa_citation(article), "APA citation");
                    }
                });
            });
    }

    fn render_reader_pane(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        palette: Palette,
        article: &JournalArticle,
    ) {
        let is_bookmarked = self.store.is_bookmarked(&article.id);
        let user_highlights: Vec<_> = self
            .store
            .highlights_for_journal(&article.id)
            .into_iter()
            .cloned()
            .collect();
        let resolution = self.access_resolutions.get(&article.id).cloned();

        egui::Frame::NONE
            .fill(palette.bg_card)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(14))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("reader_scroll")
                    .show(ui, |ui| {
                        // Title + Close
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&article.title)
                                    .size(16.0)
                                    .strong()
                                    .color(palette.text_primary),
                            );
                        });
                        ui.add_space(4.0);

                        // Venue, Publisher, DOI, Badges
                        let year_str = article
                            .year
                            .map(|y| y.to_string())
                            .unwrap_or_else(|| "n.d.".to_string());
                        ui.label(
                            RichText::new(format!(
                                "{} ({}){}",
                                article.journal_name,
                                year_str,
                                article
                                    .publisher
                                    .as_deref()
                                    .map(|p| format!(" • {p}"))
                                    .unwrap_or_default()
                            ))
                            .size(12.5)
                            .color(palette.text_secondary),
                        );
                        if !article.authors.is_empty() {
                            ui.label(
                                RichText::new(article.authors.join(", "))
                                    .size(11.5)
                                    .color(palette.text_muted),
                            );
                        }
                        if let Some(doi) = &article.doi {
                            ui.label(
                                RichText::new(format!("DOI: {doi}"))
                                    .size(11.5)
                                    .color(palette.accent),
                            );
                        }

                        ui.add_space(6.0);
                        ui.horizontal_wrapped(|ui| {
                            let (abg, afg) = palette.access_badge_colors(article.oa_status);
                            render_pill(ui, article.oa_status.label(), abg, afg);
                            for b in &article.credibility_badges {
                                render_pill(ui, b, palette.bg_subtle, palette.text_secondary);
                            }
                        });

                        ui.add_space(10.0);

                        // Paid & Full-Text Access Box (100% Sanctioned & Legal)
                        egui::Frame::NONE
                            .fill(palette.bg_subtle)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Journal Access & Citation Actions")
                                        .size(12.0)
                                        .strong()
                                        .color(palette.text_primary),
                                );
                                if let Some(note) = &article.oa_source_note {
                                    ui.label(
                                        RichText::new(note)
                                            .size(11.5)
                                            .color(palette.text_secondary),
                                    );
                                }
                                if let Some(res) = &resolution {
                                    ui.label(
                                        RichText::new(format!(
                                            "Unpaywall Check: {}",
                                            res.oa_status_label
                                        ))
                                        .size(11.5)
                                        .strong()
                                        .color(if res.is_oa {
                                            palette.success
                                        } else {
                                            palette.warning
                                        }),
                                    );
                                }
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    let pdf_link = resolution
                                        .as_ref()
                                        .and_then(|r| r.best_pdf_url.clone())
                                        .or_else(|| article.pdf_url.clone());

                                    if let Some(pdf) = pdf_link {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Open Legal PDF")
                                                        .color(Color32::WHITE)
                                                        .strong(),
                                                )
                                                .fill(palette.success),
                                            )
                                            .clicked()
                                        {
                                            self.open_url(&pdf);
                                        }
                                    }

                                    let is_resolving = self
                                        .resolving_access_id
                                        .as_deref()
                                        == Some(article.id.as_str());
                                    if article.doi.is_some()
                                        && ui
                                            .add_enabled(
                                                !is_resolving,
                                                egui::Button::new(if is_resolving {
                                                    "Checking Unpaywall..."
                                                } else {
                                                    "Find Legal OA (Unpaywall)"
                                                }),
                                            )
                                            .clicked()
                                    {
                                        self.trigger_access_resolution(article, ctx);
                                    }

                                    if let Some(proxy_url) = build_institutional_proxy_url(
                                        article.url.as_deref(),
                                        article.doi.as_deref(),
                                        &self.store.state.settings,
                                    ) {
                                        let inst_label = if self
                                            .store
                                            .state
                                            .settings
                                            .institution_name
                                            .is_empty()
                                        {
                                            "Open via Institution Proxy".to_string()
                                        } else {
                                            format!(
                                                "Open via {}",
                                                self.store.state.settings.institution_name
                                            )
                                        };
                                        if ui.button(inst_label).clicked() {
                                            self.open_url(&proxy_url);
                                        }
                                    }

                                    if let Some(openurl) = build_openurl_resolver_link(
                                        article.doi.as_deref(),
                                        &self.store.state.settings,
                                    ) {
                                        if ui.button("Library OpenURL").clicked() {
                                            self.open_url(&openurl);
                                        }
                                    }

                                    if let Some(url) = &article.url {
                                        if ui.button("Publisher / DOI").clicked() {
                                            self.open_url(url);
                                        }
                                    }
                                });

                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .button(if is_bookmarked {
                                            "Bookmarked (Remove)"
                                        } else {
                                            "Bookmark Reference"
                                        })
                                        .clicked()
                                    {
                                        self.store.toggle_bookmark(
                                            article,
                                            article.matched_question.clone(),
                                        );
                                    }
                                    if ui.button("Copy APA").clicked() {
                                        self.copy_to_clipboard(
                                            ctx,
                                            format_apa_citation(article),
                                            "APA citation",
                                        );
                                    }
                                    if ui.button("Copy BibTeX").clicked() {
                                        self.copy_to_clipboard(
                                            ctx,
                                            format_bibtex_citation(article),
                                            "BibTeX",
                                        );
                                    }
                                    if ui.button("Copy RIS").clicked() {
                                        self.copy_to_clipboard(
                                            ctx,
                                            format_ris_citation(article),
                                            "RIS",
                                        );
                                    }
                                });
                            });

                        ui.add_space(10.0);

                        // Project Categorization Controls
                        egui::Frame::NONE
                            .fill(palette.bg_subtle)
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new("Categorize into Project")
                                        .size(12.0)
                                        .strong()
                                        .color(palette.text_primary),
                                );
                                let projects = self.store.state.projects.clone();
                                if !projects.is_empty() {
                                    if !projects.iter().any(|p| p.id == self.assign_project_id) {
                                        self.assign_project_id = projects[0].id.clone();
                                    }
                                    let current_proj = projects
                                        .iter()
                                        .find(|p| p.id == self.assign_project_id)
                                        .unwrap_or(&projects[0]);

                                    if !current_proj.categories.contains(&self.assign_subcat) {
                                        self.assign_subcat = current_proj
                                            .categories
                                            .first()
                                            .cloned()
                                            .unwrap_or_else(|| "Key Evidence".to_string());
                                    }

                                    ui.horizontal_wrapped(|ui| {
                                        egui::ComboBox::from_id_salt("assign_proj_combo")
                                            .selected_text(&current_proj.name)
                                            .show_ui(ui, |ui| {
                                                for p in &projects {
                                                    if ui
                                                        .selectable_value(
                                                            &mut self.assign_project_id,
                                                            p.id.clone(),
                                                            &p.name,
                                                        )
                                                        .clicked()
                                                    {
                                                        self.assign_subcat = p
                                                            .categories
                                                            .first()
                                                            .cloned()
                                                            .unwrap_or_else(|| {
                                                                "Key Evidence".to_string()
                                                            });
                                                    }
                                                }
                                            });

                                        egui::ComboBox::from_id_salt("assign_subcat_combo")
                                            .selected_text(&self.assign_subcat)
                                            .show_ui(ui, |ui| {
                                                for cat in &current_proj.categories {
                                                    ui.selectable_value(
                                                        &mut self.assign_subcat,
                                                        cat.clone(),
                                                        cat,
                                                    );
                                                }
                                            });

                                        if ui.button("Assign").clicked() {
                                            self.store.assign_journal_to_project(
                                                &self.assign_project_id,
                                                article,
                                                Some(&self.assign_subcat),
                                            );
                                            self.toast_message = Some(format!(
                                                "Added journal to '{}' -> '{}'.",
                                                current_proj.name, self.assign_subcat
                                            ));
                                        }
                                    });

                                    // Show currently linked projects
                                    let linked: Vec<_> = self
                                        .store
                                        .state
                                        .project_links
                                        .iter()
                                        .filter(|l| l.journal_id == article.id)
                                        .cloned()
                                        .collect();
                                    if !linked.is_empty() {
                                        ui.add_space(4.0);
                                        ui.horizontal_wrapped(|ui| {
                                            for link in linked {
                                                if let Some(p) = self
                                                    .store
                                                    .state
                                                    .projects
                                                    .iter()
                                                    .find(|p| p.id == link.project_id)
                                                {
                                                    let c = parse_hex_color(&p.color_hex);
                                                    render_pill(
                                                        ui,
                                                        &format!("{} / {}", p.name, link.sub_category),
                                                        c.linear_multiply(0.18),
                                                        c,
                                                    );
                                                }
                                            }
                                        });
                                    }
                                }
                            });

                        ui.add_space(12.0);

                        // Interactive Answer Highlighting Section
                        ui.label(
                            RichText::new("Abstract & Answer Highlights")
                                .size(14.0)
                                .strong()
                                .color(palette.text_primary),
                        );
                        ui.label(
                            RichText::new("Auto-highlighted sentences answer your question. Click any sentence below to save it as a manual highlight.")
                                .size(11.5)
                                .color(palette.text_muted),
                        );
                        ui.add_space(6.0);

                        // Highlight Color Picker + Note Bar
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Highlight brush:").size(11.5).color(palette.text_secondary));
                            for hc in HighlightColor::all() {
                                let (bg, fg) = palette.highlight_colors(hc);
                                let selected = self.selected_hl_color == hc;
                                let btn = egui::Button::new(
                                    RichText::new(hc.label()).size(11.5).strong().color(fg),
                                )
                                .fill(bg)
                                .stroke(Stroke::new(
                                    if selected { 2.0_f32 } else { 0.8_f32 },
                                    if selected { palette.accent } else { palette.border },
                                ));
                                if ui.add(btn).clicked() {
                                    self.selected_hl_color = hc;
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [ui.available_width(), 26.0],
                                egui::TextEdit::singleline(&mut self.highlight_note_input)
                                    .hint_text("Optional note to attach when you click a sentence to highlight..."),
                            );
                        });
                        ui.add_space(6.0);

                        let body_text = if !article.abstract_text.is_empty() {
                            article.abstract_text.as_str()
                        } else {
                            article.full_text_excerpt.as_deref().unwrap_or("")
                        };

                        if body_text.is_empty() {
                            ui.label(
                                RichText::new("No publisher abstract was provided for this entry. Use 'Find Legal OA (Unpaywall)' or 'Open via Institution Proxy' to view full text.")
                                    .italics()
                                    .color(palette.text_muted),
                            );
                        } else {
                            let sentences = split_into_sentences(body_text);
                            let mut sentence_to_save: Option<String> = None;

                            for (idx, sentence) in sentences.iter().enumerate() {
                                let auto_match = article
                                    .auto_highlights
                                    .iter()
                                    .find(|ah| ah.sentence_index == idx);
                                let manual_match = user_highlights
                                    .iter()
                                    .find(|uh| uh.text.eq_ignore_ascii_case(sentence));

                                let (bg, fg, tag) = if let Some(uh) = manual_match {
                                    let (b, f) = palette.highlight_colors(uh.color);
                                    (b, f, Some(format!("SAVED {}", uh.color.label().to_uppercase())))
                                } else if let Some(ah) = auto_match {
                                    (
                                        palette.answer_bg,
                                        palette.answer_text,
                                        Some(format!("AUTO ANSWER • {}", ah.reason)),
                                    )
                                } else {
                                    (Color32::TRANSPARENT, palette.text_primary, None)
                                };

                                let frame_resp = egui::Frame::NONE
                                    .fill(bg)
                                    .stroke(if tag.is_some() {
                                        Stroke::new(1.0_f32, palette.answer_border)
                                    } else {
                                        Stroke::NONE
                                    })
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::symmetric(8, 5))
                                    .show(ui, |ui| {
                                        if let Some(t) = &tag {
                                            ui.label(
                                                RichText::new(t)
                                                    .size(10.0)
                                                    .strong()
                                                    .color(palette.accent),
                                            );
                                        }
                                        ui.label(RichText::new(sentence).size(13.0).color(fg));
                                    })
                                    .response
                                    .interact(egui::Sense::click())
                                    .on_hover_text("Click to highlight and save this sentence");

                                if frame_resp.clicked() {
                                    sentence_to_save = Some(sentence.clone());
                                }
                                ui.add_space(3.0);
                            }

                            if let Some(sent) = sentence_to_save {
                                self.store.add_highlight(
                                    article,
                                    sent,
                                    self.selected_hl_color,
                                    self.highlight_note_input.clone(),
                                    article.matched_question.clone().or_else(|| {
                                        if self.question_input.trim().is_empty() {
                                            None
                                        } else {
                                            Some(self.question_input.clone())
                                        }
                                    }),
                                );
                                self.highlight_note_input.clear();
                                self.toast_message = Some(format!(
                                    "Saved {} highlight to journal.",
                                    self.selected_hl_color.label()
                                ));
                            }
                        }

                        // Custom Passage Highlight Input (for quotes from PDFs / publisher site)
                        ui.add_space(10.0);
                        ui.collapsing("Add Custom Highlight Quote (e.g., from PDF)", |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut self.custom_highlight_text)
                                    .desired_rows(2)
                                    .hint_text("Paste any exact quote from the paper..."),
                            );
                            if ui
                                .add_enabled(
                                    !self.custom_highlight_text.trim().is_empty(),
                                    egui::Button::new("Save Custom Highlight"),
                                )
                                .clicked()
                            {
                                let quote = self.custom_highlight_text.trim().to_string();
                                self.store.add_highlight(
                                    article,
                                    quote,
                                    self.selected_hl_color,
                                    self.highlight_note_input.clone(),
                                    article.matched_question.clone(),
                                );
                                self.custom_highlight_text.clear();
                                self.highlight_note_input.clear();
                                self.toast_message = Some("Saved custom highlight.".to_string());
                            }
                        });

                        // Saved Highlights for this Journal
                        if !user_highlights.is_empty() {
                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!("Saved Highlights ({})", user_highlights.len()))
                                    .size(13.5)
                                    .strong()
                                    .color(palette.text_primary),
                            );
                            let mut to_delete: Option<String> = None;
                            for h in &user_highlights {
                                let (bg, fg) = palette.highlight_colors(h.color);
                                egui::Frame::NONE
                                    .fill(bg)
                                    .corner_radius(CornerRadius::same(7))
                                    .inner_margin(Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(h.color.label().to_uppercase())
                                                    .size(10.5)
                                                    .strong()
                                                    .color(fg),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if ui.small_button("Delete").clicked() {
                                                        to_delete = Some(h.id.clone());
                                                    }
                                                },
                                            );
                                        });
                                        ui.label(RichText::new(format!("\"{}\"", h.text)).size(12.5).color(fg));
                                        if !h.note.is_empty() {
                                            ui.label(
                                                RichText::new(format!("Note: {}", h.note))
                                                    .size(11.5)
                                                    .italics()
                                                    .color(fg),
                                            );
                                        }
                                    });
                                ui.add_space(4.0);
                            }
                            if let Some(id) = to_delete {
                                self.store.delete_highlight(&id);
                            }
                        }
                    });
            });
    }

    fn render_bookmarks_view(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, palette: Palette) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("Bookmarked References")
                    .size(19.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_sized(
                    [260.0, 28.0],
                    egui::TextEdit::singleline(&mut self.bookmark_filter)
                        .hint_text("Filter bookmarks by title, tag, or question..."),
                );
            });
        });
        ui.add_space(8.0);

        let filter_lower = self.bookmark_filter.trim().to_lowercase();
        let bookmarks = self.store.state.bookmarks.clone();

        if bookmarks.is_empty() {
            egui::Frame::NONE
                .fill(palette.bg_card)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("No bookmarks yet.")
                            .size(15.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.label(
                        RichText::new("Search for a research question and click 'Bookmark' on any journal to save it here with its highlighted answer and question context.")
                            .color(palette.text_muted),
                    );
                });
            return;
        }

        let mut remove_id: Option<String> = None;
        let mut open_article: Option<JournalArticle> = None;

        egui::ScrollArea::vertical()
            .id_salt("bookmarks_scroll")
            .show(ui, |ui| {
                for bm in &bookmarks {
                    let Some(article) = self.store.state.articles.get(&bm.journal_id).cloned() else {
                        continue;
                    };
                    if !filter_lower.is_empty() {
                        let hay = format!(
                            "{} {} {} {} {}",
                            article.title,
                            article.journal_name,
                            bm.question_context.as_deref().unwrap_or(""),
                            bm.notes,
                            bm.tags.join(" ")
                        )
                        .to_lowercase();
                        if !hay.contains(&filter_lower) {
                            continue;
                        }
                    }

                    egui::Frame::NONE
                        .fill(palette.bg_card)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&article.title)
                                        .size(15.0)
                                        .strong()
                                        .color(palette.text_primary),
                                );
                            });
                            ui.label(
                                RichText::new(format_apa_citation(&article))
                                    .size(11.5)
                                    .color(palette.text_muted),
                            );
                            if let Some(q) = &bm.question_context {
                                if !q.is_empty() {
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format!("Question: {q}"))
                                            .size(12.0)
                                            .strong()
                                            .color(palette.accent),
                                    );
                                }
                            }
                            if let Some(ah) = article.auto_highlights.first() {
                                ui.add_space(4.0);
                                egui::Frame::NONE
                                    .fill(palette.answer_bg)
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!("\"{}\"", ah.text))
                                                .size(12.0)
                                                .color(palette.answer_text),
                                        );
                                    });
                            }

                            // Tags
                            if !bm.tags.is_empty() {
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    for t in &bm.tags {
                                        render_pill(
                                            ui,
                                            &format!("#{t}"),
                                            palette.bg_subtle,
                                            palette.text_secondary,
                                        );
                                    }
                                });
                            }

                            // Inline Notes / Tags editor
                            if self.editing_bookmark_id.as_deref() == Some(bm.journal_id.as_str()) {
                                ui.add_space(6.0);
                                ui.add(
                                    egui::TextEdit::multiline(&mut self.editing_bookmark_notes)
                                        .desired_rows(2)
                                        .hint_text("Personal reference notes..."),
                                );
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.editing_bookmark_tags)
                                        .hint_text("Comma-separated tags (e.g., insulin, RCT, key)"),
                                );
                                ui.horizontal(|ui| {
                                    if ui.button("Save Notes").clicked() {
                                        let tags: Vec<String> = self
                                            .editing_bookmark_tags
                                            .split(',')
                                            .map(|s| s.trim().to_string())
                                            .filter(|s| !s.is_empty())
                                            .collect();
                                        self.store.update_bookmark_meta(
                                            &bm.journal_id,
                                            self.editing_bookmark_notes.clone(),
                                            tags,
                                        );
                                        self.editing_bookmark_id = None;
                                        self.toast_message = Some("Bookmark updated.".to_string());
                                    }
                                    if ui.button("Cancel").clicked() {
                                        self.editing_bookmark_id = None;
                                    }
                                });
                            } else if !bm.notes.is_empty() {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!("Notes: {}", bm.notes))
                                        .size(12.0)
                                        .color(palette.text_secondary),
                                );
                            }

                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                if ui.small_button("Open in Reader").clicked() {
                                    open_article = Some(article.clone());
                                }
                                if ui.small_button("Edit Notes & Tags").clicked() {
                                    self.editing_bookmark_id = Some(bm.journal_id.clone());
                                    self.editing_bookmark_notes = bm.notes.clone();
                                    self.editing_bookmark_tags = bm.tags.join(", ");
                                }
                                if ui.small_button("Copy APA").clicked() {
                                    self.copy_to_clipboard(
                                        ctx,
                                        format_apa_citation(&article),
                                        "APA citation",
                                    );
                                }
                                if ui.small_button("Copy BibTeX").clicked() {
                                    self.copy_to_clipboard(
                                        ctx,
                                        format_bibtex_citation(&article),
                                        "BibTeX",
                                    );
                                }
                                if ui.small_button("Remove Bookmark").clicked() {
                                    remove_id = Some(bm.journal_id.clone());
                                }
                            });
                        });
                    ui.add_space(8.0);
                }
            });

        if let Some(id) = remove_id {
            if let Some(art) = self.store.state.articles.get(&id).cloned() {
                self.store.toggle_bookmark(&art, None);
            }
        }
        if let Some(art) = open_article {
            self.selected_article = Some(art);
            self.active_view = ActiveView::Search;
        }
    }

    fn render_highlights_view(&mut self, ui: &mut egui::Ui, palette: Palette) {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                RichText::new("Saved Answer & Study Highlights")
                    .size(19.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_sized(
                    [230.0, 28.0],
                    egui::TextEdit::singleline(&mut self.highlight_filter_text)
                        .hint_text("Search highlights or notes..."),
                );
            });
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(self.highlight_filter_color.is_none(), "All")
                .clicked()
            {
                self.highlight_filter_color = None;
            }
            for hc in HighlightColor::all() {
                if ui
                    .selectable_label(self.highlight_filter_color == Some(hc), hc.label())
                    .clicked()
                {
                    self.highlight_filter_color = Some(hc);
                }
            }
        });
        ui.add_space(8.0);

        let highlights = self.store.state.highlights.clone();
        let needle = self.highlight_filter_text.trim().to_lowercase();

        if highlights.is_empty() {
            egui::Frame::NONE
                .fill(palette.bg_card)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(24))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new("No saved highlights yet.")
                            .size(15.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.label(
                        RichText::new("Open any journal in the Reader and click a sentence to highlight it as an Answer, Key Finding, Methodology, or Caveat.")
                            .color(palette.text_muted),
                    );
                });
            return;
        }

        let mut delete_id: Option<String> = None;
        let mut open_article: Option<JournalArticle> = None;

        egui::ScrollArea::vertical()
            .id_salt("highlights_scroll")
            .show(ui, |ui| {
                for h in &highlights {
                    if let Some(col) = self.highlight_filter_color {
                        if h.color != col {
                            continue;
                        }
                    }
                    let article = self.store.state.articles.get(&h.journal_id).cloned();
                    if !needle.is_empty() {
                        let title = article.as_ref().map(|a| a.title.as_str()).unwrap_or("");
                        let hay = format!(
                            "{} {} {} {}",
                            h.text,
                            h.note,
                            h.question_context.as_deref().unwrap_or(""),
                            title
                        )
                        .to_lowercase();
                        if !hay.contains(&needle) {
                            continue;
                        }
                    }

                    let (bg, fg) = palette.highlight_colors(h.color);
                    egui::Frame::NONE
                        .fill(palette.bg_card)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(CornerRadius::same(9))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                render_pill(ui, h.color.label(), bg, fg);
                                if let Some(q) = &h.question_context {
                                    ui.label(
                                        RichText::new(format!("Q: {q}"))
                                            .size(11.5)
                                            .color(palette.accent),
                                    );
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("Delete").clicked() {
                                            delete_id = Some(h.id.clone());
                                        }
                                        if let Some(art) = &article {
                                            if ui.small_button("Open Journal").clicked() {
                                                open_article = Some(art.clone());
                                            }
                                        }
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            egui::Frame::NONE
                                .fill(bg)
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(format!("\"{}\"", h.text))
                                            .size(13.0)
                                            .color(fg),
                                    );
                                });
                            if !h.note.is_empty() {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!("Note: {}", h.note))
                                        .size(12.0)
                                        .color(palette.text_secondary),
                                );
                            }
                            if let Some(art) = &article {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(format!(
                                        "Source: {} ({})",
                                        art.title,
                                        art.journal_name
                                    ))
                                    .size(11.5)
                                    .color(palette.text_muted),
                                );
                            }
                        });
                    ui.add_space(8.0);
                }
            });

        if let Some(id) = delete_id {
            self.store.delete_highlight(&id);
        }
        if let Some(art) = open_article {
            self.selected_article = Some(art);
            self.active_view = ActiveView::Search;
        }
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
                            self.toast_message = Some(format!("Deleted project '{}'.", project.name));
                        }
                        let mut status = project.status;
                        egui::ComboBox::from_id_salt("proj_status_combo")
                            .selected_text(status.label())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut status, ProjectStatus::Active, "Active");
                                ui.selectable_value(&mut status, ProjectStatus::Reviewing, "Reviewing");
                                ui.selectable_value(&mut status, ProjectStatus::Completed, "Completed");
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
                        self.import_files_dialog(Some(project.id.clone()));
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
                    if ui.small_button("+ Add").clicked() && !self.new_subcat_input.trim().is_empty() {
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
                                // Quick re-categorize dropdown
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
            self.selected_article = Some(art);
            self.active_view = ActiveView::Search;
        }
    }

    fn render_settings_view(&mut self, ui: &mut egui::Ui, palette: Palette) {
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
                                "Europe PMC / PubMed — Peer-reviewed biomedical & life sciences full abstracts",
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
                                self.import_files_dialog(None);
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
                        .hint_text("e.g., Thesis: Metabolic Health"),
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
                                egui::Button::new(RichText::new(*name).size(11.5).color(Color32::WHITE))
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
        self.poll_worker_events();
        let palette = apply_theme(ctx, self.dark_mode);

        // Top toast notification bar if present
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
                        ui.label(
                            RichText::new(msg)
                                .size(12.0)
                                .color(palette.text_secondary),
                        );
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
                ActiveView::Bookmarks => self.render_bookmarks_view(ctx, ui, palette),
                ActiveView::Highlights => self.render_highlights_view(ui, palette),
                ActiveView::Project(pid) => self.render_project_view(ctx, ui, palette, &pid),
                ActiveView::Settings => self.render_settings_view(ui, palette),
            });

        self.render_new_project_modal(ctx, palette);
    }
}
