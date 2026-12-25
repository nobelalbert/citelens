use crate::citations::{format_apa_citation, format_bibtex_citation, format_ris_citation};
use crate::models::{BookmarkRecord, JournalArticle};
use crate::storage::WorkspaceStore;
use crate::ui::theme::{render_pill, Palette};
use egui::{Color32, CornerRadius, Margin, RichText, Stroke};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookmarkGroupMode {
    AllList,
    ByCitationCategory,
    ByJournalVenue,
}

#[derive(Debug, Clone)]
pub struct BookmarksViewState {
    pub filter_text: String,
    pub selected_category_filter: String,
    pub group_mode: BookmarkGroupMode,
    pub new_category_input: String,
    pub editing_bookmark_id: Option<String>,
    pub editing_notes: String,
    pub editing_tags: String,
    pub editing_category: String,
}

impl Default for BookmarksViewState {
    fn default() -> Self {
        Self {
            filter_text: String::new(),
            selected_category_filter: "All".to_string(),
            group_mode: BookmarkGroupMode::ByCitationCategory,
            new_category_input: String::new(),
            editing_bookmark_id: None,
            editing_notes: String::new(),
            editing_tags: String::new(),
            editing_category: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum BookmarkAction {
    OpenInReader(JournalArticle),
    CopyText { text: String, label: String },
    Toast(String),
}

struct PendingMutations {
    recategorize: Option<(String, String)>,
    save_meta: Option<(String, String, Vec<String>, String)>,
    remove_bookmark_id: Option<String>,
}

impl Default for PendingMutations {
    fn default() -> Self {
        Self {
            recategorize: None,
            save_meta: None,
            remove_bookmark_id: None,
        }
    }
}

fn category_pill_colors(category: &str, categories: &[String], palette: Palette) -> (Color32, Color32) {
    let idx = categories
        .iter()
        .position(|c| c.eq_ignore_ascii_case(category))
        .unwrap_or_else(|| {
            category
                .bytes()
                .fold(0usize, |acc, b| acc.wrapping_add(b as usize))
        });

    if palette.dark {
        const DARK_STYLES: [(Color32, Color32); 6] = [
            (Color32::from_rgb(43, 48, 86), Color32::from_rgb(165, 180, 252)),   // Indigo
            (Color32::from_rgb(16, 72, 64), Color32::from_rgb(153, 246, 228)),   // Teal
            (Color32::from_rgb(78, 52, 18), Color32::from_rgb(253, 230, 138)),   // Amber
            (Color32::from_rgb(86, 28, 48), Color32::from_rgb(253, 164, 175)),   // Rose
            (Color32::from_rgb(20, 62, 92), Color32::from_rgb(186, 230, 253)),   // Sky
            (Color32::from_rgb(58, 36, 86), Color32::from_rgb(221, 214, 254)),   // Violet
        ];
        DARK_STYLES[idx % DARK_STYLES.len()]
    } else {
        const LIGHT_STYLES: [(Color32, Color32); 6] = [
            (Color32::from_rgb(233, 236, 255), Color32::from_rgb(55, 48, 163)),  // Indigo
            (Color32::from_rgb(204, 251, 241), Color32::from_rgb(15, 118, 110)), // Teal
            (Color32::from_rgb(254, 243, 199), Color32::from_rgb(146, 64, 14)),  // Amber
            (Color32::from_rgb(255, 228, 230), Color32::from_rgb(159, 18, 57)),  // Rose
            (Color32::from_rgb(224, 242, 254), Color32::from_rgb(3, 105, 161)),  // Sky
            (Color32::from_rgb(237, 233, 254), Color32::from_rgb(109, 40, 217)), // Violet
        ];
        LIGHT_STYLES[idx % LIGHT_STYLES.len()]
    }
}

fn normalized_category(raw: &str, categories: &[String]) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return categories
            .first()
            .cloned()
            .unwrap_or_else(|| "Primary Citations".to_string());
    }
    if let Some(existing) = categories.iter().find(|c| c.eq_ignore_ascii_case(trimmed)) {
        existing.clone()
    } else {
        trimmed.to_string()
    }
}

fn venue_display_name(article: &JournalArticle) -> String {
    let trimmed = article.journal_name.trim();
    if trimmed.is_empty() {
        "Unspecified Journal".to_string()
    } else {
        trimmed.to_string()
    }
}

fn render_group_header(
    ui: &mut egui::Ui,
    title: &str,
    count: usize,
    pill_bg: Color32,
    pill_fg: Color32,
    articles: &[JournalArticle],
    palette: Palette,
    actions: &mut Vec<BookmarkAction>,
    is_citation_category: bool,
) {
    egui::Frame::NONE
        .fill(palette.bg_subtle)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let (dot_rect, _) =
                    ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 4.5, pill_fg);

                ui.label(
                    RichText::new(title)
                        .size(14.5)
                        .strong()
                        .color(palette.text_primary),
                );

                let count_label = if count == 1 {
                    "1 journal".to_string()
                } else {
                    format!("{count} journals")
                };
                render_pill(ui, &count_label, pill_bg, pill_fg);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let bib_label = if is_citation_category {
                        "Copy All BibTeX in Category"
                    } else {
                        "Copy All BibTeX"
                    };
                    if ui.small_button(bib_label).clicked() {
                        let text = articles
                            .iter()
                            .map(format_bibtex_citation)
                            .collect::<Vec<_>>()
                            .join("\n\n");
                        actions.push(BookmarkAction::CopyText {
                            text,
                            label: format!("all BibTeX citations in '{title}' ({count})"),
                        });
                    }

                    let apa_label = if is_citation_category {
                        "Copy All APA in Category"
                    } else {
                        "Copy All APA"
                    };
                    if ui.small_button(apa_label).clicked() {
                        let text = articles
                            .iter()
                            .map(format_apa_citation)
                            .collect::<Vec<_>>()
                            .join("\n\n");
                        actions.push(BookmarkAction::CopyText {
                            text,
                            label: format!("all APA citations in '{title}' ({count})"),
                        });
                    }
                });
            });
        });
}

fn render_bookmark_card(
    ui: &mut egui::Ui,
    bm: &BookmarkRecord,
    article: &JournalArticle,
    categories: &[String],
    state: &mut BookmarksViewState,
    palette: Palette,
    actions: &mut Vec<BookmarkAction>,
    mutations: &mut PendingMutations,
    id_prefix: &str,
) {
    let current_cat = normalized_category(&bm.citation_category, categories);
    let (cat_bg, cat_fg) = category_pill_colors(&current_cat, categories, palette);
    let venue = venue_display_name(article);
    let (oa_bg, oa_fg) = palette.access_badge_colors(article.oa_status);

    egui::Frame::NONE
        .fill(palette.bg_card)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            // Top metadata strip: citation category pill + quick recategorize ComboBox + venue + year + credibility/access
            ui.horizontal_wrapped(|ui| {
                render_pill(ui, &current_cat, cat_bg, cat_fg);

                let mut chosen_cat = current_cat.clone();
                egui::ComboBox::from_id_salt(format!("bm_quick_cat_{id_prefix}_{}", bm.journal_id))
                    .selected_text(format!("Move: {chosen_cat}"))
                    .width(168.0)
                    .show_ui(ui, |ui| {
                        for cat in categories {
                            ui.selectable_value(&mut chosen_cat, cat.clone(), cat);
                        }
                    });
                if !chosen_cat.eq_ignore_ascii_case(&current_cat) {
                    mutations.recategorize = Some((bm.journal_id.clone(), chosen_cat));
                }

                render_pill(ui, &venue, palette.bg_subtle, palette.text_secondary);

                if let Some(year) = article.year {
                    render_pill(
                        ui,
                        &year.to_string(),
                        palette.bg_subtle,
                        palette.text_secondary,
                    );
                }

                let cred_label = if let Some(first_badge) = article.credibility_badges.first() {
                    format!("{} ({}/100)", first_badge, article.credibility_score)
                } else if article.is_peer_reviewed {
                    format!("Peer-Reviewed ({}/100)", article.credibility_score)
                } else {
                    format!("Credibility {}/100", article.credibility_score)
                };
                render_pill(ui, &cred_label, palette.accent_soft, palette.accent);

                render_pill(ui, article.oa_status.label(), oa_bg, oa_fg);
            });

            ui.add_space(6.0);

            // Title & APA citation preview
            ui.label(
                RichText::new(&article.title)
                    .size(15.0)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.label(
                RichText::new(format_apa_citation(article))
                    .size(11.5)
                    .color(palette.text_muted),
            );

            // Saved Research Question context
            if let Some(q) = &bm.question_context {
                if !q.trim().is_empty() {
                    ui.add_space(5.0);
                    ui.label(
                        RichText::new(format!("Research Question: {}", q.trim()))
                            .size(12.0)
                            .strong()
                            .color(palette.accent),
                    );
                }
            }

            // Auto-highlighted answer snippet (if present)
            if let Some(ah) = article.auto_highlights.first() {
                ui.add_space(5.0);
                egui::Frame::NONE
                    .fill(palette.answer_bg)
                    .stroke(Stroke::new(1.0_f32, palette.answer_border))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        if !ah.reason.is_empty() {
                            ui.label(
                                RichText::new(format!("HIGHLIGHTED ANSWER • {}", ah.reason))
                                    .size(10.0)
                                    .strong()
                                    .color(palette.accent),
                            );
                        }
                        ui.label(
                            RichText::new(format!("\"{}\"", ah.text))
                                .size(12.0)
                                .color(palette.answer_text),
                        );
                    });
            }

            // Tags
            if !bm.tags.is_empty() {
                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    for tag in &bm.tags {
                        render_pill(
                            ui,
                            &format!("#{tag}"),
                            palette.bg_subtle,
                            palette.text_secondary,
                        );
                    }
                });
            }

            // Inline Notes, Tags & Category Editor
            let is_editing = state.editing_bookmark_id.as_deref() == Some(bm.journal_id.as_str());
            if is_editing {
                ui.add_space(8.0);
                egui::Frame::NONE
                    .fill(palette.bg_subtle)
                    .stroke(Stroke::new(1.0_f32, palette.border))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::same(10))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Citation Category:")
                                    .size(12.0)
                                    .strong()
                                    .color(palette.text_secondary),
                            );
                            egui::ComboBox::from_id_salt(format!(
                                "bm_edit_cat_{id_prefix}_{}",
                                bm.journal_id
                            ))
                            .selected_text(&state.editing_category)
                            .width(220.0)
                            .show_ui(ui, |ui| {
                                for cat in categories {
                                    ui.selectable_value(
                                        &mut state.editing_category,
                                        cat.clone(),
                                        cat,
                                    );
                                }
                            });
                        });

                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Citation Notes:")
                                .size(12.0)
                                .strong()
                                .color(palette.text_secondary),
                        );
                        ui.add_sized(
                            [ui.available_width(), 54.0],
                            egui::TextEdit::multiline(&mut state.editing_notes)
                                .desired_rows(2)
                                .hint_text("Why you want to cite this journal, section/page notes, key quotes..."),
                        );

                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Tags (comma-separated):")
                                .size(12.0)
                                .strong()
                                .color(palette.text_secondary),
                        );
                        ui.add_sized(
                            [ui.available_width(), 26.0],
                            egui::TextEdit::singleline(&mut state.editing_tags)
                                .hint_text("e.g., chapter-2, benchmark, methodology, primary"),
                        );

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Save Changes")
                                            .strong()
                                            .color(Color32::WHITE),
                                    )
                                    .fill(palette.accent),
                                )
                                .clicked()
                            {
                                let tags: Vec<String> = state
                                    .editing_tags
                                    .split(',')
                                    .map(|s| s.trim().to_string())
                                    .filter(|s| !s.is_empty())
                                    .collect();
                                mutations.save_meta = Some((
                                    bm.journal_id.clone(),
                                    state.editing_notes.clone(),
                                    tags,
                                    state.editing_category.clone(),
                                ));
                                state.editing_bookmark_id = None;
                            }
                            if ui.button("Cancel").clicked() {
                                state.editing_bookmark_id = None;
                            }
                        });
                    });
            } else if !bm.notes.trim().is_empty() {
                ui.add_space(5.0);
                ui.label(
                    RichText::new(format!("Notes: {}", bm.notes.trim()))
                        .size(12.0)
                        .color(palette.text_secondary),
                );
            }

            // Quick action buttons
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Read Full Paper")
                                .size(12.0)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(palette.accent),
                    )
                    .clicked()
                {
                    actions.push(BookmarkAction::OpenInReader(article.clone()));
                }

                if ui.small_button("Edit Notes & Category").clicked() {
                    state.editing_bookmark_id = Some(bm.journal_id.clone());
                    state.editing_notes = bm.notes.clone();
                    state.editing_tags = bm.tags.join(", ");
                    state.editing_category = current_cat.clone();
                }

                if ui.small_button("Copy APA").clicked() {
                    actions.push(BookmarkAction::CopyText {
                        text: format_apa_citation(article),
                        label: "APA citation".to_string(),
                    });
                }

                if ui.small_button("Copy BibTeX").clicked() {
                    actions.push(BookmarkAction::CopyText {
                        text: format_bibtex_citation(article),
                        label: "BibTeX citation".to_string(),
                    });
                }

                if ui.small_button("Copy RIS").clicked() {
                    actions.push(BookmarkAction::CopyText {
                        text: format_ris_citation(article),
                        label: "RIS citation".to_string(),
                    });
                }

                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Remove Bookmark")
                                .size(11.5)
                                .color(palette.danger),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::new(1.0_f32, palette.border)),
                    )
                    .clicked()
                {
                    mutations.remove_bookmark_id = Some(bm.journal_id.clone());
                }
            });
        });
}

pub fn render_bookmarks_view(
    ui: &mut egui::Ui,
    store: &mut WorkspaceStore,
    state: &mut BookmarksViewState,
    palette: Palette,
) -> Vec<BookmarkAction> {
    let mut actions = Vec::new();

    // Ensure selected category filter still exists (or falls back to "All")
    if state.selected_category_filter != "All"
        && !store
            .state
            .bookmark_categories
            .iter()
            .any(|c| c.eq_ignore_ascii_case(&state.selected_category_filter))
    {
        state.selected_category_filter = "All".to_string();
    }

    // ─── Header Bar ──────────────────────────────────────────────────────
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new("Bookmarked Journals to Cite")
                .size(19.0)
                .strong()
                .color(palette.text_primary),
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Search filter input
            ui.add_sized(
                [270.0, 28.0],
                egui::TextEdit::singleline(&mut state.filter_text)
                    .hint_text("Filter by title, journal, category, tag, note, question..."),
            );
        });
    });

    ui.add_space(6.0);

    // Group-By segmented control row
    ui.horizontal_wrapped(|ui| {
        ui.label(
            RichText::new("Group by:")
                .size(12.0)
                .strong()
                .color(palette.text_muted),
        );

        let modes = [
            (BookmarkGroupMode::ByCitationCategory, "By Citation Category"),
            (BookmarkGroupMode::ByJournalVenue, "By Journal Venue"),
            (BookmarkGroupMode::AllList, "Flat List"),
        ];
        for (mode, label) in modes {
            let active = state.group_mode == mode;
            let btn = egui::Button::new(
                RichText::new(label)
                    .size(12.0)
                    .strong()
                    .color(if active {
                        Color32::WHITE
                    } else {
                        palette.text_primary
                    }),
            )
            .fill(if active {
                palette.accent
            } else {
                palette.bg_subtle
            })
            .stroke(Stroke::new(
                1.0_f32,
                if active { palette.accent } else { palette.border },
            ));
            if ui.add(btn).clicked() {
                state.group_mode = mode;
            }
        }
    });

    ui.add_space(8.0);

    // ─── Citation Category Management Bar ────────────────────────────────
    let categories_snapshot = store.state.bookmark_categories.clone();

    let total_count = store
        .state
        .bookmarks
        .iter()
        .filter(|bm| store.state.articles.contains_key(&bm.journal_id))
        .count();
    let mut category_to_add: Option<String> = None;
    let mut category_to_delete: Option<String> = None;

    egui::Frame::NONE
        .fill(palette.bg_card)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Citation Categories:")
                        .size(12.0)
                        .strong()
                        .color(palette.text_muted),
                );

                // "All (N)" pill button
                let all_active = state.selected_category_filter == "All";
                let all_btn = egui::Button::new(
                    RichText::new(format!("All ({total_count})"))
                        .size(12.0)
                        .strong()
                        .color(if all_active {
                            Color32::WHITE
                        } else {
                            palette.text_primary
                        }),
                )
                .fill(if all_active {
                    palette.accent
                } else {
                    palette.bg_subtle
                })
                .stroke(Stroke::new(
                    1.0_f32,
                    if all_active {
                        palette.accent
                    } else {
                        palette.border
                    },
                ))
                .corner_radius(CornerRadius::same(12));
                if ui.add(all_btn).clicked() {
                    state.selected_category_filter = "All".to_string();
                }

                // Individual category filter pills with counts
                for cat in &categories_snapshot {
                    let count = store
                        .state
                        .bookmarks
                        .iter()
                        .filter(|bm| {
                            store.state.articles.contains_key(&bm.journal_id)
                                && normalized_category(&bm.citation_category, &categories_snapshot)
                                    .eq_ignore_ascii_case(cat)
                        })
                        .count();
                    let active = state.selected_category_filter.eq_ignore_ascii_case(cat);
                    let (pill_bg, pill_fg) =
                        category_pill_colors(cat, &categories_snapshot, palette);

                    let btn = egui::Button::new(
                        RichText::new(format!("{cat} ({count})"))
                            .size(12.0)
                            .strong()
                            .color(if active { Color32::WHITE } else { pill_fg }),
                    )
                    .fill(if active { palette.accent } else { pill_bg })
                    .stroke(Stroke::new(
                        if active { 1.5_f32 } else { 1.0_f32 },
                        if active { palette.accent } else { palette.border },
                    ))
                    .corner_radius(CornerRadius::same(12));

                    if ui.add(btn).clicked() {
                        state.selected_category_filter = cat.clone();
                    }
                }
            });

            ui.add_space(8.0);

            // Inline "+ Add Category" + optional "Delete Category" controls
            ui.horizontal_wrapped(|ui| {
                let edit = ui.add_sized(
                    [230.0, 26.0],
                    egui::TextEdit::singleline(&mut state.new_category_input)
                        .hint_text("New category (e.g., Chapter 2: Assembly)..."),
                );
                let enter_pressed =
                    edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let add_clicked = ui
                    .add_enabled(
                        !state.new_category_input.trim().is_empty(),
                        egui::Button::new(RichText::new("+ Add Category").size(12.0).strong()),
                    )
                    .clicked();

                if (enter_pressed || add_clicked) && !state.new_category_input.trim().is_empty() {
                    category_to_add = Some(state.new_category_input.trim().to_string());
                }

                // Allow deleting the currently selected category when >1 categories exist
                if state.selected_category_filter != "All" && categories_snapshot.len() > 1 {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let del_btn = egui::Button::new(
                            RichText::new("Delete Category")
                                .size(11.5)
                                .color(palette.danger),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::new(1.0_f32, palette.danger));
                        if ui
                            .add(del_btn)
                            .on_hover_text(
                                "Deletes this category and safely moves its bookmarks to the default category.",
                            )
                            .clicked()
                        {
                            category_to_delete = Some(state.selected_category_filter.clone());
                        }
                    });
                }
            });
        });

    if let Some(new_cat) = category_to_add {
        let already_exists = store
            .state
            .bookmark_categories
            .iter()
            .any(|c| c.eq_ignore_ascii_case(&new_cat));
        store.add_bookmark_category(&new_cat);
        state.new_category_input.clear();
        state.selected_category_filter = new_cat.clone();
        if already_exists {
            actions.push(BookmarkAction::Toast(format!(
                "Category '{new_cat}' already exists — selected it."
            )));
        } else {
            actions.push(BookmarkAction::Toast(format!(
                "Added citation category '{new_cat}'."
            )));
        }
    }

    if let Some(del_cat) = category_to_delete {
        let fallback = store
            .state
            .bookmark_categories
            .iter()
            .find(|c| !c.eq_ignore_ascii_case(&del_cat))
            .cloned()
            .unwrap_or_else(|| "Primary Citations".to_string());
        store.delete_bookmark_category(&del_cat);
        state.selected_category_filter = "All".to_string();
        actions.push(BookmarkAction::Toast(format!(
            "Deleted category '{del_cat}'. Moved its bookmarks to '{fallback}'."
        )));
    }

    ui.add_space(10.0);

    // Collect valid bookmarks after any category add/delete mutations
    let valid_bookmarks: Vec<(BookmarkRecord, JournalArticle)> = store
        .state
        .bookmarks
        .iter()
        .filter_map(|bm| {
            let art = store.state.articles.get(&bm.journal_id)?.clone();
            Some((bm.clone(), art))
        })
        .collect();

    // ─── Empty Workspace Bookmarks State ─────────────────────────────────
    if valid_bookmarks.is_empty() {
        egui::Frame::NONE
            .fill(palette.bg_card)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(24))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("No bookmarked journals yet.")
                        .size(15.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Search for a research question and bookmark any journal you plan to cite. You can organize bookmarks by Citation Category or by Journal Venue above.")
                        .color(palette.text_muted),
                );
            });
        return actions;
    }

    // ─── Filtering ───────────────────────────────────────────────────────
    let updated_categories = store.state.bookmark_categories.clone();
    let needle = state.filter_text.trim().to_lowercase();
    let selected_cat_filter = state.selected_category_filter.clone();

    let filtered: Vec<(BookmarkRecord, JournalArticle)> = valid_bookmarks
        .into_iter()
        .filter(|(bm, article)| {
            let norm_cat = normalized_category(&bm.citation_category, &updated_categories);
            if selected_cat_filter != "All" && !norm_cat.eq_ignore_ascii_case(&selected_cat_filter)
            {
                return false;
            }
            if !needle.is_empty() {
                let hay = format!(
                    "{} {} {} {} {} {}",
                    article.title,
                    article.journal_name,
                    norm_cat,
                    bm.tags.join(" "),
                    bm.notes,
                    bm.question_context.as_deref().unwrap_or("")
                )
                .to_lowercase();
                if !hay.contains(&needle) {
                    return false;
                }
            }
            true
        })
        .collect();

    if filtered.is_empty() {
        egui::Frame::NONE
            .fill(palette.bg_card)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(20))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("No bookmarked journals match your current filter.")
                        .size(14.5)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(6.0);
                if ui.button("Clear Filters").clicked() {
                    state.filter_text.clear();
                    state.selected_category_filter = "All".to_string();
                }
            });
        return actions;
    }

    // ─── Grouped / Flat Bookmark Cards ───────────────────────────────────
    let mut mutations = PendingMutations::default();

    egui::ScrollArea::vertical()
        .id_salt("bookmarks_categorized_scroll")
        .show(ui, |ui| match state.group_mode {
            BookmarkGroupMode::ByCitationCategory => {
                // Preserve user category order from store.state.bookmark_categories, plus any uncategorized leftovers
                let mut ordered_groups: Vec<(String, Vec<(BookmarkRecord, JournalArticle)>)> =
                    Vec::new();
                for cat in &updated_categories {
                    let items: Vec<(BookmarkRecord, JournalArticle)> = filtered
                        .iter()
                        .filter(|(bm, _)| {
                            normalized_category(&bm.citation_category, &updated_categories)
                                .eq_ignore_ascii_case(cat)
                        })
                        .cloned()
                        .collect();
                    if !items.is_empty() {
                        ordered_groups.push((cat.clone(), items));
                    }
                }
                // Catch any bookmark whose category wasn't in bookmark_categories
                let mut extras: BTreeMap<String, Vec<(BookmarkRecord, JournalArticle)>> =
                    BTreeMap::new();
                for (bm, art) in &filtered {
                    let norm_cat = normalized_category(&bm.citation_category, &updated_categories);
                    if !updated_categories
                        .iter()
                        .any(|c| c.eq_ignore_ascii_case(&norm_cat))
                    {
                        extras.entry(norm_cat).or_default().push((bm.clone(), art.clone()));
                    }
                }
                for (cat, items) in extras {
                    ordered_groups.push((cat, items));
                }

                for (group_idx, (cat_name, items)) in ordered_groups.iter().enumerate() {
                    let (pill_bg, pill_fg) =
                        category_pill_colors(cat_name, &updated_categories, palette);
                    let group_articles: Vec<JournalArticle> =
                        items.iter().map(|(_, a)| a.clone()).collect();

                    render_group_header(
                        ui,
                        cat_name,
                        items.len(),
                        pill_bg,
                        pill_fg,
                        &group_articles,
                        palette,
                        &mut actions,
                        true,
                    );
                    ui.add_space(6.0);

                    for (bm, article) in items {
                        render_bookmark_card(
                            ui,
                            bm,
                            article,
                            &updated_categories,
                            state,
                            palette,
                            &mut actions,
                            &mut mutations,
                            &format!("cat_{group_idx}"),
                        );
                        ui.add_space(8.0);
                    }
                    ui.add_space(6.0);
                }
            }
            BookmarkGroupMode::ByJournalVenue => {
                let mut by_venue: BTreeMap<String, Vec<(BookmarkRecord, JournalArticle)>> =
                    BTreeMap::new();
                for (bm, article) in &filtered {
                    let venue = venue_display_name(article);
                    by_venue
                        .entry(venue)
                        .or_default()
                        .push((bm.clone(), article.clone()));
                }

                // Sort venues with most bookmarks first, then alphabetically
                let mut venues: Vec<(String, Vec<(BookmarkRecord, JournalArticle)>)> =
                    by_venue.into_iter().collect();
                venues.sort_by(|(name_a, items_a), (name_b, items_b)| {
                    items_b
                        .len()
                        .cmp(&items_a.len())
                        .then_with(|| name_a.to_lowercase().cmp(&name_b.to_lowercase()))
                });

                for (group_idx, (venue_name, items)) in venues.iter().enumerate() {
                    let group_articles: Vec<JournalArticle> =
                        items.iter().map(|(_, a)| a.clone()).collect();

                    render_group_header(
                        ui,
                        venue_name,
                        items.len(),
                        palette.accent_soft,
                        palette.accent,
                        &group_articles,
                        palette,
                        &mut actions,
                        false,
                    );
                    ui.add_space(6.0);

                    for (bm, article) in items {
                        render_bookmark_card(
                            ui,
                            bm,
                            article,
                            &updated_categories,
                            state,
                            palette,
                            &mut actions,
                            &mut mutations,
                            &format!("venue_{group_idx}"),
                        );
                        ui.add_space(8.0);
                    }
                    ui.add_space(6.0);
                }
            }
            BookmarkGroupMode::AllList => {
                for (bm, article) in &filtered {
                    render_bookmark_card(
                        ui,
                        bm,
                        article,
                        &updated_categories,
                        state,
                        palette,
                        &mut actions,
                        &mut mutations,
                        "flat",
                    );
                    ui.add_space(8.0);
                }
            }
        });

    // ─── Apply Deferred Mutations ────────────────────────────────────────
    if let Some((journal_id, new_cat)) = mutations.recategorize {
        store.set_bookmark_category(&journal_id, &new_cat);
        actions.push(BookmarkAction::Toast(format!(
            "Moved bookmark to '{new_cat}'."
        )));
    }

    if let Some((journal_id, notes, tags, cat)) = mutations.save_meta {
        store.add_bookmark_category(&cat);
        store.update_bookmark_meta(&journal_id, notes, tags, Some(cat));
        actions.push(BookmarkAction::Toast(
            "Updated bookmark notes, tags, and citation category.".to_string(),
        ));
    }

    if let Some(journal_id) = mutations.remove_bookmark_id {
        if let Some(art) = store.state.articles.get(&journal_id).cloned() {
            store.toggle_bookmark(&art, None);
            if state.editing_bookmark_id.as_deref() == Some(journal_id.as_str()) {
                state.editing_bookmark_id = None;
            }
            actions.push(BookmarkAction::Toast(format!(
                "Removed '{}' from bookmarks.",
                art.title
            )));
        }
    }

    actions
}
