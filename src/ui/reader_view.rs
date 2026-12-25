use crate::access::{build_institutional_proxy_url, build_openurl_resolver_link};
use crate::citations::{format_apa_citation, format_bibtex_citation, format_ris_citation};
use crate::highlighter::split_into_sentences;
use crate::models::{
    AccessStatus, AutoHighlightSpan, HighlightColor, JournalArticle, UnpaywallResolution,
    UserHighlight,
};
use crate::storage::WorkspaceStore;
use crate::ui::theme::{parse_hex_color, render_pill, Palette};
use egui::{Color32, CornerRadius, Margin, RichText, Stroke};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReaderTab {
    FullPaper,
    SentenceView,
}

#[derive(Debug, Clone)]
pub struct ReaderViewState {
    pub active_tab: ReaderTab,
    pub selected_hl_color: HighlightColor,
    pub selected_hl_category_id: Option<String>,
    pub selected_hl_question: String,
    pub new_question_inline: String,
    pub highlight_note_input: String,
    pub assign_project_id: String,
    pub assign_subcat: String,
    pub bookmark_category: String,
    pub active_selection_text: Option<String>,
    pub popup_pos: Option<egui::Pos2>,
    pub show_selection_popup: bool,
    pub popup_also_bookmark: bool,
    pub custom_highlight_text: String,
    pub reader_font_size: f32,
}

impl Default for ReaderViewState {
    fn default() -> Self {
        Self {
            active_tab: ReaderTab::FullPaper,
            selected_hl_color: HighlightColor::Answer,
            selected_hl_category_id: None,
            selected_hl_question: String::new(),
            new_question_inline: String::new(),
            highlight_note_input: String::new(),
            assign_project_id: String::new(),
            assign_subcat: String::new(),
            bookmark_category: "Primary Citations".to_string(),
            active_selection_text: None,
            popup_pos: None,
            show_selection_popup: false,
            popup_also_bookmark: false,
            custom_highlight_text: String::new(),
            reader_font_size: 13.5,
        }
    }
}

#[derive(Debug, Clone)]
pub enum ReaderAction {
    ResolveAccess(JournalArticle),
    FetchFullText(JournalArticle),
    OpenUrl(String),
    CopyText { text: String, label: String },
    Toast(String),
}

fn normalize_passage(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn build_full_paper_display_text(article: &JournalArticle) -> String {
    if !article.full_text_sections.is_empty() {
        let mut parts = Vec::new();
        for sec in &article.full_text_sections {
            let heading = sec.heading.trim();
            let body = sec.body.trim();
            if !heading.is_empty() && !body.is_empty() {
                parts.push(format!("=== {} ===\n{}", heading.to_uppercase(), body));
            } else if !body.is_empty() {
                parts.push(body.to_string());
            }
        }
        if !parts.is_empty() {
            return parts.join("\n\n");
        }
    }

    if let Some(excerpt) = article
        .full_text_excerpt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let abs = article.abstract_text.trim();
        if !abs.is_empty() {
            let prefix: String = abs.chars().take(48).collect();
            if !excerpt.contains(&prefix) {
                return format!("=== ABSTRACT ===\n{abs}\n\n=== FULL TEXT ===\n{excerpt}");
            }
        }
        return excerpt.to_string();
    }

    let abs = article.abstract_text.trim();
    if !abs.is_empty() {
        format!("=== ABSTRACT ===\n{abs}")
    } else {
        String::new()
    }
}

#[derive(Clone, Copy)]
enum SpanStyle {
    Heading,
    User(HighlightColor),
    Auto,
}

fn build_reader_layout_job(
    text: &str,
    wrap_width: f32,
    font_size: f32,
    palette: Palette,
    user_highlights: &[UserHighlight],
    auto_highlights: &[AutoHighlightSpan],
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::default();
    job.wrap.max_width = wrap_width;

    if text.is_empty() {
        return job;
    }

    // Collect (start_byte, end_byte, priority, style)
    // Priority: Heading = 3, UserHighlight = 2, AutoHighlight = 1
    let mut spans: Vec<(usize, usize, u8, SpanStyle)> = Vec::new();

    // 1. Heading lines (`=== ... ===`)
    let mut cursor = 0usize;
    for line in text.split('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with("=== ") && trimmed.ends_with(" ===") && trimmed.len() > 8 {
            let end = cursor + line.len();
            if text.is_char_boundary(cursor) && text.is_char_boundary(end) {
                spans.push((cursor, end, 3, SpanStyle::Heading));
            }
        }
        cursor += line.len() + 1;
    }

    // ASCII-lowercase keeps identical byte lengths and UTF-8 char boundaries for safe slicing
    let lower_text = text.to_ascii_lowercase();

    // 2. Auto-highlight spans
    for ah in auto_highlights {
        let needle = ah.text.trim();
        if needle.len() < 4 {
            continue;
        }
        let needle_lower = needle.to_ascii_lowercase();
        let mut search_from = 0usize;
        while let Some(rel) = lower_text[search_from..].find(&needle_lower) {
            let start = search_from + rel;
            let end = start + needle_lower.len();
            if end <= text.len() && text.is_char_boundary(start) && text.is_char_boundary(end) {
                spans.push((start, end, 1, SpanStyle::Auto));
            }
            search_from = end.max(search_from + 1);
            if search_from >= lower_text.len() {
                break;
            }
        }
    }

    // 3. User-saved highlights (override auto highlights)
    for uh in user_highlights {
        let needle = uh.text.trim();
        if needle.len() < 3 {
            continue;
        }
        let needle_lower = needle.to_ascii_lowercase();
        let mut search_from = 0usize;
        while let Some(rel) = lower_text[search_from..].find(&needle_lower) {
            let start = search_from + rel;
            let end = start + needle_lower.len();
            if end <= text.len() && text.is_char_boundary(start) && text.is_char_boundary(end) {
                spans.push((start, end, 2, SpanStyle::User(uh.color)));
            }
            search_from = end.max(search_from + 1);
            if search_from >= lower_text.len() {
                break;
            }
        }
    }

    // Collect all unique sorted boundary offsets
    let mut bounds: Vec<usize> = Vec::with_capacity(spans.len() * 2 + 2);
    bounds.push(0);
    bounds.push(text.len());
    for (s, e, _, _) in &spans {
        bounds.push(*s);
        bounds.push(*e);
    }
    bounds.sort_unstable();
    bounds.dedup();

    let body_font = egui::FontId::proportional(font_size);
    let heading_font = egui::FontId::proportional(font_size + 1.5);

    for pair in bounds.windows(2) {
        let a = pair[0];
        let b = pair[1];
        if a >= b || !text.is_char_boundary(a) || !text.is_char_boundary(b) {
            continue;
        }

        let mut best: Option<(u8, SpanStyle)> = None;
        for &(s, e, prio, style) in &spans {
            if s <= a && b <= e {
                match best {
                    None => best = Some((prio, style)),
                    Some((cur_prio, _)) if prio > cur_prio => best = Some((prio, style)),
                    _ => {}
                }
            }
        }

        let format = match best.map(|(_, st)| st) {
            Some(SpanStyle::Heading) => egui::TextFormat {
                font_id: heading_font.clone(),
                color: palette.accent,
                background: Color32::TRANSPARENT,
                ..Default::default()
            },
            Some(SpanStyle::User(hc)) => {
                let (bg, fg) = palette.highlight_colors(hc);
                egui::TextFormat {
                    font_id: body_font.clone(),
                    color: fg,
                    background: bg,
                    ..Default::default()
                }
            }
            Some(SpanStyle::Auto) => egui::TextFormat {
                font_id: body_font.clone(),
                color: palette.answer_text,
                background: palette.answer_bg,
                ..Default::default()
            },
            None => egui::TextFormat {
                font_id: body_font.clone(),
                color: palette.text_primary,
                background: Color32::TRANSPARENT,
                ..Default::default()
            },
        };

        job.append(&text[a..b], 0.0, format);
    }

    job
}

fn collect_question_options(
    store: &WorkspaceStore,
    category_id: Option<&str>,
    current_question: &str,
    article: &JournalArticle,
) -> Vec<String> {
    let mut opts: Vec<String> = Vec::new();
    let mut push_unique = |q: &str| {
        let t = q.trim();
        if !t.is_empty() && !opts.iter().any(|existing| existing.eq_ignore_ascii_case(t)) {
            opts.push(t.to_string());
        }
    };

    if let Some(cid) = category_id {
        if let Some(cat) = store.state.highlight_categories.iter().find(|c| c.id == cid) {
            for q in &cat.questions {
                push_unique(q);
            }
        }
    }
    push_unique(current_question);
    if let Some(mq) = article.matched_question.as_deref() {
        push_unique(mq);
    }
    opts
}

fn ensure_default_highlight_targets(
    store: &WorkspaceStore,
    state: &mut ReaderViewState,
    current_question: &str,
    article: &JournalArticle,
) {
    if let Some(cid) = &state.selected_hl_category_id {
        if !store.state.highlight_categories.iter().any(|c| &c.id == cid) {
            state.selected_hl_category_id = None;
        }
    }
    if state.selected_hl_category_id.is_none() {
        state.selected_hl_category_id = store
            .state
            .highlight_categories
            .first()
            .map(|c| c.id.clone());
    }
    if state.selected_hl_question.trim().is_empty() {
        if !current_question.trim().is_empty() {
            state.selected_hl_question = current_question.trim().to_string();
        } else if let Some(mq) = article
            .matched_question
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            state.selected_hl_question = mq.trim().to_string();
        } else if let Some(cid) = state.selected_hl_category_id.as_deref() {
            if let Some(first_q) = store
                .state
                .highlight_categories
                .iter()
                .find(|c| c.id == cid)
                .and_then(|c| c.questions.first())
            {
                state.selected_hl_question = first_q.clone();
            }
        }
    }
}

pub fn render_reader_pane(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    store: &mut WorkspaceStore,
    state: &mut ReaderViewState,
    article: &JournalArticle,
    resolving_access: bool,
    fetching_full_text: bool,
    resolution: Option<&UnpaywallResolution>,
    current_question: &str,
    palette: Palette,
) -> Vec<ReaderAction> {
    let mut actions = Vec::new();

    // Reset open selection popup whenever the user switches to a different journal
    let last_id_key = egui::Id::new("citelens_reader_last_article_id");
    let prev_article_id: Option<String> = ctx.data(|d| d.get_temp(last_id_key));
    if prev_article_id.as_deref() != Some(article.id.as_str()) {
        state.show_selection_popup = false;
        state.active_selection_text = None;
        state.popup_pos = None;
        state.new_question_inline.clear();
        if let Some(bm) = store
            .state
            .bookmarks
            .iter()
            .find(|b| b.journal_id == article.id)
        {
            state.bookmark_category = bm.citation_category.clone();
        }
        ctx.data_mut(|d| d.insert_temp(last_id_key, article.id.clone()));
    }

    // Ensure bookmark category is valid
    if !store
        .state
        .bookmark_categories
        .iter()
        .any(|c| c == &state.bookmark_category)
    {
        if let Some(first_cat) = store.state.bookmark_categories.first() {
            state.bookmark_category = first_cat.clone();
        }
    }

    let is_bookmarked = store.is_bookmarked(&article.id);
    let full_paper_loaded =
        !article.full_text_sections.is_empty() || article.full_text_source.is_some();
    let user_highlights: Vec<UserHighlight> = store
        .highlights_for_journal(&article.id)
        .into_iter()
        .cloned()
        .collect();

    egui::Frame::NONE
        .fill(palette.bg_card)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt(("reader_scroll", &article.id))
                .show(ui, |ui| {
                    // ─── Header ───────────────────────────────────────────────
                    ui.label(
                        RichText::new(&article.title)
                            .size(16.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                    ui.add_space(4.0);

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
                        if full_paper_loaded {
                            let (fbg, ffg) =
                                palette.access_badge_colors(AccessStatus::OpenAccess);
                            render_pill(ui, "Full Paper Loaded", fbg, ffg);
                        }
                        for b in &article.credibility_badges {
                            render_pill(ui, b, palette.bg_subtle, palette.text_secondary);
                        }
                    });

                    ui.add_space(10.0);

                    // ─── Journal Access & Citation Bar ────────────────────────
                    egui::Frame::NONE
                        .fill(palette.bg_subtle)
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("Journal Access & Citation Actions")
                                        .size(12.0)
                                        .strong()
                                        .color(palette.text_primary),
                                );
                                if let Some(src) = &article.full_text_source {
                                    let (fbg, ffg) =
                                        palette.access_badge_colors(AccessStatus::OpenAccess);
                                    render_pill(ui, &format!("In-App Source: {src}"), fbg, ffg);
                                }
                            });

                            if let Some(note) = &article.oa_source_note {
                                ui.label(
                                    RichText::new(note)
                                        .size(11.5)
                                        .color(palette.text_secondary),
                                );
                            }
                            if let Some(res) = resolution {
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

                            ui.add_space(6.0);
                            // Row 1: Full paper fetch + Legal access links
                            ui.horizontal_wrapped(|ui| {
                                if fetching_full_text {
                                    ui.spinner();
                                    ui.add_enabled(
                                        false,
                                        egui::Button::new(
                                            RichText::new("Loading Full Paper...")
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(palette.accent),
                                    );
                                } else {
                                    let fetch_label = if full_paper_loaded {
                                        "Refresh Full Paper in App"
                                    } else {
                                        "Load Full Paper in App"
                                    };
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new(fetch_label)
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(palette.accent),
                                        )
                                        .clicked()
                                    {
                                        actions.push(ReaderAction::FetchFullText(article.clone()));
                                    }
                                }

                                let pdf_link = resolution
                                    .and_then(|r| r.best_pdf_url.as_ref())
                                    .or(article.pdf_url.as_ref());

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
                                        actions.push(ReaderAction::OpenUrl(pdf.clone()));
                                    }
                                }

                                if article.doi.is_some() {
                                    if ui
                                        .add_enabled(
                                            !resolving_access,
                                            egui::Button::new(if resolving_access {
                                                "Checking Unpaywall..."
                                            } else {
                                                "Find Legal OA (Unpaywall)"
                                            }),
                                        )
                                        .clicked()
                                    {
                                        actions.push(ReaderAction::ResolveAccess(article.clone()));
                                    }
                                }

                                if let Some(proxy_url) = build_institutional_proxy_url(
                                    article.url.as_deref(),
                                    article.doi.as_deref(),
                                    &store.state.settings,
                                ) {
                                    let inst_label =
                                        if store.state.settings.institution_name.is_empty() {
                                            "Open via Institution Proxy".to_string()
                                        } else {
                                            format!(
                                                "Open via {}",
                                                store.state.settings.institution_name
                                            )
                                        };
                                    if ui.button(inst_label).clicked() {
                                        actions.push(ReaderAction::OpenUrl(proxy_url));
                                    }
                                }

                                if let Some(openurl) = build_openurl_resolver_link(
                                    article.doi.as_deref(),
                                    &store.state.settings,
                                ) {
                                    if ui.button("Library OpenURL").clicked() {
                                        actions.push(ReaderAction::OpenUrl(openurl));
                                    }
                                }

                                if let Some(url) = &article.url {
                                    if ui.button("Publisher / DOI").clicked() {
                                        actions.push(ReaderAction::OpenUrl(url.clone()));
                                    }
                                }
                            });

                            ui.add_space(6.0);
                            // Row 2: Bookmark with Citation Category + Copy Citations
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("Citation Category:")
                                        .size(11.5)
                                        .color(palette.text_secondary),
                                );
                                let bm_cats = store.state.bookmark_categories.clone();
                                let mut bm_cat_changed = false;
                                egui::ComboBox::from_id_salt(("reader_bm_cat", &article.id))
                                    .selected_text(&state.bookmark_category)
                                    .show_ui(ui, |ui| {
                                        for cat in &bm_cats {
                                            if ui
                                                .selectable_value(
                                                    &mut state.bookmark_category,
                                                    cat.clone(),
                                                    cat,
                                                )
                                                .clicked()
                                            {
                                                bm_cat_changed = true;
                                            }
                                        }
                                    });
                                if bm_cat_changed && is_bookmarked {
                                    store.set_bookmark_category(
                                        &article.id,
                                        &state.bookmark_category,
                                    );
                                    actions.push(ReaderAction::Toast(format!(
                                        "Moved bookmark to '{}'.",
                                        state.bookmark_category
                                    )));
                                }

                                let bm_btn_label = if is_bookmarked {
                                    "Bookmarked (Remove)"
                                } else {
                                    "Bookmark"
                                };
                                if ui.button(bm_btn_label).clicked() {
                                    let q_ctx = if !current_question.trim().is_empty() {
                                        Some(current_question.trim().to_string())
                                    } else {
                                        article.matched_question.clone()
                                    };
                                    let added = store.toggle_bookmark_in_category(
                                        article,
                                        q_ctx,
                                        Some(&state.bookmark_category),
                                    );
                                    actions.push(ReaderAction::Toast(if added {
                                        format!(
                                            "Bookmarked in '{}'.",
                                            state.bookmark_category
                                        )
                                    } else {
                                        "Removed from Bookmarks.".to_string()
                                    }));
                                }

                                ui.separator();

                                if ui.button("Copy APA").clicked() {
                                    actions.push(ReaderAction::CopyText {
                                        text: format_apa_citation(article),
                                        label: "APA citation".to_string(),
                                    });
                                }
                                if ui.button("Copy BibTeX").clicked() {
                                    actions.push(ReaderAction::CopyText {
                                        text: format_bibtex_citation(article),
                                        label: "BibTeX".to_string(),
                                    });
                                }
                                if ui.button("Copy RIS").clicked() {
                                    actions.push(ReaderAction::CopyText {
                                        text: format_ris_citation(article),
                                        label: "RIS".to_string(),
                                    });
                                }
                            });
                        });

                    ui.add_space(10.0);

                    // ─── Project Categorization Bar ───────────────────────────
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
                            let projects = store.state.projects.clone();
                            if projects.is_empty() {
                                ui.label(
                                    RichText::new("Create a project in the sidebar to assign journals.")
                                        .size(11.5)
                                        .color(palette.text_muted),
                                );
                            } else {
                                if !projects.iter().any(|p| p.id == state.assign_project_id) {
                                    state.assign_project_id = projects[0].id.clone();
                                }
                                let current_proj = projects
                                    .iter()
                                    .find(|p| p.id == state.assign_project_id)
                                    .unwrap_or(&projects[0]);

                                if !current_proj.categories.contains(&state.assign_subcat) {
                                    state.assign_subcat = current_proj
                                        .categories
                                        .first()
                                        .cloned()
                                        .unwrap_or_else(|| "Key Evidence".to_string());
                                }

                                ui.horizontal_wrapped(|ui| {
                                    egui::ComboBox::from_id_salt("reader_assign_proj_combo")
                                        .selected_text(&current_proj.name)
                                        .show_ui(ui, |ui| {
                                            for p in &projects {
                                                if ui
                                                    .selectable_value(
                                                        &mut state.assign_project_id,
                                                        p.id.clone(),
                                                        &p.name,
                                                    )
                                                    .clicked()
                                                {
                                                    state.assign_subcat = p
                                                        .categories
                                                        .first()
                                                        .cloned()
                                                        .unwrap_or_else(|| {
                                                            "Key Evidence".to_string()
                                                        });
                                                }
                                            }
                                        });

                                    egui::ComboBox::from_id_salt("reader_assign_subcat_combo")
                                        .selected_text(&state.assign_subcat)
                                        .show_ui(ui, |ui| {
                                            for cat in &current_proj.categories {
                                                ui.selectable_value(
                                                    &mut state.assign_subcat,
                                                    cat.clone(),
                                                    cat,
                                                );
                                            }
                                        });

                                    if ui.button("Assign").clicked() {
                                        store.assign_journal_to_project(
                                            &state.assign_project_id,
                                            article,
                                            Some(&state.assign_subcat),
                                        );
                                        actions.push(ReaderAction::Toast(format!(
                                            "Added journal to '{}' -> '{}'.",
                                            current_proj.name, state.assign_subcat
                                        )));
                                    }
                                });

                                let linked: Vec<_> = store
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
                                            if let Some(p) = store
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

                    // ─── In-App Journal Reader Mode Bar ───────────────────────
                    ui.horizontal_wrapped(|ui| {
                        let full_selected = state.active_tab == ReaderTab::FullPaper;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Full Paper Reader (Select text to highlight)")
                                        .size(12.0)
                                        .strong()
                                        .color(if full_selected {
                                            Color32::WHITE
                                        } else {
                                            palette.text_primary
                                        }),
                                )
                                .fill(if full_selected {
                                    palette.accent
                                } else {
                                    palette.bg_subtle
                                }),
                            )
                            .clicked()
                        {
                            state.active_tab = ReaderTab::FullPaper;
                        }

                        let sent_selected = state.active_tab == ReaderTab::SentenceView;
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Abstract Sentences (Click to highlight)")
                                        .size(12.0)
                                        .strong()
                                        .color(if sent_selected {
                                            Color32::WHITE
                                        } else {
                                            palette.text_primary
                                        }),
                                )
                                .fill(if sent_selected {
                                    palette.accent
                                } else {
                                    palette.bg_subtle
                                }),
                            )
                            .clicked()
                        {
                            state.active_tab = ReaderTab::SentenceView;
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("A+").on_hover_text("Increase font size").clicked() {
                                state.reader_font_size =
                                    (state.reader_font_size + 1.0).clamp(12.0, 18.0);
                            }
                            ui.label(
                                RichText::new(format!("{:.0}px", state.reader_font_size))
                                    .size(11.0)
                                    .color(palette.text_muted),
                            );
                            if ui.small_button("A-").on_hover_text("Decrease font size").clicked() {
                                state.reader_font_size =
                                    (state.reader_font_size - 1.0).clamp(12.0, 18.0);
                            }
                        });
                    });

                    ui.add_space(6.0);

                    match state.active_tab {
                        ReaderTab::FullPaper => {
                            render_full_paper_mode(
                                ctx,
                                ui,
                                store,
                                state,
                                article,
                                fetching_full_text,
                                &user_highlights,
                                current_question,
                                palette,
                                &mut actions,
                            );
                        }
                        ReaderTab::SentenceView => {
                            render_sentence_mode(
                                ui,
                                store,
                                state,
                                article,
                                &user_highlights,
                                current_question,
                                palette,
                                &mut actions,
                            );
                        }
                    }

                    // ─── Custom Passage Highlight Input ───────────────────────
                    ui.add_space(10.0);
                    ui.collapsing("Add Custom Highlight Quote (e.g., from external PDF)", |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut state.custom_highlight_text)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .hint_text("Paste any exact quote from the paper..."),
                        );
                        ui.add_space(4.0);
                        if ui
                            .add_enabled(
                                !state.custom_highlight_text.trim().is_empty(),
                                egui::Button::new("Save Custom Highlight"),
                            )
                            .clicked()
                        {
                            ensure_default_highlight_targets(
                                store,
                                state,
                                current_question,
                                article,
                            );
                            let quote = state.custom_highlight_text.trim().to_string();
                            let q_ctx = if !state.selected_hl_question.trim().is_empty() {
                                Some(state.selected_hl_question.trim().to_string())
                            } else {
                                article.matched_question.clone()
                            };
                            store.add_highlight_categorized(
                                article,
                                quote,
                                state.selected_hl_color,
                                state.highlight_note_input.clone(),
                                state.selected_hl_category_id.clone(),
                                q_ctx,
                            );
                            state.custom_highlight_text.clear();
                            state.highlight_note_input.clear();
                            actions.push(ReaderAction::Toast(
                                "Saved custom highlight.".to_string(),
                            ));
                        }
                    });

                    // ─── Saved Highlights for This Journal ────────────────────
                    let refreshed_highlights: Vec<UserHighlight> = store
                        .highlights_for_journal(&article.id)
                        .into_iter()
                        .cloned()
                        .collect();

                    if !refreshed_highlights.is_empty() {
                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "Saved Highlights for This Journal ({})",
                                refreshed_highlights.len()
                            ))
                            .size(13.5)
                            .strong()
                            .color(palette.text_primary),
                        );
                        ui.add_space(4.0);

                        let mut to_delete: Option<String> = None;
                        for h in &refreshed_highlights {
                            let (bg, fg) = palette.highlight_colors(h.color);
                            let cat_info = h.category_id.as_deref().and_then(|cid| {
                                store
                                    .state
                                    .highlight_categories
                                    .iter()
                                    .find(|c| c.id == cid)
                            });

                            egui::Frame::NONE
                                .fill(bg)
                                .stroke(Stroke::new(1.0_f32, palette.border))
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::same(8))
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.label(
                                            RichText::new(h.color.label().to_uppercase())
                                                .size(10.5)
                                                .strong()
                                                .color(fg),
                                        );
                                        if let Some(cat) = cat_info {
                                            let cat_col = parse_hex_color(&cat.color_hex);
                                            render_pill(
                                                ui,
                                                &cat.name,
                                                cat_col.linear_multiply(0.22),
                                                cat_col,
                                            );
                                        }
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui.small_button("Delete").clicked() {
                                                    to_delete = Some(h.id.clone());
                                                }
                                            },
                                        );
                                    });
                                    if let Some(q) =
                                        h.question_context.as_deref().filter(|s| !s.is_empty())
                                    {
                                        ui.label(
                                            RichText::new(format!("Q: {q}"))
                                                .size(11.0)
                                                .strong()
                                                .color(fg),
                                        );
                                    }
                                    ui.label(
                                        RichText::new(format!("\"{}\"", h.text))
                                            .size(12.5)
                                            .color(fg),
                                    );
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
                            store.delete_highlight(&id);
                            actions.push(ReaderAction::Toast("Deleted highlight.".to_string()));
                        }
                    }
                });
        });

    // ─── Floating Block-Text Selection Highlight Popover ─────────────────────
    if state.show_selection_popup {
        render_selection_highlight_popup(
            ctx,
            store,
            state,
            article,
            current_question,
            palette,
            &mut actions,
        );
    }

    actions
}

#[allow(clippy::too_many_arguments)]
fn render_full_paper_mode(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    store: &WorkspaceStore,
    state: &mut ReaderViewState,
    article: &JournalArticle,
    fetching_full_text: bool,
    user_highlights: &[UserHighlight],
    current_question: &str,
    palette: Palette,
    actions: &mut Vec<ReaderAction>,
) {
    // Banner prompting user to load full paper if only abstract is currently available
    if article.full_text_sections.is_empty() {
        egui::Frame::NONE
            .fill(palette.accent_soft)
            .stroke(Stroke::new(1.0_f32, palette.accent))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if fetching_full_text {
                        ui.spinner();
                        ui.label(
                            RichText::new(
                                "Loading full paper text into the app reader...",
                            )
                            .size(12.0)
                            .color(palette.text_primary),
                        );
                    } else {
                        ui.label(
                            RichText::new(
                                "Showing abstract/excerpt. Drag across any text below to highlight, or load the full paper:",
                            )
                            .size(12.0)
                            .color(palette.text_primary),
                        );
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Load Full Journal Text in App")
                                        .size(11.5)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(palette.accent),
                            )
                            .clicked()
                        {
                            actions.push(ReaderAction::FetchFullText(article.clone()));
                        }
                    }
                });
            });
        ui.add_space(6.0);
    } else {
        ui.label(
            RichText::new(
                "Tip: Block/drag your mouse over any passage below to pop up the highlight & category selector.",
            )
            .size(11.5)
            .color(palette.text_muted),
        );
        ui.add_space(4.0);
    }

    let full_text = build_full_paper_display_text(article);
    if full_text.is_empty() {
        ui.label(
            RichText::new(
                "No abstract or full text is currently loaded for this paper. Click 'Load Full Paper in App' or use Unpaywall / Institutional Proxy above.",
            )
            .italics()
            .color(palette.text_muted),
        );
        return;
    }

    // Reserve a top inline backup action bar if the user currently has text selected
    let pending_sel_key = egui::Id::new(("citelens_live_sel", &article.id));
    let prev_live_sel: Option<String> = ctx.data(|d| d.get_temp(pending_sel_key));

    if let Some(live) = prev_live_sel.as_deref().filter(|s| s.chars().count() >= 4) {
        egui::Frame::NONE
            .fill(palette.answer_bg)
            .stroke(Stroke::new(1.0_f32, palette.answer_border))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("[{} chars selected]", live.chars().count()))
                            .size(12.0)
                            .strong()
                            .color(palette.answer_text),
                    );
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Highlight Selection")
                                    .size(12.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(palette.accent),
                        )
                        .clicked()
                    {
                        state.active_selection_text = Some(live.to_string());
                        state.popup_pos = ctx.pointer_latest_pos();
                        ensure_default_highlight_targets(store, state, current_question, article);
                        state.show_selection_popup = true;
                    }
                    if ui.small_button("Copy Selected").clicked() {
                        actions.push(ReaderAction::CopyText {
                            text: live.to_string(),
                            label: "selected passage".to_string(),
                        });
                    }
                });
            });
        ui.add_space(6.0);
    }

    // Read-only selectable TextEdit with custom highlight layouter
    let font_size = state.reader_font_size;
    let auto_highlights = &article.auto_highlights;

    let mut layouter = |ui: &egui::Ui, string: &str, wrap_width: f32| {
        let job = build_reader_layout_job(
            string,
            wrap_width,
            font_size,
            palette,
            user_highlights,
            auto_highlights,
        );
        ui.fonts(|f| f.layout_job(job))
    };

    let output = egui::Frame::NONE
        .fill(if palette.dark {
            Color32::from_rgb(20, 25, 38)
        } else {
            Color32::from_rgb(252, 253, 255)
        })
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            let mut read_only_str: &str = full_text.as_str();
            egui::TextEdit::multiline(&mut read_only_str)
                .id(egui::Id::new(("reader_full_text_edit", &article.id)))
                .desired_width(f32::INFINITY)
                .frame(false)
                .layouter(&mut layouter)
                .show(ui)
        })
        .inner;

    // Detect mouse text blocking (selection) from output.cursor_range
    let mut current_selection: Option<String> = None;
    if let Some(range) = output.cursor_range {
        let a = range.primary.ccursor.index;
        let b = range.secondary.ccursor.index;
        if a != b {
            let lo = a.min(b);
            let hi = a.max(b);
            let selected: String = full_text.chars().skip(lo).take(hi - lo).collect();
            let trimmed = selected.trim().to_string();
            if trimmed.chars().count() >= 4 {
                current_selection = Some(trimmed);
            }
        }
    }

    // Store live selection for the backup inline bar
    ctx.data_mut(|d| {
        if let Some(sel) = &current_selection {
            d.insert_temp(pending_sel_key, sel.clone());
        } else if output.response.has_focus() {
            d.remove::<String>(pending_sel_key);
        }
    });

    // Trigger floating highlight popover when user finishes dragging / double-clicking / triple-clicking a passage
    let finished_selection = output.response.drag_stopped()
        || output.response.double_clicked()
        || output.response.triple_clicked()
        || (ui.input(|i| i.pointer.primary_released()) && output.response.hovered());
    if let Some(sel) = current_selection {
        if finished_selection {
            state.active_selection_text = Some(sel);
            state.popup_pos = ctx
                .pointer_latest_pos()
                .or_else(|| Some(output.response.rect.center()));
            ensure_default_highlight_targets(store, state, current_question, article);
            state.show_selection_popup = true;
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_selection_highlight_popup(
    ctx: &egui::Context,
    store: &mut WorkspaceStore,
    state: &mut ReaderViewState,
    article: &JournalArticle,
    current_question: &str,
    palette: Palette,
    actions: &mut Vec<ReaderAction>,
) {
    let Some(selected_text) = state.active_selection_text.clone() else {
        state.show_selection_popup = false;
        return;
    };

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.show_selection_popup = false;
        state.active_selection_text = None;
        return;
    }

    let screen = ctx.screen_rect();
    let popup_w = 390.0_f32;
    let popup_h = 390.0_f32;
    let raw_pos = state.popup_pos.unwrap_or_else(|| screen.center());
    let clamped_x = (raw_pos.x + 12.0).clamp(
        screen.left() + 12.0,
        (screen.right() - popup_w - 12.0).max(screen.left() + 12.0),
    );
    let clamped_y = (raw_pos.y + 12.0).clamp(
        screen.top() + 12.0,
        (screen.bottom() - popup_h - 12.0).max(screen.top() + 12.0),
    );

    let norm_sel = normalize_passage(&selected_text);
    let already_exists = store
        .highlights_for_journal(&article.id)
        .iter()
        .any(|h| normalize_passage(&h.text) == norm_sel);

    let mut open = state.show_selection_popup;
    let mut should_close = false;

    egui::Window::new("Highlight Selected Passage")
        .id(egui::Id::new("citelens_selection_highlight_popup"))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .fixed_pos(egui::pos2(clamped_x, clamped_y))
        .min_width(popup_w)
        .max_width(popup_w)
        .show(ctx, |ui| {
            ui.set_width(popup_w - 24.0);

            // Quoted passage preview styled in chosen highlight color
            let preview = if selected_text.chars().count() > 210 {
                let short: String = selected_text.chars().take(210).collect();
                format!("\"{short}...\"")
            } else {
                format!("\"{selected_text}\"")
            };
            let (hl_bg, hl_fg) = palette.highlight_colors(state.selected_hl_color);
            egui::Frame::NONE
                .fill(hl_bg)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    ui.label(RichText::new(preview).size(12.0).italics().color(hl_fg));
                });

            if already_exists {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Already highlighted — saving will update this highlight (no duplicate).",
                    )
                    .size(11.0)
                    .strong()
                    .color(palette.warning),
                );
            }

            ui.add_space(8.0);

            // 1. Highlight Type
            ui.label(
                RichText::new("1. Highlight Type")
                    .size(12.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.horizontal_wrapped(|ui| {
                for hc in HighlightColor::all() {
                    let (bg, fg) = palette.highlight_colors(hc);
                    let is_sel = state.selected_hl_color == hc;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(hc.label()).size(11.5).strong().color(fg),
                            )
                            .fill(bg)
                            .stroke(Stroke::new(
                                if is_sel { 2.0_f32 } else { 0.8_f32 },
                                if is_sel {
                                    palette.accent
                                } else {
                                    palette.border
                                },
                            )),
                        )
                        .clicked()
                    {
                        state.selected_hl_color = hc;
                    }
                }
            });

            ui.add_space(8.0);

            // 2. Where to Put It (Highlight Study Category)
            ui.label(
                RichText::new("2. Where to Put It (Highlight Category)")
                    .size(12.0)
                    .strong()
                    .color(palette.text_primary),
            );
            let categories = store.state.highlight_categories.clone();
            let selected_cat_label = state
                .selected_hl_category_id
                .as_deref()
                .and_then(|cid| categories.iter().find(|c| c.id == cid))
                .map(|c| c.name.clone())
                .unwrap_or_else(|| "Uncategorized".to_string());

            egui::ComboBox::from_id_salt("popup_hl_category_combo")
                .width(popup_w - 40.0)
                .selected_text(selected_cat_label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut state.selected_hl_category_id,
                        None,
                        "Uncategorized",
                    );
                    for cat in &categories {
                        ui.selectable_value(
                            &mut state.selected_hl_category_id,
                            Some(cat.id.clone()),
                            &cat.name,
                        );
                    }
                });

            ui.add_space(8.0);

            // 3. Research Question
            ui.label(
                RichText::new("3. Research Question")
                    .size(12.0)
                    .strong()
                    .color(palette.text_primary),
            );
            let q_options = collect_question_options(
                store,
                state.selected_hl_category_id.as_deref(),
                current_question,
                article,
            );
            let selected_q_label = if state.selected_hl_question.trim().is_empty() {
                "(General / No specific question)".to_string()
            } else {
                let s = state.selected_hl_question.trim();
                if s.chars().count() > 48 {
                    let trunc: String = s.chars().take(48).collect();
                    format!("{trunc}...")
                } else {
                    s.to_string()
                }
            };

            egui::ComboBox::from_id_salt("popup_hl_question_combo")
                .width(popup_w - 40.0)
                .selected_text(selected_q_label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut state.selected_hl_question,
                        String::new(),
                        "(General / No specific question)",
                    );
                    for q in &q_options {
                        ui.selectable_value(&mut state.selected_hl_question, q.clone(), q);
                    }
                });

            ui.add_space(4.0);
            // Inline "+ New Question" box
            ui.horizontal(|ui| {
                let edit_resp = ui.add_sized(
                    [popup_w - 134.0, 24.0],
                    egui::TextEdit::singleline(&mut state.new_question_inline)
                        .hint_text("+ Add new question to category..."),
                );
                let enter_add =
                    edit_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let add_clicked = ui
                    .add_enabled(
                        !state.new_question_inline.trim().is_empty(),
                        egui::Button::new("+ New Question"),
                    )
                    .clicked();

                if (add_clicked || enter_add) && !state.new_question_inline.trim().is_empty() {
                    let new_q = state.new_question_inline.trim().to_string();
                    if let Some(cid) = state.selected_hl_category_id.as_deref() {
                        store.add_question_to_highlight_category(cid, &new_q);
                    }
                    state.selected_hl_question = new_q;
                    state.new_question_inline.clear();
                    actions.push(ReaderAction::Toast(
                        "Added question to highlight category.".to_string(),
                    ));
                }
            });

            ui.add_space(8.0);

            // 4. Optional Note
            ui.label(
                RichText::new("4. Note (Optional)")
                    .size(12.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.add_sized(
                [popup_w - 32.0, 26.0],
                egui::TextEdit::singleline(&mut state.highlight_note_input)
                    .hint_text("Why does this passage matter?"),
            );

            ui.add_space(6.0);
            if !store.is_bookmarked(&article.id) {
                ui.checkbox(
                    &mut state.popup_also_bookmark,
                    format!("Also bookmark paper in '{}'", state.bookmark_category),
                );
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new(if already_exists {
                                "Update Highlight"
                            } else {
                                "Save Highlight"
                            })
                            .strong()
                            .color(Color32::WHITE),
                        )
                        .fill(palette.accent),
                    )
                    .clicked()
                {
                    let final_q = if !state.new_question_inline.trim().is_empty() {
                        state.new_question_inline.trim().to_string()
                    } else {
                        state.selected_hl_question.trim().to_string()
                    };
                    let q_ctx = if final_q.is_empty() {
                        None
                    } else {
                        Some(final_q)
                    };

                    store.add_highlight_categorized(
                        article,
                        selected_text.clone(),
                        state.selected_hl_color,
                        state.highlight_note_input.clone(),
                        state.selected_hl_category_id.clone(),
                        q_ctx.clone(),
                    );

                    if state.popup_also_bookmark && !store.is_bookmarked(&article.id) {
                        store.toggle_bookmark_in_category(
                            article,
                            q_ctx,
                            Some(&state.bookmark_category),
                        );
                    }

                    state.highlight_note_input.clear();
                    state.new_question_inline.clear();
                    should_close = true;
                    actions.push(ReaderAction::Toast(if already_exists {
                        format!(
                            "Updated {} highlight (no duplicate created).",
                            state.selected_hl_color.label()
                        )
                    } else {
                        format!(
                            "Saved {} highlight.",
                            state.selected_hl_color.label()
                        )
                    }));
                }

                if ui.button("Cancel").clicked() {
                    should_close = true;
                }
            });
        });

    if !open || should_close {
        state.show_selection_popup = false;
        state.active_selection_text = None;
        let pending_sel_key = egui::Id::new(("citelens_live_sel", &article.id));
        ctx.data_mut(|d| d.remove::<String>(pending_sel_key));
    }
}

#[allow(clippy::too_many_arguments)]
fn render_sentence_mode(
    ui: &mut egui::Ui,
    store: &mut WorkspaceStore,
    state: &mut ReaderViewState,
    article: &JournalArticle,
    user_highlights: &[UserHighlight],
    current_question: &str,
    palette: Palette,
    actions: &mut Vec<ReaderAction>,
) {
    ensure_default_highlight_targets(store, state, current_question, article);

    ui.label(
        RichText::new(
            "Auto-highlighted sentences answer your question. Click any sentence to save or update it (duplicates are prevented).",
        )
        .size(11.5)
        .color(palette.text_muted),
    );
    ui.add_space(6.0);

    // Brush color selector
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new("Highlight brush:")
                .size(11.5)
                .color(palette.text_secondary),
        );
        for hc in HighlightColor::all() {
            let (bg, fg) = palette.highlight_colors(hc);
            let selected = state.selected_hl_color == hc;
            let btn = egui::Button::new(RichText::new(hc.label()).size(11.5).strong().color(fg))
                .fill(bg)
                .stroke(Stroke::new(
                    if selected { 2.0_f32 } else { 0.8_f32 },
                    if selected {
                        palette.accent
                    } else {
                        palette.border
                    },
                ));
            if ui.add(btn).clicked() {
                state.selected_hl_color = hc;
            }
        }
    });

    ui.add_space(4.0);
    // Target Category + Question selectors for quick sentence clicking
    let categories = store.state.highlight_categories.clone();
    let cat_label = state
        .selected_hl_category_id
        .as_deref()
        .and_then(|cid| categories.iter().find(|c| c.id == cid))
        .map(|c| c.name.clone())
        .unwrap_or_else(|| "Uncategorized".to_string());

    let q_options = collect_question_options(
        store,
        state.selected_hl_category_id.as_deref(),
        current_question,
        article,
    );
    let q_label = if state.selected_hl_question.trim().is_empty() {
        "(General)".to_string()
    } else {
        let s = state.selected_hl_question.trim();
        if s.chars().count() > 36 {
            let t: String = s.chars().take(36).collect();
            format!("{t}...")
        } else {
            s.to_string()
        }
    };

    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Category:").size(11.5).color(palette.text_muted));
        egui::ComboBox::from_id_salt("sentence_hl_cat")
            .selected_text(cat_label)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.selected_hl_category_id, None, "Uncategorized");
                for c in &categories {
                    ui.selectable_value(
                        &mut state.selected_hl_category_id,
                        Some(c.id.clone()),
                        &c.name,
                    );
                }
            });

        ui.label(RichText::new("Question:").size(11.5).color(palette.text_muted));
        egui::ComboBox::from_id_salt("sentence_hl_question")
            .selected_text(q_label)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut state.selected_hl_question, String::new(), "(General)");
                for q in &q_options {
                    ui.selectable_value(&mut state.selected_hl_question, q.clone(), q);
                }
            });
    });

    ui.add_space(4.0);
    ui.add_sized(
        [ui.available_width(), 26.0],
        egui::TextEdit::singleline(&mut state.highlight_note_input)
            .hint_text("Optional note to attach when you click a sentence..."),
    );
    ui.add_space(6.0);

    let body_text = if !article.abstract_text.is_empty() {
        article.abstract_text.as_str()
    } else {
        article.full_text_excerpt.as_deref().unwrap_or("")
    };

    if body_text.is_empty() {
        ui.label(
            RichText::new(
                "No publisher abstract was provided for this entry. Switch to 'Full Paper Reader' and click 'Load Full Paper in App', or use Unpaywall / Institutional Proxy.",
            )
            .italics()
            .color(palette.text_muted),
        );
        return;
    }

    let sentences = split_into_sentences(body_text);
    let mut sentence_clicked: Option<(String, bool)> = None;

    for (idx, sentence) in sentences.iter().enumerate() {
        let norm_sent = normalize_passage(sentence);
        let auto_match = article
            .auto_highlights
            .iter()
            .find(|ah| ah.sentence_index == idx);
        let manual_match = user_highlights
            .iter()
            .find(|uh| normalize_passage(&uh.text) == norm_sent);

        let is_already_highlighted = manual_match.is_some();

        let (bg, fg, tag) = if let Some(uh) = manual_match {
            let (b, f) = palette.highlight_colors(uh.color);
            (
                b,
                f,
                Some(format!(
                    "SAVED {} • Already Highlighted (Click to update)",
                    uh.color.label().to_uppercase()
                )),
            )
        } else if let Some(ah) = auto_match {
            (
                palette.answer_bg,
                palette.answer_text,
                Some(format!("AUTO ANSWER • {}", ah.reason)),
            )
        } else {
            (Color32::TRANSPARENT, palette.text_primary, None)
        };

        let hover_hint = if is_already_highlighted {
            "Already highlighted — click to update color, category, or note (no duplicate)"
        } else {
            "Click to highlight and save this sentence"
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
                ui.set_min_width(ui.available_width());
                if let Some(t) = &tag {
                    ui.label(
                        RichText::new(t)
                            .size(10.0)
                            .strong()
                            .color(palette.accent),
                    );
                }
                ui.label(
                    RichText::new(sentence)
                        .size(state.reader_font_size)
                        .color(fg),
                );
            })
            .response
            .interact(egui::Sense::click())
            .on_hover_text(hover_hint);

        if frame_resp.clicked() {
            sentence_clicked = Some((sentence.clone(), is_already_highlighted));
        }
        ui.add_space(3.0);
    }

    if let Some((sent, was_existing)) = sentence_clicked {
        let q_ctx = if !state.selected_hl_question.trim().is_empty() {
            Some(state.selected_hl_question.trim().to_string())
        } else if !current_question.trim().is_empty() {
            Some(current_question.trim().to_string())
        } else {
            article.matched_question.clone()
        };

        store.add_highlight_categorized(
            article,
            sent,
            state.selected_hl_color,
            state.highlight_note_input.clone(),
            state.selected_hl_category_id.clone(),
            q_ctx,
        );
        state.highlight_note_input.clear();
        actions.push(ReaderAction::Toast(if was_existing {
            format!(
                "Updated existing {} highlight (no duplicate created).",
                state.selected_hl_color.label()
            )
        } else {
            format!(
                "Saved {} highlight to journal.",
                state.selected_hl_color.label()
            )
        }));
    }
}
