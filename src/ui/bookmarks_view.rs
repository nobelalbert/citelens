use crate::citations::{format_apa_citation, format_bibtex_citation, format_ris_citation};
use crate::models::{BookmarkRecord, JournalArticle};
use crate::storage::WorkspaceStore;
use crate::ui::theme::{render_pill, Palette};
use egui::{Color32, CornerRadius, Margin, RichText, Stroke};

#[derive(Debug, Clone, Default)]
pub struct BookmarksViewState {
    pub opened_category: Option<String>,
    pub viewing_all_bookmarks: bool,
    pub filter_text: String,
    pub folder_filter_text: String,
    pub show_add_category: bool,
    pub new_category_input: String,
    pub focus_new_category_input: bool,
    pub renaming_category: Option<String>,
    pub rename_input: String,
    pub focus_rename_input: bool,
    pub editing_bookmark_id: Option<String>,
    pub editing_notes: String,
    pub editing_tags: String,
    pub editing_category: String,
}

#[derive(Debug, Clone)]
pub enum BookmarkAction {
    OpenInReader(JournalArticle),
    CopyText { text: String, label: String },
    Toast(String),
}

#[derive(Default)]
struct PendingMutations {
    open_category: Option<String>,
    start_rename_category: Option<String>,
    commit_rename_category: Option<(String, String)>,
    cancel_rename: bool,
    delete_category: Option<String>,
    recategorize: Option<(String, String)>,
    save_meta: Option<(String, String, Vec<String>, String)>,
    remove_bookmark_id: Option<String>,
}

fn category_pill_colors(
    category: &str,
    categories: &[String],
    palette: Palette,
) -> (Color32, Color32) {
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
            (Color32::from_rgb(43, 48, 86), Color32::from_rgb(165, 180, 252)), // Indigo
            (Color32::from_rgb(16, 72, 64), Color32::from_rgb(153, 246, 228)), // Teal
            (Color32::from_rgb(78, 52, 18), Color32::from_rgb(253, 230, 138)), // Amber
            (Color32::from_rgb(86, 28, 48), Color32::from_rgb(253, 164, 175)), // Rose
            (Color32::from_rgb(20, 62, 92), Color32::from_rgb(186, 230, 253)), // Sky
            (Color32::from_rgb(58, 36, 86), Color32::from_rgb(221, 214, 254)), // Violet
        ];
        DARK_STYLES[idx % DARK_STYLES.len()]
    } else {
        const LIGHT_STYLES: [(Color32, Color32); 6] = [
            (Color32::from_rgb(233, 236, 255), Color32::from_rgb(55, 48, 163)), // Indigo
            (Color32::from_rgb(204, 251, 241), Color32::from_rgb(15, 118, 110)), // Teal
            (Color32::from_rgb(254, 243, 199), Color32::from_rgb(146, 64, 14)), // Amber
            (Color32::from_rgb(255, 228, 230), Color32::from_rgb(159, 18, 57)), // Rose
            (Color32::from_rgb(224, 242, 254), Color32::from_rgb(3, 105, 161)), // Sky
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
            .unwrap_or_else(|| "General".to_string());
    }
    if let Some(existing) = categories.iter().find(|c| c.eq_ignore_ascii_case(trimmed)) {
        existing.clone()
    } else {
        trimmed.to_string()
    }
}

fn collect_ordered_categories(store: &WorkspaceStore) -> Vec<String> {
    let mut ordered: Vec<String> = Vec::new();
    for cat in &store.state.bookmark_categories {
        let trimmed = cat.trim();
        if !trimmed.is_empty() && !ordered.iter().any(|c| c.eq_ignore_ascii_case(trimmed)) {
            ordered.push(trimmed.to_string());
        }
    }
    for bm in &store.state.bookmarks {
        if store.state.articles.contains_key(&bm.journal_id) {
            let trimmed = bm.citation_category.trim();
            if !trimmed.is_empty() && !ordered.iter().any(|c| c.eq_ignore_ascii_case(trimmed)) {
                ordered.push(trimmed.to_string());
            }
        }
    }
    if ordered.is_empty() {
        ordered.push("General".to_string());
    }
    ordered
}

fn venue_display_name(article: &JournalArticle) -> String {
    let trimmed = article.journal_name.trim();
    if trimmed.is_empty() {
        "Unspecified Journal".to_string()
    } else {
        trimmed.to_string()
    }
}

fn journal_count_label(count: usize) -> String {
    if count == 1 {
        "1 journal".to_string()
    } else {
        format!("{count} journals")
    }
}

fn bookmark_matches_query(
    bm: &BookmarkRecord,
    article: &JournalArticle,
    categories: &[String],
    needle: &str,
) -> bool {
    if needle.is_empty() {
        return true;
    }
    let norm_cat = normalized_category(&bm.citation_category, categories);
    let hay = format!(
        "{} {} {} {} {} {} {}",
        article.title,
        article.authors.join(" "),
        article.journal_name,
        norm_cat,
        bm.tags.join(" "),
        bm.notes,
        bm.question_context.as_deref().unwrap_or("")
    )
    .to_lowercase();
    hay.contains(needle)
}

fn build_folder_preview(items: &[(BookmarkRecord, JournalArticle)]) -> String {
    if items.is_empty() {
        return "Empty folder — bookmark journals into this category".to_string();
    }
    let mut parts: Vec<String> = items
        .iter()
        .take(3)
        .map(|(_, art)| {
            let t = art.title.trim();
            if t.chars().count() > 64 {
                let short: String = t.chars().take(63).collect();
                format!("{short}…")
            } else {
                t.to_string()
            }
        })
        .collect();
    if items.len() > 3 {
        parts.push(format!("+{} more", items.len() - 3));
    }
    parts.join("  •  ")
}

fn copy_category_apa(
    cat_name: &str,
    items: &[(BookmarkRecord, JournalArticle)],
    actions: &mut Vec<BookmarkAction>,
) {
    let text = items
        .iter()
        .map(|(_, a)| format_apa_citation(a))
        .collect::<Vec<_>>()
        .join("\n\n");
    actions.push(BookmarkAction::CopyText {
        text,
        label: format!("all APA citations in '{cat_name}' ({})", items.len()),
    });
}

fn copy_category_bibtex(
    cat_name: &str,
    items: &[(BookmarkRecord, JournalArticle)],
    actions: &mut Vec<BookmarkAction>,
) {
    let text = items
        .iter()
        .map(|(_, a)| format_bibtex_citation(a))
        .collect::<Vec<_>>()
        .join("\n\n");
    actions.push(BookmarkAction::CopyText {
        text,
        label: format!("all BibTeX citations in '{cat_name}' ({})", items.len()),
    });
}

fn render_folder_card(
    ui: &mut egui::Ui,
    cat_name: &str,
    items: &[(BookmarkRecord, JournalArticle)],
    categories: &[String],
    state: &mut BookmarksViewState,
    palette: Palette,
    actions: &mut Vec<BookmarkAction>,
    mutations: &mut PendingMutations,
) {
    let count = items.len();
    let (cat_bg, cat_fg) = category_pill_colors(cat_name, categories, palette);
    let is_renaming = state
        .renaming_category
        .as_deref()
        .map(|r| r.eq_ignore_ascii_case(cat_name))
        .unwrap_or(false);

    let hover_mem_id = ui.make_persistent_id(format!("bm_folder_hover_{cat_name}"));
    let prev_hovered = ui
        .ctx()
        .data(|d| d.get_temp::<bool>(hover_mem_id).unwrap_or(false));

    let fill = if prev_hovered && !is_renaming {
        palette.bg_card_hover
    } else {
        palette.bg_card
    };
    let border_col = if is_renaming || prev_hovered {
        palette.accent
    } else {
        palette.border
    };

    let mut inner_action_clicked = false;
    let mut inner_action_hovered = false;

    let scope_resp = ui.scope_builder(
        egui::UiBuilder::new()
            .id_salt(format!("bm_folder_card_{cat_name}"))
            .sense(egui::Sense::click()),
        |ui| {
            egui::Frame::NONE
                .fill(fill)
                .stroke(Stroke::new(1.0_f32, border_col))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());

                    // Top row: Left (dot + category name + count pill) | Right (compact feature buttons)
                    if is_renaming {
                        ui.horizontal(|ui| {
                            let (dot_rect, _) = ui.allocate_exact_size(
                                egui::vec2(12.0, 12.0),
                                egui::Sense::hover(),
                            );
                            ui.painter().circle_filled(dot_rect.center(), 5.0, cat_fg);

                            let edit = ui.add_sized(
                                [260.0, 26.0],
                                egui::TextEdit::singleline(&mut state.rename_input)
                                    .hint_text("Category name..."),
                            );
                            if state.focus_rename_input {
                                edit.request_focus();
                                state.focus_rename_input = false;
                            }
                            let enter_pressed =
                                edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));

                            let can_save = !state.rename_input.trim().is_empty();
                            let save_resp = ui.add_enabled(
                                can_save,
                                egui::Button::new(
                                    RichText::new("Save")
                                        .size(12.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(palette.accent),
                            );
                            if (save_resp.clicked() || enter_pressed) && can_save {
                                mutations.commit_rename_category = Some((
                                    cat_name.to_string(),
                                    state.rename_input.trim().to_string(),
                                ));
                                inner_action_clicked = true;
                            }
                            let cancel_resp = ui.small_button("Cancel");
                            if cancel_resp.clicked() || esc_pressed {
                                mutations.cancel_rename = true;
                                inner_action_clicked = true;
                            }
                            inner_action_hovered |=
                                edit.hovered() || save_resp.hovered() || cancel_resp.hovered();

                            render_pill(ui, &journal_count_label(count), cat_bg, cat_fg);
                        });
                    } else {
                        egui::Sides::new().show(
                            ui,
                            |ui| {
                                ui.horizontal(|ui| {
                                    // Colored folder dot
                                    let (dot_rect, _) = ui.allocate_exact_size(
                                        egui::vec2(12.0, 12.0),
                                        egui::Sense::hover(),
                                    );
                                    ui.painter().circle_filled(dot_rect.center(), 5.0, cat_fg);

                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(cat_name)
                                                .size(15.5)
                                                .strong()
                                                .color(palette.text_primary),
                                        )
                                        .truncate(),
                                    );

                                    render_pill(ui, &journal_count_label(count), cat_bg, cat_fg);
                                });
                            },
                            |ui| {
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;

                                    let open_resp = ui.add(
                                        egui::Button::new(
                                            RichText::new("Open")
                                                .size(12.0)
                                                .strong()
                                                .color(palette.accent),
                                        )
                                        .fill(palette.accent_soft)
                                        .stroke(Stroke::new(1.0_f32, palette.accent_soft))
                                        .corner_radius(CornerRadius::same(6)),
                                    );
                                    if open_resp.clicked() {
                                        mutations.open_category = Some(cat_name.to_string());
                                        inner_action_clicked = true;
                                    }

                                    let apa_resp = ui
                                        .add_enabled(
                                            count > 0,
                                            egui::Button::new(
                                                RichText::new("Copy APA")
                                                    .size(11.5)
                                                    .color(palette.text_secondary),
                                            )
                                            .fill(palette.bg_subtle)
                                            .stroke(Stroke::new(1.0_f32, palette.border))
                                            .corner_radius(CornerRadius::same(6)),
                                        )
                                        .on_hover_text("Copy all APA citations in this category");
                                    if apa_resp.clicked() {
                                        copy_category_apa(cat_name, items, actions);
                                        inner_action_clicked = true;
                                    }

                                    let bib_resp = ui
                                        .add_enabled(
                                            count > 0,
                                            egui::Button::new(
                                                RichText::new("Copy BibTeX")
                                                    .size(11.5)
                                                    .color(palette.text_secondary),
                                            )
                                            .fill(palette.bg_subtle)
                                            .stroke(Stroke::new(1.0_f32, palette.border))
                                            .corner_radius(CornerRadius::same(6)),
                                        )
                                        .on_hover_text(
                                            "Copy all BibTeX citations in this category",
                                        );
                                    if bib_resp.clicked() {
                                        copy_category_bibtex(cat_name, items, actions);
                                        inner_action_clicked = true;
                                    }

                                    let rename_resp = ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Rename")
                                                    .size(11.5)
                                                    .color(palette.text_secondary),
                                            )
                                            .fill(Color32::TRANSPARENT)
                                            .stroke(Stroke::new(1.0_f32, palette.border))
                                            .corner_radius(CornerRadius::same(6)),
                                        )
                                        .on_hover_text("Rename this category");
                                    if rename_resp.clicked() {
                                        mutations.start_rename_category =
                                            Some(cat_name.to_string());
                                        inner_action_clicked = true;
                                    }

                                    let del_resp = ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("Delete")
                                                    .size(11.5)
                                                    .color(palette.danger),
                                            )
                                            .fill(Color32::TRANSPARENT)
                                            .stroke(Stroke::new(1.0_f32, Color32::TRANSPARENT))
                                            .corner_radius(CornerRadius::same(6)),
                                        )
                                        .on_hover_text(
                                            "Delete category (moves any bookmarks safely to default)",
                                        );
                                    if del_resp.clicked() {
                                        mutations.delete_category = Some(cat_name.to_string());
                                        inner_action_clicked = true;
                                    }

                                    inner_action_hovered |= open_resp.hovered()
                                        || apa_resp.hovered()
                                        || bib_resp.hovered()
                                        || rename_resp.hovered()
                                        || del_resp.hovered();
                                });
                            },
                        );
                    }

                    ui.add_space(5.0);

                    // Subtle 1-line preview of journal titles inside
                    let preview = build_folder_preview(items);
                    ui.horizontal(|ui| {
                        ui.add_space(20.0);
                        let preview_text = if count == 0 {
                            RichText::new(preview)
                                .size(12.0)
                                .italics()
                                .color(palette.text_muted)
                        } else {
                            RichText::new(preview)
                                .size(12.0)
                                .color(palette.text_muted)
                        };
                        ui.add(egui::Label::new(preview_text).truncate());
                    });
                });
        },
    );

    let card_resp = scope_resp.response;
    let is_hovered = card_resp.hovered() || inner_action_hovered;
    ui.ctx()
        .data_mut(|d| d.insert_temp(hover_mem_id, is_hovered));

    if !is_renaming {
        if card_resp.hovered() && !inner_action_hovered {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if card_resp.clicked() && !inner_action_clicked {
            mutations.open_category = Some(cat_name.to_string());
        }
    }

    card_resp.context_menu(|ui| {
        ui.set_min_width(195.0);
        ui.label(
            RichText::new(format!("{cat_name} ({count})"))
                .size(11.5)
                .strong()
                .color(palette.text_muted),
        );
        ui.separator();

        if ui.button("Open Category").clicked() {
            mutations.open_category = Some(cat_name.to_string());
            ui.close_menu();
        }

        if ui.button("Rename...").clicked() {
            mutations.start_rename_category = Some(cat_name.to_string());
            ui.close_menu();
        }

        if ui
            .add_enabled(count > 0, egui::Button::new("Copy All APA Citations"))
            .clicked()
        {
            copy_category_apa(cat_name, items, actions);
            ui.close_menu();
        }

        if ui
            .add_enabled(count > 0, egui::Button::new("Copy All BibTeX"))
            .clicked()
        {
            copy_category_bibtex(cat_name, items, actions);
            ui.close_menu();
        }

        ui.separator();

        if ui
            .button(
                RichText::new("Delete Category")
                    .strong()
                    .color(palette.danger),
            )
            .clicked()
        {
            mutations.delete_category = Some(cat_name.to_string());
            ui.close_menu();
        }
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

            // Bold clickable Title & APA citation preview
            let title_resp = ui
                .add(
                    egui::Label::new(
                        RichText::new(&article.title)
                            .size(15.0)
                            .strong()
                            .color(palette.text_primary),
                    )
                    .sense(egui::Sense::click()),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Click to read full paper");
            if title_resp.clicked() {
                actions.push(BookmarkAction::OpenInReader(article.clone()));
            }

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
                                .hint_text(
                                    "Why you want to cite this journal, section/page notes, key quotes...",
                                ),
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

fn render_opened_category_view(
    ui: &mut egui::Ui,
    cat_name: &str,
    all_bookmarks: &[(BookmarkRecord, JournalArticle)],
    categories: &[String],
    state: &mut BookmarksViewState,
    palette: Palette,
    actions: &mut Vec<BookmarkAction>,
    mutations: &mut PendingMutations,
) {
    let (cat_bg, cat_fg) = category_pill_colors(cat_name, categories, palette);
    let folder_items: Vec<(BookmarkRecord, JournalArticle)> = all_bookmarks
        .iter()
        .filter(|(bm, _)| {
            normalized_category(&bm.citation_category, categories).eq_ignore_ascii_case(cat_name)
        })
        .cloned()
        .collect();
    let count = folder_items.len();

    let is_renaming = state
        .renaming_category
        .as_deref()
        .map(|r| r.eq_ignore_ascii_case(cat_name))
        .unwrap_or(false);

    // Top Header Bar: <- Back | Dot + Category Name + Count | Copy All APA / Copy All BibTeX / Rename / Delete Category
    let mut header_commit_rename: Option<(String, String)> = None;
    let mut header_cancel_rename = false;

    egui::Sides::new().show(
        ui,
        |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("← Back")
                                .size(13.0)
                                .strong()
                                .color(palette.text_primary),
                        )
                        .fill(palette.bg_subtle)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(CornerRadius::same(7)),
                    )
                    .clicked()
                {
                    state.opened_category = None;
                    state.folder_filter_text.clear();
                    state.renaming_category = None;
                }

                ui.add_space(4.0);

                let (dot_rect, _) =
                    ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                ui.painter().circle_filled(dot_rect.center(), 5.0, cat_fg);

                if is_renaming {
                    let edit = ui.add_sized(
                        [220.0, 28.0],
                        egui::TextEdit::singleline(&mut state.rename_input)
                            .hint_text("Category name..."),
                    );
                    if state.focus_rename_input {
                        edit.request_focus();
                        state.focus_rename_input = false;
                    }
                    let enter_pressed =
                        edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    let can_save = !state.rename_input.trim().is_empty();

                    if (ui
                        .add_enabled(
                            can_save,
                            egui::Button::new(
                                RichText::new("Save")
                                    .size(12.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            )
                            .fill(palette.accent),
                        )
                        .clicked()
                        || enter_pressed)
                        && can_save
                    {
                        header_commit_rename = Some((
                            cat_name.to_string(),
                            state.rename_input.trim().to_string(),
                        ));
                    }
                    if ui.small_button("Cancel").clicked() || esc_pressed {
                        header_cancel_rename = true;
                    }
                } else {
                    ui.add(
                        egui::Label::new(
                            RichText::new(cat_name)
                                .size(17.5)
                                .strong()
                                .color(palette.text_primary),
                        )
                        .truncate(),
                    );
                }

                render_pill(ui, &journal_count_label(count), cat_bg, cat_fg);
            });
        },
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                if ui
                    .add_enabled(
                        count > 0,
                        egui::Button::new(
                            RichText::new("Copy All APA")
                                .size(12.0)
                                .color(palette.text_primary),
                        )
                        .fill(palette.bg_subtle)
                        .stroke(Stroke::new(1.0_f32, palette.border)),
                    )
                    .clicked()
                {
                    copy_category_apa(cat_name, &folder_items, actions);
                }

                if ui
                    .add_enabled(
                        count > 0,
                        egui::Button::new(
                            RichText::new("Copy All BibTeX")
                                .size(12.0)
                                .color(palette.text_primary),
                        )
                        .fill(palette.bg_subtle)
                        .stroke(Stroke::new(1.0_f32, palette.border)),
                    )
                    .clicked()
                {
                    copy_category_bibtex(cat_name, &folder_items, actions);
                }

                if !is_renaming
                    && ui
                        .add(
                            egui::Button::new(
                                RichText::new("Rename")
                                    .size(12.0)
                                    .color(palette.text_secondary),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::new(1.0_f32, palette.border)),
                        )
                        .clicked()
                {
                    mutations.start_rename_category = Some(cat_name.to_string());
                }

                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("Delete Category")
                                .size(12.0)
                                .color(palette.danger),
                        )
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::new(1.0_f32, palette.danger)),
                    )
                    .on_hover_text("Deletes this category and moves any bookmarks safely to default")
                    .clicked()
                {
                    mutations.delete_category = Some(cat_name.to_string());
                }
            });
        },
    );

    if let Some(pair) = header_commit_rename {
        mutations.commit_rename_category = Some(pair);
    }
    if header_cancel_rename {
        mutations.cancel_rename = true;
    }

    ui.add_space(8.0);

    // Clean search bar inside the category folder
    ui.horizontal(|ui| {
        let has_query = !state.folder_filter_text.trim().is_empty();
        let search_w = (ui.available_width() - if has_query { 72.0 } else { 0.0 }).max(180.0);
        ui.add_sized(
            [search_w, 30.0],
            egui::TextEdit::singleline(&mut state.folder_filter_text)
                .hint_text("Filter journals in this category..."),
        );
        if has_query && ui.button("Clear").clicked() {
            state.folder_filter_text.clear();
        }
    });

    ui.add_space(6.0);
    ui.separator();
    ui.add_space(8.0);

    if folder_items.is_empty() {
        egui::Frame::NONE
            .fill(palette.bg_card)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(24))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("No bookmarked journals in '{cat_name}' yet."))
                        .size(15.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Search for a research question and bookmark journals into this category, or move an existing bookmark here using its 'Move:' dropdown.",
                    )
                    .size(12.5)
                    .color(palette.text_muted),
                );
                ui.add_space(10.0);
                if ui.button("← Back to Categories").clicked() {
                    state.opened_category = None;
                    state.folder_filter_text.clear();
                }
            });
        return;
    }

    let needle = state.folder_filter_text.trim().to_lowercase();
    let filtered: Vec<(BookmarkRecord, JournalArticle)> = folder_items
        .into_iter()
        .filter(|(bm, art)| bookmark_matches_query(bm, art, categories, &needle))
        .collect();

    if filtered.is_empty() {
        egui::Frame::NONE
            .fill(palette.bg_card)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(20))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "No journals in '{cat_name}' match '{}'.",
                        state.folder_filter_text.trim()
                    ))
                    .size(14.0)
                    .strong()
                    .color(palette.text_primary),
                );
                ui.add_space(6.0);
                if ui.button("Clear Filter").clicked() {
                    state.folder_filter_text.clear();
                }
            });
        return;
    }

    egui::ScrollArea::vertical()
        .id_salt(format!("bm_folder_contents_{cat_name}"))
        .show(ui, |ui| {
            for (bm, article) in &filtered {
                render_bookmark_card(
                    ui,
                    bm,
                    article,
                    categories,
                    state,
                    palette,
                    actions,
                    mutations,
                    "folder",
                );
                ui.add_space(8.0);
            }
        });
}

fn render_all_bookmarks_view(
    ui: &mut egui::Ui,
    all_bookmarks: &[(BookmarkRecord, JournalArticle)],
    categories: &[String],
    state: &mut BookmarksViewState,
    palette: Palette,
    actions: &mut Vec<BookmarkAction>,
    mutations: &mut PendingMutations,
) {
    let count = all_bookmarks.len();

    egui::Sides::new().show(
        ui,
        |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add(
                        egui::Button::new(
                            RichText::new("← Back")
                                .size(13.0)
                                .strong()
                                .color(palette.text_primary),
                        )
                        .fill(palette.bg_subtle)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(CornerRadius::same(7)),
                    )
                    .clicked()
                {
                    state.viewing_all_bookmarks = false;
                    state.folder_filter_text.clear();
                }

                ui.add_space(4.0);

                let (dot_rect, _) =
                    ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(dot_rect.center(), 5.0, palette.accent);

                ui.label(
                    RichText::new("All Bookmarks")
                        .size(17.5)
                        .strong()
                        .color(palette.text_primary),
                );

                render_pill(
                    ui,
                    &journal_count_label(count),
                    palette.accent_soft,
                    palette.accent,
                );
            });
        },
        |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                if ui
                    .add_enabled(
                        count > 0,
                        egui::Button::new(
                            RichText::new("Copy All APA")
                                .size(12.0)
                                .color(palette.text_primary),
                        )
                        .fill(palette.bg_subtle)
                        .stroke(Stroke::new(1.0_f32, palette.border)),
                    )
                    .clicked()
                {
                    copy_category_apa("All Bookmarks", all_bookmarks, actions);
                }

                if ui
                    .add_enabled(
                        count > 0,
                        egui::Button::new(
                            RichText::new("Copy All BibTeX")
                                .size(12.0)
                                .color(palette.text_primary),
                        )
                        .fill(palette.bg_subtle)
                        .stroke(Stroke::new(1.0_f32, palette.border)),
                    )
                    .clicked()
                {
                    copy_category_bibtex("All Bookmarks", all_bookmarks, actions);
                }
            });
        },
    );

    ui.add_space(8.0);

    ui.horizontal(|ui| {
        let has_query = !state.folder_filter_text.trim().is_empty();
        let search_w = (ui.available_width() - if has_query { 72.0 } else { 0.0 }).max(180.0);
        ui.add_sized(
            [search_w, 30.0],
            egui::TextEdit::singleline(&mut state.folder_filter_text)
                .hint_text("Filter all bookmarked journals..."),
        );
        if has_query && ui.button("Clear").clicked() {
            state.folder_filter_text.clear();
        }
    });

    ui.add_space(6.0);
    ui.separator();
    ui.add_space(8.0);

    if all_bookmarks.is_empty() {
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
                    RichText::new(
                        "Search for a research question and bookmark any journal you plan to cite.",
                    )
                    .color(palette.text_muted),
                );
            });
        return;
    }

    let needle = state.folder_filter_text.trim().to_lowercase();
    let filtered: Vec<(BookmarkRecord, JournalArticle)> = all_bookmarks
        .iter()
        .filter(|(bm, art)| bookmark_matches_query(bm, art, categories, &needle))
        .cloned()
        .collect();

    if filtered.is_empty() {
        egui::Frame::NONE
            .fill(palette.bg_card)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(20))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "No bookmarked journals match '{}'.",
                        state.folder_filter_text.trim()
                    ))
                    .size(14.0)
                    .strong()
                    .color(palette.text_primary),
                );
                ui.add_space(6.0);
                if ui.button("Clear Filter").clicked() {
                    state.folder_filter_text.clear();
                }
            });
        return;
    }

    egui::ScrollArea::vertical()
        .id_salt("bm_all_bookmarks_scroll")
        .show(ui, |ui| {
            for (bm, article) in &filtered {
                render_bookmark_card(
                    ui,
                    bm,
                    article,
                    categories,
                    state,
                    palette,
                    actions,
                    mutations,
                    "all",
                );
                ui.add_space(8.0);
            }
        });
}

pub fn render_bookmarks_view(
    ui: &mut egui::Ui,
    store: &mut WorkspaceStore,
    state: &mut BookmarksViewState,
    palette: Palette,
) -> Vec<BookmarkAction> {
    let mut actions = Vec::new();
    let mut mutations = PendingMutations::default();

    let categories = collect_ordered_categories(store);

    // Ensure opened_category still exists (or return cleanly to folder list)
    if let Some(opened) = state.opened_category.clone() {
        if let Some(canonical) = categories
            .iter()
            .find(|c| c.eq_ignore_ascii_case(&opened))
            .cloned()
        {
            if canonical != opened {
                state.opened_category = Some(canonical);
            }
        } else {
            state.opened_category = None;
        }
    }

    let valid_bookmarks: Vec<(BookmarkRecord, JournalArticle)> = store
        .state
        .bookmarks
        .iter()
        .filter_map(|bm| {
            let art = store.state.articles.get(&bm.journal_id)?.clone();
            Some((bm.clone(), art))
        })
        .collect();

    // ─── Route: Inside a Category Folder / All Bookmarks / Folder List ───
    if let Some(opened_cat) = state.opened_category.clone() {
        render_opened_category_view(
            ui,
            &opened_cat,
            &valid_bookmarks,
            &categories,
            state,
            palette,
            &mut actions,
            &mut mutations,
        );
    } else if state.viewing_all_bookmarks {
        render_all_bookmarks_view(
            ui,
            &valid_bookmarks,
            &categories,
            state,
            palette,
            &mut actions,
            &mut mutations,
        );
    } else {
        // ─── Main Folder List View ───────────────────────────────────────
        let total_bookmarks = valid_bookmarks.len();
        let mut category_to_add: Option<String> = None;

        // Clean Wireframe Top Bar:
        // Left: Search input ("Search categories or journals...")
        // Right: "All Bookmarks (N)" + prominent "+ Add Category" accent filled button
        ui.horizontal(|ui| {
            let all_label = format!("All Bookmarks ({total_bookmarks})");
            let has_search = !state.filter_text.trim().is_empty();
            let right_reserve = 285.0 + if has_search { 34.0 } else { 0.0 };
            let input_w = (ui.available_width() - right_reserve).max(160.0);

            ui.add_sized(
                [input_w, 34.0],
                egui::TextEdit::singleline(&mut state.filter_text)
                    .hint_text("Search categories or journals..."),
            );

            if has_search
                && ui
                    .add_sized(
                        [28.0, 34.0],
                        egui::Button::new(RichText::new("×").size(15.0).color(palette.text_muted))
                            .fill(palette.bg_subtle)
                            .stroke(Stroke::new(1.0_f32, palette.border)),
                    )
                    .on_hover_text("Clear search")
                    .clicked()
            {
                state.filter_text.clear();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let add_btn = egui::Button::new(
                    RichText::new("+ Add Category")
                        .size(13.0)
                        .strong()
                        .color(Color32::WHITE),
                )
                .fill(palette.accent)
                .min_size(egui::vec2(132.0, 34.0))
                .corner_radius(CornerRadius::same(7));

                if ui.add(add_btn).clicked() {
                    state.show_add_category = !state.show_add_category;
                    if state.show_add_category {
                        state.focus_new_category_input = true;
                        state.renaming_category = None;
                    }
                }

                let all_btn = egui::Button::new(
                    RichText::new(all_label)
                        .size(12.5)
                        .strong()
                        .color(palette.text_primary),
                )
                .fill(palette.bg_subtle)
                .stroke(Stroke::new(1.0_f32, palette.border))
                .min_size(egui::vec2(132.0, 34.0))
                .corner_radius(CornerRadius::same(7));

                if ui.add(all_btn).clicked() {
                    state.viewing_all_bookmarks = true;
                    state.opened_category = None;
                    state.folder_filter_text.clear();
                }
            });
        });

        // Clean Inline "+ Add Category" Creation Bar
        if state.show_add_category {
            ui.add_space(8.0);
            egui::Frame::NONE
                .fill(palette.bg_card)
                .stroke(Stroke::new(1.2_f32, palette.accent))
                .corner_radius(CornerRadius::same(9))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("New Category:")
                                .size(13.0)
                                .strong()
                                .color(palette.text_primary),
                        );

                        let input_w = (ui.available_width() - 170.0).max(180.0);
                        let edit = ui.add_sized(
                            [input_w, 30.0],
                            egui::TextEdit::singleline(&mut state.new_category_input)
                                .hint_text("e.g., Tugas Praktikum PPC, Bab 2 Teori..."),
                        );

                        if state.focus_new_category_input {
                            edit.request_focus();
                            state.focus_new_category_input = false;
                        }

                        let enter_pressed =
                            edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let esc_pressed = ui.input(|i| i.key_pressed(egui::Key::Escape));
                        let can_create = !state.new_category_input.trim().is_empty();

                        let create_clicked = ui
                            .add_enabled(
                                can_create,
                                egui::Button::new(
                                    RichText::new("Create")
                                        .size(12.5)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(palette.accent)
                                .min_size(egui::vec2(72.0, 30.0)),
                            )
                            .clicked();

                        if (create_clicked || enter_pressed) && can_create {
                            category_to_add = Some(state.new_category_input.trim().to_string());
                        }

                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Cancel")
                                        .size(12.5)
                                        .color(palette.text_secondary),
                                )
                                .min_size(egui::vec2(66.0, 30.0)),
                            )
                            .clicked()
                            || esc_pressed
                        {
                            state.show_add_category = false;
                            state.new_category_input.clear();
                        }
                    });
                });
        }

        if let Some(new_cat) = category_to_add {
            let already_exists = store
                .state
                .bookmark_categories
                .iter()
                .any(|c| c.eq_ignore_ascii_case(&new_cat));
            store.add_bookmark_category(&new_cat);
            state.new_category_input.clear();
            state.show_add_category = false;
            if already_exists {
                actions.push(BookmarkAction::Toast(format!(
                    "Category '{new_cat}' already exists."
                )));
            } else {
                actions.push(BookmarkAction::Toast(format!(
                    "Created category folder '{new_cat}'."
                )));
            }
        }

        ui.add_space(8.0);
        ui.separator();
        ui.add_space(10.0);

        let updated_categories = collect_ordered_categories(store);
        let needle = state.filter_text.trim().to_lowercase();

        let matching_categories: Vec<String> = updated_categories
            .iter()
            .filter(|cat| needle.is_empty() || cat.to_lowercase().contains(&needle))
            .cloned()
            .collect();

        let matching_bookmarks: Vec<(BookmarkRecord, JournalArticle)> = if needle.is_empty() {
            Vec::new()
        } else {
            valid_bookmarks
                .iter()
                .filter(|(bm, art)| bookmark_matches_query(bm, art, &updated_categories, &needle))
                .cloned()
                .collect()
        };

        egui::ScrollArea::vertical()
            .id_salt("bookmarks_folder_list_scroll")
            .show(ui, |ui| {
                if !needle.is_empty()
                    && matching_categories.is_empty()
                    && matching_bookmarks.is_empty()
                {
                    egui::Frame::NONE
                        .fill(palette.bg_card)
                        .stroke(Stroke::new(1.0_f32, palette.border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(22))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(format!(
                                    "No categories or bookmarked journals match '{}'.",
                                    state.filter_text.trim()
                                ))
                                .size(14.5)
                                .strong()
                                .color(palette.text_primary),
                            );
                            ui.add_space(6.0);
                            if ui.button("Clear Search").clicked() {
                                state.filter_text.clear();
                            }
                        });
                    return;
                }

                if !needle.is_empty() && !matching_categories.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "MATCHING CATEGORIES ({})",
                            matching_categories.len()
                        ))
                        .size(11.0)
                        .strong()
                        .color(palette.text_muted),
                    );
                    ui.add_space(6.0);
                }

                // Stacked Category Folder Cards
                for cat_name in &matching_categories {
                    let items: Vec<(BookmarkRecord, JournalArticle)> = valid_bookmarks
                        .iter()
                        .filter(|(bm, _)| {
                            normalized_category(&bm.citation_category, &updated_categories)
                                .eq_ignore_ascii_case(cat_name)
                        })
                        .cloned()
                        .collect();

                    render_folder_card(
                        ui,
                        cat_name,
                        &items,
                        &updated_categories,
                        state,
                        palette,
                        &mut actions,
                        &mut mutations,
                    );
                    ui.add_space(8.0);
                }

                // Matching individual bookmarks across all folders when searching
                if !needle.is_empty() && !matching_bookmarks.is_empty() {
                    if !matching_categories.is_empty() {
                        ui.add_space(6.0);
                    }
                    ui.label(
                        RichText::new(format!(
                            "MATCHING BOOKMARKED JOURNALS ({})",
                            matching_bookmarks.len()
                        ))
                        .size(11.0)
                        .strong()
                        .color(palette.text_muted),
                    );
                    ui.add_space(6.0);

                    for (bm, article) in &matching_bookmarks {
                        render_bookmark_card(
                            ui,
                            bm,
                            article,
                            &updated_categories,
                            state,
                            palette,
                            &mut actions,
                            &mut mutations,
                            "search",
                        );
                        ui.add_space(8.0);
                    }
                }
            });
    }

    // ─── Apply Deferred Mutations ────────────────────────────────────────
    if let Some(cat_to_open) = mutations.open_category {
        state.opened_category = Some(cat_to_open);
        state.viewing_all_bookmarks = false;
        state.folder_filter_text.clear();
        state.renaming_category = None;
    }

    if let Some(cat_to_rename) = mutations.start_rename_category {
        state.renaming_category = Some(cat_to_rename.clone());
        state.rename_input = cat_to_rename;
        state.focus_rename_input = true;
    }

    if mutations.cancel_rename {
        state.renaming_category = None;
        state.rename_input.clear();
    }

    if let Some((old_name, new_name)) = mutations.commit_rename_category {
        let trimmed = new_name.trim().to_string();
        if !trimmed.is_empty() && !old_name.eq_ignore_ascii_case(&trimmed) {
            store.rename_bookmark_category(&old_name, &trimmed);
            if state
                .opened_category
                .as_deref()
                .map(|c| c.eq_ignore_ascii_case(&old_name))
                .unwrap_or(false)
            {
                state.opened_category = Some(trimmed.clone());
            }
            actions.push(BookmarkAction::Toast(format!(
                "Renamed category '{old_name}' to '{trimmed}'."
            )));
        }
        state.renaming_category = None;
        state.rename_input.clear();
    }

    if let Some(del_cat) = mutations.delete_category {
        let cats_now = collect_ordered_categories(store);
        if cats_now.len() <= 1 && del_cat.eq_ignore_ascii_case("General") {
            actions.push(BookmarkAction::Toast(
                "Cannot delete 'General' while it is the only category.".to_string(),
            ));
        } else {
            let moved_count = store
                .state
                .bookmarks
                .iter()
                .filter(|bm| {
                    store.state.articles.contains_key(&bm.journal_id)
                        && normalized_category(&bm.citation_category, &cats_now)
                            .eq_ignore_ascii_case(&del_cat)
                })
                .count();
            let fallback = store
                .state
                .bookmark_categories
                .iter()
                .find(|c| !c.eq_ignore_ascii_case(&del_cat))
                .cloned()
                .unwrap_or_else(|| "General".to_string());

            store.delete_bookmark_category(&del_cat);

            if state
                .opened_category
                .as_deref()
                .map(|c| c.eq_ignore_ascii_case(&del_cat))
                .unwrap_or(false)
            {
                state.opened_category = None;
                state.folder_filter_text.clear();
            }
            if state
                .renaming_category
                .as_deref()
                .map(|c| c.eq_ignore_ascii_case(&del_cat))
                .unwrap_or(false)
            {
                state.renaming_category = None;
            }

            if moved_count > 0 {
                actions.push(BookmarkAction::Toast(format!(
                    "Deleted category '{del_cat}'. Moved {moved_count} bookmark(s) to '{fallback}'."
                )));
            } else {
                actions.push(BookmarkAction::Toast(format!(
                    "Deleted category '{del_cat}'."
                )));
            }
        }
    }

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
