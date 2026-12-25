use crate::models::{HighlightCategory, HighlightColor, JournalArticle, UserHighlight};
use crate::storage::WorkspaceStore;
use crate::ui::theme::{parse_hex_color, render_pill, Palette};
use egui::{Color32, CornerRadius, Margin, RichText, Stroke};
use std::collections::HashMap;

pub const UNCATEGORIZED_ID: &str = "__uncategorized__";

const CATEGORY_COLORS: &[(&str, &str)] = &[
    ("Amber", "#D97706"),
    ("Indigo", "#4F46E5"),
    ("Teal", "#0D9488"),
    ("Rose", "#E11D48"),
    ("Emerald", "#059669"),
    ("Sky", "#0284C7"),
    ("Violet", "#7C3AED"),
];

#[derive(Debug, Clone)]
pub struct HighlightsViewState {
    pub filter_text: String,
    pub filter_color: Option<HighlightColor>,
    /// `None` = All categories, `Some("__uncategorized__")` = Uncategorized, `Some(id)` = specific `HighlightCategory`.
    pub selected_category_id: Option<String>,
    pub selected_question_filter: Option<String>,
    pub show_new_category_form: bool,
    pub new_cat_name: String,
    pub new_cat_desc: String,
    pub new_cat_color: String,
    pub new_cat_questions: String,
    pub add_question_input: String,
}

impl Default for HighlightsViewState {
    fn default() -> Self {
        Self {
            filter_text: String::new(),
            filter_color: None,
            selected_category_id: None,
            selected_question_filter: None,
            show_new_category_form: false,
            new_cat_name: String::new(),
            new_cat_desc: String::new(),
            new_cat_color: "#D97706".to_string(),
            new_cat_questions: String::new(),
            add_question_input: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum HighlightAction {
    OpenInReader(JournalArticle),
    SearchQuestion(String),
    Toast(String),
}

enum PendingCardAction {
    Delete(String),
    UpdateAssignment {
        highlight_id: String,
        category_id: Option<String>,
        question_context: Option<String>,
        toast: String,
    },
    FilterByQuestion(String),
    SelectCategory(String),
}

pub fn render_highlights_view(
    ui: &mut egui::Ui,
    store: &mut WorkspaceStore,
    state: &mut HighlightsViewState,
    palette: Palette,
) -> Vec<HighlightAction> {
    let mut actions: Vec<HighlightAction> = Vec::new();

    // Ensure selected_category_id still points to a valid category if set
    if let Some(sel_id) = state.selected_category_id.as_deref() {
        if sel_id != UNCATEGORIZED_ID
            && !store
                .state
                .highlight_categories
                .iter()
                .any(|c| c.id == sel_id)
        {
            state.selected_category_id = None;
            state.selected_question_filter = None;
        }
    }

    let avail_w = ui.available_width();
    let avail_h = ui.available_height();
    let left_w = 290.0_f32.min((avail_w * 0.34).max(240.0));
    let right_w = (avail_w - left_w - 14.0).max(320.0);

    ui.horizontal_top(|ui| {
        // Left Panel: Study Categories & Multi-Question Manager
        ui.allocate_ui_with_layout(
            egui::vec2(left_w, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                render_categories_panel(ui, store, state, palette, &mut actions);
            },
        );

        ui.add_space(10.0);

        // Right Panel: Filtered & Grouped Highlights Workspace
        ui.allocate_ui_with_layout(
            egui::vec2(right_w, avail_h),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                render_highlights_workspace(ui, store, state, palette, &mut actions);
            },
        );
    });

    actions
}

fn render_categories_panel(
    ui: &mut egui::Ui,
    store: &mut WorkspaceStore,
    state: &mut HighlightsViewState,
    palette: Palette,
    actions: &mut Vec<HighlightAction>,
) {
    let categories = store.state.highlight_categories.clone();
    let total_highlights = store.state.highlights.len();
    let valid_cat_ids: Vec<&str> = categories.iter().map(|c| c.id.as_str()).collect();
    let uncategorized_count = store
        .state
        .highlights
        .iter()
        .filter(|h| match h.category_id.as_deref() {
            None => true,
            Some(cid) => !valid_cat_ids.contains(&cid),
        })
        .count();

    let mut category_counts: HashMap<String, usize> = HashMap::new();
    for h in &store.state.highlights {
        if let Some(cid) = &h.category_id {
            *category_counts.entry(cid.clone()).or_insert(0) += 1;
        }
    }

    let mut delete_category_id: Option<(String, String)> = None;
    let mut add_question_for: Option<(String, String)> = None;
    let mut remove_question_for: Option<(String, String)> = None;

    egui::Frame::NONE
        .fill(palette.bg_card)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            // Header
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Study Categories")
                        .size(15.0)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let toggle_lbl = if state.show_new_category_form {
                        "Close"
                    } else {
                        "+ New"
                    };
                    if ui.small_button(toggle_lbl).clicked() {
                        state.show_new_category_form = !state.show_new_category_form;
                    }
                });
            });
            ui.label(
                RichText::new("Group highlights by study & research multiple questions per topic.")
                    .size(11.0)
                    .color(palette.text_muted),
            );
            ui.add_space(8.0);

            egui::ScrollArea::vertical()
                .id_salt("highlights_categories_scroll")
                .show(ui, |ui| {
                    // Inline "New Study Category" form
                    if state.show_new_category_form {
                        render_new_category_form(ui, store, state, palette, actions);
                        ui.add_space(10.0);
                    }

                    // Built-in filters: All Highlights & Uncategorized
                    let all_active = state.selected_category_id.is_none();
                    if render_category_nav_row(
                        ui,
                        palette,
                        None,
                        "All Highlights",
                        &format!("{total_highlights}"),
                        all_active,
                    )
                    .clicked()
                    {
                        state.selected_category_id = None;
                        state.selected_question_filter = None;
                    }

                    let uncat_active =
                        state.selected_category_id.as_deref() == Some(UNCATEGORIZED_ID);
                    if render_category_nav_row(
                        ui,
                        palette,
                        Some(palette.text_muted),
                        "Uncategorized",
                        &format!("{uncategorized_count}"),
                        uncat_active,
                    )
                    .clicked()
                    {
                        state.selected_category_id = Some(UNCATEGORIZED_ID.to_string());
                        state.selected_question_filter = None;
                    }

                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(6.0);

                    if categories.is_empty() {
                        ui.label(
                            RichText::new("No study categories yet. Click '+ New' to create one.")
                                .size(11.5)
                                .color(palette.text_muted),
                        );
                    } else {
                        for cat in &categories {
                            let is_active =
                                state.selected_category_id.as_deref() == Some(cat.id.as_str());
                            let hl_count = category_counts.get(&cat.id).copied().unwrap_or(0);
                            let q_count = cat.questions.len();
                            let dot_color = parse_hex_color(&cat.color_hex);

                            let fill = if is_active {
                                palette.accent_soft
                            } else {
                                Color32::TRANSPARENT
                            };
                            let stroke = if is_active {
                                Stroke::new(1.0_f32, palette.accent)
                            } else {
                                Stroke::NONE
                            };

                            let frame_resp = egui::Frame::NONE
                                .fill(fill)
                                .stroke(stroke)
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (rect, _) = ui.allocate_exact_size(
                                            egui::vec2(10.0, 10.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(rect.center(), 4.5, dot_color);

                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(&cat.name)
                                                    .size(13.0)
                                                    .strong()
                                                    .color(if is_active {
                                                        palette.accent
                                                    } else {
                                                        palette.text_primary
                                                    }),
                                            );
                                            ui.label(
                                                RichText::new(format!(
                                                    "{hl_count} highlight{} • {q_count} question{}",
                                                    if hl_count == 1 { "" } else { "s" },
                                                    if q_count == 1 { "" } else { "s" }
                                                ))
                                                .size(10.5)
                                                .color(palette.text_muted),
                                            );
                                        });

                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if ui
                                                    .small_button(
                                                        RichText::new("x")
                                                            .size(11.0)
                                                            .color(palette.text_muted),
                                                    )
                                                    .on_hover_text(
                                                        "Delete category (highlights become uncategorized)",
                                                    )
                                                    .clicked()
                                                {
                                                    delete_category_id =
                                                        Some((cat.id.clone(), cat.name.clone()));
                                                }
                                            },
                                        );
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());

                            frame_resp.context_menu(|ui| {
                                if ui.button("Delete Study Category").clicked() {
                                    delete_category_id = Some((cat.id.clone(), cat.name.clone()));
                                    ui.close_menu();
                                }
                            });

                            if frame_resp.clicked() && delete_category_id.is_none() {
                                if !is_active {
                                    state.selected_question_filter = None;
                                }
                                state.selected_category_id = Some(cat.id.clone());
                            }
                            ui.add_space(3.0);
                        }
                    }

                    // Dedicated "Research Questions in this Study" box for the selected HighlightCategory
                    if let Some(selected_cat) = state.selected_category_id.as_deref().and_then(|id| {
                        if id == UNCATEGORIZED_ID {
                            None
                        } else {
                            categories.iter().find(|c| c.id == id)
                        }
                    }) {
                        ui.add_space(10.0);
                        render_study_questions_box(
                            ui,
                            store,
                            state,
                            palette,
                            selected_cat,
                            actions,
                            &mut add_question_for,
                            &mut remove_question_for,
                        );
                    }
                });
        });

    if let Some((cat_id, q)) = add_question_for {
        store.add_question_to_highlight_category(&cat_id, &q);
        state.add_question_input.clear();
        actions.push(HighlightAction::Toast(format!(
            "Added research question to study: \"{q}\""
        )));
    }

    if let Some((cat_id, q)) = remove_question_for {
        store.remove_question_from_highlight_category(&cat_id, &q);
        if state
            .selected_question_filter
            .as_deref()
            .map(|active| active.eq_ignore_ascii_case(&q))
            .unwrap_or(false)
        {
            state.selected_question_filter = None;
        }
        actions.push(HighlightAction::Toast(
            "Removed question from study category.".to_string(),
        ));
    }

    if let Some((cat_id, cat_name)) = delete_category_id {
        store.delete_highlight_category(&cat_id);
        if state.selected_category_id.as_deref() == Some(cat_id.as_str()) {
            state.selected_category_id = None;
            state.selected_question_filter = None;
        }
        actions.push(HighlightAction::Toast(format!(
            "Deleted study category '{cat_name}'. Its highlights are now uncategorized."
        )));
    }
}

fn render_new_category_form(
    ui: &mut egui::Ui,
    store: &mut WorkspaceStore,
    state: &mut HighlightsViewState,
    palette: Palette,
    actions: &mut Vec<HighlightAction>,
) {
    egui::Frame::NONE
        .fill(palette.bg_subtle)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.label(
                RichText::new("New Highlight Study Category")
                    .size(12.5)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.add_space(4.0);

            ui.label(RichText::new("Study Name").size(11.0).color(palette.text_muted));
            ui.add_sized(
                [ui.available_width(), 26.0],
                egui::TextEdit::singleline(&mut state.new_cat_name)
                    .hint_text("e.g., Intermittent Fasting Study"),
            );
            ui.add_space(4.0);

            ui.label(
                RichText::new("Description (optional)")
                    .size(11.0)
                    .color(palette.text_muted),
            );
            ui.add_sized(
                [ui.available_width(), 44.0],
                egui::TextEdit::multiline(&mut state.new_cat_desc)
                    .desired_rows(2)
                    .hint_text("Goal or scope of this study..."),
            );
            ui.add_space(4.0);

            ui.label(RichText::new("Color").size(11.0).color(palette.text_muted));
            ui.horizontal_wrapped(|ui| {
                for (name, hex) in CATEGORY_COLORS {
                    let col = parse_hex_color(hex);
                    let selected = state.new_cat_color == *hex;
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(*name).size(10.5).color(Color32::WHITE),
                            )
                            .fill(col)
                            .stroke(Stroke::new(
                                if selected { 2.0_f32 } else { 0.0_f32 },
                                palette.text_primary,
                            )),
                        )
                        .clicked()
                    {
                        state.new_cat_color = (*hex).to_string();
                    }
                }
            });
            ui.add_space(4.0);

            ui.label(
                RichText::new("Initial Research Questions (one per line)")
                    .size(11.0)
                    .color(palette.text_muted),
            );
            ui.add_sized(
                [ui.available_width(), 64.0],
                egui::TextEdit::multiline(&mut state.new_cat_questions)
                    .desired_rows(3)
                    .hint_text("What are the primary outcomes?\nWhat are the key limitations?"),
            );
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !state.new_cat_name.trim().is_empty(),
                        egui::Button::new(
                            RichText::new("Create Study")
                                .size(12.0)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(palette.accent),
                    )
                    .clicked()
                {
                    let initial_qs: Vec<String> = state
                        .new_cat_questions
                        .lines()
                        .map(|l| l.trim().to_string())
                        .filter(|l| !l.is_empty())
                        .collect();
                    let created = store.create_highlight_category(
                        state.new_cat_name.clone(),
                        state.new_cat_desc.clone(),
                        state.new_cat_color.clone(),
                        initial_qs,
                    );
                    state.selected_category_id = Some(created.id.clone());
                    state.selected_question_filter = None;
                    state.new_cat_name.clear();
                    state.new_cat_desc.clear();
                    state.new_cat_questions.clear();
                    state.show_new_category_form = false;
                    actions.push(HighlightAction::Toast(format!(
                        "Created study category '{}'.",
                        created.name
                    )));
                }
                if ui.small_button("Cancel").clicked() {
                    state.show_new_category_form = false;
                }
            });
        });
}

fn render_category_nav_row(
    ui: &mut egui::Ui,
    palette: Palette,
    dot_color: Option<Color32>,
    label: &str,
    badge: &str,
    active: bool,
) -> egui::Response {
    let fill = if active {
        palette.accent_soft
    } else {
        Color32::TRANSPARENT
    };
    let stroke = if active {
        Stroke::new(1.0_f32, palette.accent)
    } else {
        Stroke::NONE
    };

    egui::Frame::NONE
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(7))
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                if let Some(col) = dot_color {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.0, col);
                }
                ui.label(
                    RichText::new(label)
                        .size(13.0)
                        .strong()
                        .color(if active {
                            palette.accent
                        } else {
                            palette.text_primary
                        }),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    render_pill(
                        ui,
                        badge,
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
            });
        })
        .response
        .interact(egui::Sense::click())
}

#[allow(clippy::too_many_arguments)]
fn render_study_questions_box(
    ui: &mut egui::Ui,
    store: &WorkspaceStore,
    state: &mut HighlightsViewState,
    palette: Palette,
    cat: &HighlightCategory,
    actions: &mut Vec<HighlightAction>,
    add_question_for: &mut Option<(String, String)>,
    remove_question_for: &mut Option<(String, String)>,
) {
    let cat_color = parse_hex_color(&cat.color_hex);

    egui::Frame::NONE
        .fill(palette.bg_subtle)
        .stroke(Stroke::new(1.0_f32, cat_color.linear_multiply(0.55)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                ui.painter().circle_filled(rect.center(), 4.5, cat_color);
                ui.label(
                    RichText::new("Research Questions in this Study")
                        .size(12.5)
                        .strong()
                        .color(palette.text_primary),
                );
            });
            if !cat.description.is_empty() {
                ui.label(
                    RichText::new(&cat.description)
                        .size(11.0)
                        .color(palette.text_secondary),
                );
            }
            ui.add_space(6.0);

            if state.selected_question_filter.is_some() {
                if ui
                    .small_button("Show all questions in study")
                    .clicked()
                {
                    state.selected_question_filter = None;
                }
                ui.add_space(4.0);
            }

            if cat.questions.is_empty() {
                ui.label(
                    RichText::new(
                        "No research questions added yet. Add questions below to research this study from multiple angles.",
                    )
                    .size(11.5)
                    .color(palette.text_muted),
                );
            } else {
                for q in &cat.questions {
                    let is_selected = state
                        .selected_question_filter
                        .as_deref()
                        .map(|f| f.eq_ignore_ascii_case(q))
                        .unwrap_or(false);
                    let q_hl_count = store
                        .state
                        .highlights
                        .iter()
                        .filter(|h| {
                            h.category_id.as_deref() == Some(cat.id.as_str())
                                && h.question_context
                                    .as_deref()
                                    .map(|hq| hq.eq_ignore_ascii_case(q))
                                    .unwrap_or(false)
                        })
                        .count();

                    let q_fill = if is_selected {
                        palette.accent_soft
                    } else {
                        palette.bg_card
                    };
                    let q_stroke = if is_selected {
                        Stroke::new(1.2_f32, palette.accent)
                    } else {
                        Stroke::new(1.0_f32, palette.border)
                    };

                    egui::Frame::NONE
                        .fill(q_fill)
                        .stroke(q_stroke)
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::same(7))
                        .show(ui, |ui| {
                            let clicked_q = ui
                                .add(
                                    egui::Label::new(
                                        RichText::new(q)
                                            .size(12.0)
                                            .strong()
                                            .color(if is_selected {
                                                palette.accent
                                            } else {
                                                palette.text_primary
                                            }),
                                    )
                                    .wrap()
                                    .sense(egui::Sense::click()),
                                )
                                .on_hover_text("Click to filter highlights answering this question")
                                .clicked();
                            if clicked_q {
                                if is_selected {
                                    state.selected_question_filter = None;
                                } else {
                                    state.selected_question_filter = Some(q.clone());
                                }
                            }

                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "{q_hl_count} hl"
                                    ))
                                    .size(10.5)
                                    .color(palette.text_muted),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .small_button(
                                                RichText::new("x")
                                                    .size(10.5)
                                                    .color(palette.text_muted),
                                            )
                                            .on_hover_text("Remove question from study")
                                            .clicked()
                                        {
                                            *remove_question_for =
                                                Some((cat.id.clone(), q.clone()));
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Search")
                                                        .size(10.5)
                                                        .strong()
                                                        .color(Color32::WHITE),
                                                )
                                                .fill(palette.accent)
                                                .min_size(egui::vec2(52.0, 20.0)),
                                            )
                                            .on_hover_text(
                                                "Search journals for this research question",
                                            )
                                            .clicked()
                                        {
                                            actions.push(HighlightAction::SearchQuestion(
                                                q.clone(),
                                            ));
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(5.0);
                }
            }

            ui.add_space(6.0);
            ui.label(
                RichText::new("+ Add Research Question")
                    .size(11.5)
                    .strong()
                    .color(palette.text_secondary),
            );
            let edit = ui.add_sized(
                [ui.available_width(), 26.0],
                egui::TextEdit::singleline(&mut state.add_question_input)
                    .hint_text("Type another question for this study..."),
            );
            let enter_pressed =
                edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

            ui.add_space(4.0);
            let can_add = !state.add_question_input.trim().is_empty();
            let add_clicked = ui
                .add_enabled(
                    can_add,
                    egui::Button::new(
                        RichText::new("+ Add Question")
                            .size(11.5)
                            .strong()
                            .color(Color32::WHITE),
                    )
                    .fill(cat_color),
                )
                .clicked();

            if (enter_pressed || add_clicked) && can_add {
                *add_question_for =
                    Some((cat.id.clone(), state.add_question_input.trim().to_string()));
            }
        });
}

fn render_highlights_workspace(
    ui: &mut egui::Ui,
    store: &mut WorkspaceStore,
    state: &mut HighlightsViewState,
    palette: Palette,
    actions: &mut Vec<HighlightAction>,
) {
    let categories = store.state.highlight_categories.clone();
    let cat_map: HashMap<String, HighlightCategory> = categories
        .iter()
        .map(|c| (c.id.clone(), c.clone()))
        .collect();

    let selected_cat = state
        .selected_category_id
        .as_deref()
        .and_then(|id| cat_map.get(id))
        .cloned();

    // Header & Filter Bar
    egui::Frame::NONE
        .fill(palette.bg_card)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if let Some(cat) = &selected_cat {
                    let dot = parse_hex_color(&cat.color_hex);
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 5.5, dot);
                    ui.label(
                        RichText::new(&cat.name)
                            .size(18.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                    render_pill(
                        ui,
                        &format!(
                            "{} question{}",
                            cat.questions.len(),
                            if cat.questions.len() == 1 { "" } else { "s" }
                        ),
                        dot.linear_multiply(0.18),
                        dot,
                    );
                } else if state.selected_category_id.as_deref() == Some(UNCATEGORIZED_ID) {
                    ui.label(
                        RichText::new("Uncategorized Highlights")
                            .size(18.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                } else {
                    ui.label(
                        RichText::new("Saved Answer & Study Highlights")
                            .size(18.0)
                            .strong()
                            .color(palette.text_primary),
                    );
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_sized(
                        [240.0, 26.0],
                        egui::TextEdit::singleline(&mut state.filter_text)
                            .hint_text("Search highlights, notes, or journals..."),
                    );
                });
            });

            if let Some(q_filter) = state.selected_question_filter.clone() {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    render_pill(
                        ui,
                        &format!("Question Filter: {q_filter}"),
                        palette.accent_soft,
                        palette.accent,
                    );
                    if ui.small_button("Search Journals").clicked() {
                        actions.push(HighlightAction::SearchQuestion(q_filter));
                    }
                    if ui.small_button("Clear Question Filter").clicked() {
                        state.selected_question_filter = None;
                    }
                });
            }

            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Type:").size(12.0).color(palette.text_muted));
                if ui
                    .selectable_label(state.filter_color.is_none(), "All")
                    .clicked()
                {
                    state.filter_color = None;
                }
                for hc in HighlightColor::all() {
                    let (bg, fg) = palette.highlight_colors(hc);
                    let selected = state.filter_color == Some(hc);
                    let btn = egui::Button::new(
                        RichText::new(hc.label())
                            .size(12.0)
                            .strong()
                            .color(if selected { fg } else { palette.text_secondary }),
                    )
                    .fill(if selected { bg } else { palette.bg_subtle })
                    .stroke(Stroke::new(
                        if selected { 1.3_f32 } else { 1.0_f32 },
                        if selected { fg } else { palette.border },
                    ));
                    if ui.add(btn).clicked() {
                        state.filter_color = if selected { None } else { Some(hc) };
                    }
                }
            });
        });

    ui.add_space(10.0);

    // Global empty state when no highlights exist at all
    if store.state.highlights.is_empty() {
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
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Open any journal in the Reader and click a sentence to save it as an Answer, Key Finding, Methodology, or Caveat — or click 'Search' on any study question in the left panel to start gathering evidence.",
                    )
                    .color(palette.text_muted),
                );
            });
        return;
    }

    // Filter highlights
    let needle = state.filter_text.trim().to_lowercase();
    let filtered: Vec<UserHighlight> = store
        .state
        .highlights
        .iter()
        .filter(|h| {
            // Category filter
            match state.selected_category_id.as_deref() {
                None => {}
                Some(UNCATEGORIZED_ID) => {
                    let is_uncat = match h.category_id.as_deref() {
                        None => true,
                        Some(cid) => !cat_map.contains_key(cid),
                    };
                    if !is_uncat {
                        return false;
                    }
                }
                Some(sel_id) => {
                    if h.category_id.as_deref() != Some(sel_id) {
                        return false;
                    }
                }
            }

            // Question filter
            if let Some(q_filter) = state.selected_question_filter.as_deref() {
                let matches_q = h
                    .question_context
                    .as_deref()
                    .map(|hq| hq.eq_ignore_ascii_case(q_filter))
                    .unwrap_or(false);
                if !matches_q {
                    return false;
                }
            }

            // Color filter
            if let Some(col) = state.filter_color {
                if h.color != col {
                    return false;
                }
            }

            // Text search filter
            if !needle.is_empty() {
                let art_opt = store.state.articles.get(&h.journal_id);
                let title = art_opt.map(|a| a.title.as_str()).unwrap_or("");
                let journal = art_opt.map(|a| a.journal_name.as_str()).unwrap_or("");
                let cat_name = h
                    .category_id
                    .as_deref()
                    .and_then(|cid| cat_map.get(cid))
                    .map(|c| c.name.as_str())
                    .unwrap_or("");
                let hay = format!(
                    "{} {} {} {} {} {}",
                    h.text,
                    h.note,
                    h.question_context.as_deref().unwrap_or(""),
                    title,
                    journal,
                    cat_name
                )
                .to_lowercase();
                if !hay.contains(&needle) {
                    return false;
                }
            }

            true
        })
        .cloned()
        .collect();

    if filtered.is_empty() {
        egui::Frame::NONE
            .fill(palette.bg_card)
            .stroke(Stroke::new(1.0_f32, palette.border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(22))
            .show(ui, |ui| {
                ui.label(
                    RichText::new("No highlights match the current filter.")
                        .size(14.5)
                        .strong()
                        .color(palette.text_primary),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Try clearing filters, moving an existing highlight into this study category, or searching journals for this question.",
                    )
                    .size(12.0)
                    .color(palette.text_muted),
                );
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Reset Filters").clicked() {
                        state.filter_text.clear();
                        state.filter_color = None;
                        state.selected_question_filter = None;
                    }
                    if let Some(q) = state.selected_question_filter.clone() {
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Search Journals for this Question")
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(palette.accent),
                            )
                            .clicked()
                        {
                            actions.push(HighlightAction::SearchQuestion(q));
                        }
                    }
                });
            });
        return;
    }

    let mut pending_actions: Vec<PendingCardAction> = Vec::new();

    egui::ScrollArea::vertical()
        .id_salt("highlights_cards_scroll")
        .show(ui, |ui| {
            // When viewing a specific study category without a single-question filter, group cards by Research Question
            if let Some(cat) = &selected_cat {
                if state.selected_question_filter.is_none() {
                    let mut grouped: Vec<(Option<String>, Vec<&UserHighlight>)> = Vec::new();

                    // First, maintain the order of questions defined in the study category
                    for q in &cat.questions {
                        let matching: Vec<&UserHighlight> = filtered
                            .iter()
                            .filter(|h| {
                                h.question_context
                                    .as_deref()
                                    .map(|hq| hq.eq_ignore_ascii_case(q))
                                    .unwrap_or(false)
                            })
                            .collect();
                        if !matching.is_empty() {
                            grouped.push((Some(q.clone()), matching));
                        }
                    }

                    // Any highlights with an ad-hoc question not listed in cat.questions
                    let mut extra_questions: Vec<String> = Vec::new();
                    for h in &filtered {
                        if let Some(hq) = h.question_context.as_deref() {
                            let already = cat.questions.iter().any(|q| q.eq_ignore_ascii_case(hq))
                                || extra_questions.iter().any(|q| q.eq_ignore_ascii_case(hq));
                            if !already {
                                extra_questions.push(hq.to_string());
                            }
                        }
                    }
                    for eq in extra_questions {
                        let matching: Vec<&UserHighlight> = filtered
                            .iter()
                            .filter(|h| {
                                h.question_context
                                    .as_deref()
                                    .map(|hq| hq.eq_ignore_ascii_case(&eq))
                                    .unwrap_or(false)
                            })
                            .collect();
                        if !matching.is_empty() {
                            grouped.push((Some(eq), matching));
                        }
                    }

                    // Highlights in this study category with no question assigned
                    let unassigned_q: Vec<&UserHighlight> = filtered
                        .iter()
                        .filter(|h| {
                            h.question_context
                                .as_deref()
                                .map(|q| q.trim().is_empty())
                                .unwrap_or(true)
                        })
                        .collect();
                    if !unassigned_q.is_empty() {
                        grouped.push((None, unassigned_q));
                    }

                    for (group_q, items) in grouped {
                        ui.horizontal_wrapped(|ui| {
                            match &group_q {
                                Some(q) => {
                                    ui.label(
                                        RichText::new(format!("Q: {q}"))
                                            .size(13.0)
                                            .strong()
                                            .color(palette.accent),
                                    );
                                    render_pill(
                                        ui,
                                        &format!("{}", items.len()),
                                        palette.bg_subtle,
                                        palette.text_secondary,
                                    );
                                    if ui.small_button("Search").clicked() {
                                        actions.push(HighlightAction::SearchQuestion(q.clone()));
                                    }
                                }
                                None => {
                                    ui.label(
                                        RichText::new("General Study Highlights (No Specific Question)")
                                            .size(12.5)
                                            .strong()
                                            .color(palette.text_muted),
                                    );
                                    render_pill(
                                        ui,
                                        &format!("{}", items.len()),
                                        palette.bg_subtle,
                                        palette.text_muted,
                                    );
                                }
                            }
                        });
                        ui.add_space(4.0);

                        for h in items {
                            let article = store.state.articles.get(&h.journal_id);
                            render_highlight_card(
                                ui,
                                h,
                                article,
                                &categories,
                                &cat_map,
                                palette,
                                actions,
                                &mut pending_actions,
                            );
                            ui.add_space(8.0);
                        }
                        ui.add_space(4.0);
                    }
                    return;
                }
            }

            // Standard list for All Highlights, Uncategorized, or Single-Question Filtered view
            for h in &filtered {
                let article = store.state.articles.get(&h.journal_id);
                render_highlight_card(
                    ui,
                    h,
                    article,
                    &categories,
                    &cat_map,
                    palette,
                    actions,
                    &mut pending_actions,
                );
                ui.add_space(8.0);
            }
        });

    // Apply deferred card actions to store & state
    for act in pending_actions {
        match act {
            PendingCardAction::Delete(id) => {
                store.delete_highlight(&id);
                actions.push(HighlightAction::Toast("Deleted highlight.".to_string()));
            }
            PendingCardAction::UpdateAssignment {
                highlight_id,
                category_id,
                question_context,
                toast,
            } => {
                store.update_highlight_assignment(&highlight_id, category_id, question_context, None);
                actions.push(HighlightAction::Toast(toast));
            }
            PendingCardAction::FilterByQuestion(q) => {
                state.selected_question_filter = Some(q);
            }
            PendingCardAction::SelectCategory(cid) => {
                state.selected_category_id = Some(cid);
                state.selected_question_filter = None;
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_highlight_card(
    ui: &mut egui::Ui,
    h: &UserHighlight,
    article: Option<&JournalArticle>,
    categories: &[HighlightCategory],
    cat_map: &HashMap<String, HighlightCategory>,
    palette: Palette,
    actions: &mut Vec<HighlightAction>,
    pending: &mut Vec<PendingCardAction>,
) {
    let (bg, fg) = palette.highlight_colors(h.color);
    let assigned_cat = h.category_id.as_deref().and_then(|cid| cat_map.get(cid));

    egui::Frame::NONE
        .fill(palette.bg_card)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(9))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            // Top Row: Type pill + Study Category badge + Question context badge + Actions
            ui.horizontal_wrapped(|ui| {
                render_pill(ui, h.color.label(), bg, fg);

                if let Some(cat) = assigned_cat {
                    let cat_col = parse_hex_color(&cat.color_hex);
                    let resp = egui::Frame::NONE
                        .fill(cat_col.linear_multiply(0.16))
                        .stroke(Stroke::new(1.0_f32, cat_col.linear_multiply(0.45)))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(8, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(&cat.name)
                                    .size(11.0)
                                    .strong()
                                    .color(cat_col),
                            );
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_text("Click to filter by this study category");
                    if resp.clicked() {
                        pending.push(PendingCardAction::SelectCategory(cat.id.clone()));
                    }
                } else {
                    render_pill(ui, "Uncategorized", palette.bg_subtle, palette.text_muted);
                }

                if let Some(q) = h.question_context.as_deref().filter(|s| !s.trim().is_empty()) {
                    let short_q: String = if q.chars().count() > 64 {
                        format!("Q: {}...", q.chars().take(61).collect::<String>())
                    } else {
                        format!("Q: {q}")
                    };
                    let q_resp = egui::Frame::NONE
                        .fill(palette.accent_soft)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(8, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(short_q)
                                    .size(11.0)
                                    .strong()
                                    .color(palette.accent),
                            );
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_text(format!("{q}\n(Click to filter by this question)"));
                    if q_resp.clicked() {
                        pending.push(PendingCardAction::FilterByQuestion(q.to_string()));
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .small_button(RichText::new("Delete").color(palette.danger))
                        .clicked()
                    {
                        pending.push(PendingCardAction::Delete(h.id.clone()));
                    }
                    if let Some(art) = article {
                        if ui.small_button("Open Journal").clicked() {
                            actions.push(HighlightAction::OpenInReader(art.clone()));
                        }
                    }
                });
            });

            // Highlighted Quote Frame
            ui.add_space(6.0);
            egui::Frame::NONE
                .fill(bg)
                .stroke(Stroke::new(1.0_f32, fg.linear_multiply(0.25)))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::same(9))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("\"{}\"", h.text))
                            .size(13.0)
                            .color(fg),
                    );
                });

            // Optional Note
            if !h.note.is_empty() {
                ui.add_space(5.0);
                ui.label(
                    RichText::new(format!("Note: {}", h.note))
                        .size(12.0)
                        .italics()
                        .color(palette.text_secondary),
                );
            }

            // Source Journal Title & Venue
            if let Some(art) = article {
                ui.add_space(5.0);
                let year_suffix = art
                    .year
                    .map(|y| format!(", {y}"))
                    .unwrap_or_default();
                ui.label(
                    RichText::new(format!(
                        "Source: {} ({}{})",
                        art.title, art.journal_name, year_suffix
                    ))
                    .size(11.5)
                    .color(palette.text_muted),
                );
            }

            // Quick Inline Move to Study Category / Link to Question ComboBoxes
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new("Study:")
                        .size(11.5)
                        .color(palette.text_muted),
                );

                // Category ComboBox
                let current_cat_id = assigned_cat.map(|c| c.id.clone());
                let current_cat_label = assigned_cat
                    .map(|c| c.name.as_str())
                    .unwrap_or("Uncategorized");
                let mut chosen_cat_id = current_cat_id.clone();

                egui::ComboBox::from_id_salt(format!("hl_cat_combo_{}", h.id))
                    .width(155.0)
                    .selected_text(current_cat_label)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut chosen_cat_id, None, "Uncategorized");
                        for cat in categories {
                            ui.selectable_value(
                                &mut chosen_cat_id,
                                Some(cat.id.clone()),
                                &cat.name,
                            );
                        }
                    });

                if chosen_cat_id != current_cat_id {
                    let target_name = chosen_cat_id
                        .as_deref()
                        .and_then(|cid| cat_map.get(cid))
                        .map(|c| c.name.clone())
                        .unwrap_or_else(|| "Uncategorized".to_string());
                    pending.push(PendingCardAction::UpdateAssignment {
                        highlight_id: h.id.clone(),
                        category_id: chosen_cat_id,
                        question_context: h.question_context.clone(),
                        toast: format!("Moved highlight to '{target_name}'."),
                    });
                }

                ui.label(
                    RichText::new("Question:")
                        .size(11.5)
                        .color(palette.text_muted),
                );

                // Question ComboBox (shows questions from assigned study category, or all study questions if uncategorized)
                let current_q = h
                    .question_context
                    .clone()
                    .filter(|s| !s.trim().is_empty());
                let mut chosen_q = current_q.clone();

                let q_preview = match current_q.as_deref() {
                    Some(q) if q.chars().count() > 38 => {
                        format!("{}...", q.chars().take(35).collect::<String>())
                    }
                    Some(q) => q.to_string(),
                    None => "(No specific question)".to_string(),
                };

                let mut available_questions: Vec<String> = Vec::new();
                if let Some(cat) = assigned_cat {
                    for q in &cat.questions {
                        if !available_questions.iter().any(|x| x.eq_ignore_ascii_case(q)) {
                            available_questions.push(q.clone());
                        }
                    }
                } else {
                    for cat in categories {
                        for q in &cat.questions {
                            if !available_questions.iter().any(|x| x.eq_ignore_ascii_case(q)) {
                                available_questions.push(q.clone());
                            }
                        }
                    }
                }
                if let Some(existing_q) = &current_q {
                    if !available_questions
                        .iter()
                        .any(|x| x.eq_ignore_ascii_case(existing_q))
                    {
                        available_questions.insert(0, existing_q.clone());
                    }
                }

                egui::ComboBox::from_id_salt(format!("hl_q_combo_{}", h.id))
                    .width(220.0)
                    .selected_text(q_preview)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut chosen_q, None, "(No specific question)");
                        for q in &available_questions {
                            ui.selectable_value(&mut chosen_q, Some(q.clone()), q);
                        }
                    });

                if chosen_q != current_q {
                    // Empty string clears `question_context` in WorkspaceStore::update_highlight_assignment
                    let q_update = match &chosen_q {
                        Some(q) => Some(q.clone()),
                        None => Some(String::new()),
                    };
                    // If highlight was uncategorized and user picked a question belonging to a study category, link that category too
                    let inferred_cat = if current_cat_id.is_none() {
                        chosen_q.as_deref().and_then(|q| {
                            categories
                                .iter()
                                .find(|c| c.questions.iter().any(|cq| cq.eq_ignore_ascii_case(q)))
                                .map(|c| c.id.clone())
                        })
                    } else {
                        current_cat_id
                    };

                    pending.push(PendingCardAction::UpdateAssignment {
                        highlight_id: h.id.clone(),
                        category_id: inferred_cat,
                        question_context: q_update,
                        toast: match chosen_q {
                            Some(_) => "Updated highlight research question.".to_string(),
                            None => "Cleared highlight research question.".to_string(),
                        },
                    });
                }
            });
        });
}
