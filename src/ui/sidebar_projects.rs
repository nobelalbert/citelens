use crate::models::ProjectStatus;
use crate::storage::WorkspaceStore;
use crate::ui::theme::{parse_hex_color, Palette};
use egui::{Color32, CornerRadius, Margin, RichText, Stroke};

const PROJECT_COLORS: &[(&str, &str)] = &[
    ("Indigo", "#4F46E5"),
    ("Teal", "#0D9488"),
    ("Amber", "#D97706"),
    ("Rose", "#E11D48"),
    ("Emerald", "#059669"),
    ("Sky", "#0284C7"),
    ("Violet", "#7C3AED"),
];

#[derive(Debug, Clone)]
pub struct ProjectEditModalState {
    pub open: bool,
    pub project_id: String,
    pub name: String,
    pub description: String,
    pub color_hex: String,
}

impl Default for ProjectEditModalState {
    fn default() -> Self {
        Self {
            open: false,
            project_id: String::new(),
            name: String::new(),
            description: String::new(),
            color_hex: "#4F46E5".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum SidebarProjectAction {
    SelectProject(String),
    ImportIntoProject(String),
    ExportProject {
        project_id: String,
        format: &'static str,
    },
    DeletedProject(String),
    Toast(String),
}

pub fn render_sidebar_projects(
    ui: &mut egui::Ui,
    store: &mut WorkspaceStore,
    active_project_id: Option<&str>,
    edit_modal: &mut ProjectEditModalState,
    palette: Palette,
) -> Vec<SidebarProjectAction> {
    let mut actions = Vec::new();
    let projects = store.state.projects.clone();

    if projects.is_empty() {
        ui.label(
            RichText::new("No projects yet. Click + New to create one.")
                .size(11.5)
                .color(palette.text_muted),
        );
        return actions;
    }

    for proj in projects {
        let count = store
            .state
            .project_links
            .iter()
            .filter(|l| l.project_id == proj.id)
            .count();
        let active = active_project_id == Some(proj.id.as_str());
        let dot_color = parse_hex_color(&proj.color_hex);

        let fill = if active {
            palette.accent_soft
        } else {
            Color32::TRANSPARENT
        };

        let frame_resp = egui::Frame::NONE
            .fill(fill)
            .corner_radius(CornerRadius::same(7))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(9.0, 9.0), egui::Sense::hover());
                    ui.painter().circle_filled(rect.center(), 4.5, dot_color);

                    let name_color = if active {
                        palette.accent
                    } else {
                        palette.text_primary
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(&proj.name)
                                .size(13.0)
                                .color(name_color)
                                .strong(),
                        )
                        .truncate(),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new(count.to_string())
                                .size(11.0)
                                .color(palette.text_muted),
                        );
                    });
                });
            })
            .response
            .interact(egui::Sense::click())
            .on_hover_text(format!(
                "{} ({}) — Right-click for options",
                proj.name,
                proj.status.label()
            ));

        if frame_resp.clicked() {
            actions.push(SidebarProjectAction::SelectProject(proj.id.clone()));
        }

        frame_resp.context_menu(|ui| {
            ui.set_min_width(196.0);
            ui.label(
                RichText::new(&proj.name)
                    .size(11.5)
                    .strong()
                    .color(palette.text_muted),
            );
            ui.separator();

            if ui.button("Open Project").clicked() {
                actions.push(SidebarProjectAction::SelectProject(proj.id.clone()));
                ui.close_menu();
            }

            if ui.button("Rename / Edit Project...").clicked() {
                edit_modal.open = true;
                edit_modal.project_id = proj.id.clone();
                edit_modal.name = proj.name.clone();
                edit_modal.description = proj.description.clone();
                edit_modal.color_hex = proj.color_hex.clone();
                ui.close_menu();
            }

            ui.menu_button("Status", |ui| {
                for status in [
                    ProjectStatus::Active,
                    ProjectStatus::Reviewing,
                    ProjectStatus::Completed,
                ] {
                    let is_current = proj.status == status;
                    let label = if is_current {
                        format!("● {}", status.label())
                    } else {
                        format!("   {}", status.label())
                    };
                    if ui
                        .button(RichText::new(label).color(if is_current {
                            palette.accent
                        } else {
                            palette.text_primary
                        }))
                        .clicked()
                    {
                        store.set_project_status(&proj.id, status);
                        actions.push(SidebarProjectAction::Toast(format!(
                            "Set '{}' status to {}.",
                            proj.name,
                            status.label()
                        )));
                        ui.close_menu();
                    }
                }
            });

            if ui.button("Import PDF / BibTeX / RIS...").clicked() {
                actions.push(SidebarProjectAction::ImportIntoProject(proj.id.clone()));
                ui.close_menu();
            }

            ui.menu_button("Export Report", |ui| {
                if ui.button("Markdown (.md)").clicked() {
                    actions.push(SidebarProjectAction::ExportProject {
                        project_id: proj.id.clone(),
                        format: "markdown",
                    });
                    ui.close_menu();
                }
                if ui.button("BibTeX (.bib)").clicked() {
                    actions.push(SidebarProjectAction::ExportProject {
                        project_id: proj.id.clone(),
                        format: "bibtex",
                    });
                    ui.close_menu();
                }
                if ui.button("RIS (.ris)").clicked() {
                    actions.push(SidebarProjectAction::ExportProject {
                        project_id: proj.id.clone(),
                        format: "ris",
                    });
                    ui.close_menu();
                }
            });

            if ui.button("Duplicate Project").clicked() {
                if let Some(copy) = store.duplicate_project(&proj.id) {
                    actions.push(SidebarProjectAction::SelectProject(copy.id.clone()));
                    actions.push(SidebarProjectAction::Toast(format!(
                        "Duplicated project as '{}'.",
                        copy.name
                    )));
                }
                ui.close_menu();
            }

            ui.separator();

            if ui
                .button(RichText::new("Delete Project").strong().color(palette.danger))
                .clicked()
            {
                let deleted_name = proj.name.clone();
                let deleted_id = proj.id.clone();
                store.delete_project(&deleted_id);
                if edit_modal.open && edit_modal.project_id == deleted_id {
                    edit_modal.open = false;
                }
                actions.push(SidebarProjectAction::DeletedProject(deleted_id));
                actions.push(SidebarProjectAction::Toast(format!(
                    "Deleted project '{deleted_name}'."
                )));
                ui.close_menu();
            }
        });
    }

    actions
}

pub fn render_edit_project_modal(
    ctx: &egui::Context,
    store: &mut WorkspaceStore,
    edit_modal: &mut ProjectEditModalState,
    palette: Palette,
) -> Option<String> {
    if !edit_modal.open {
        return None;
    }

    let mut toast: Option<String> = None;
    let mut keep_open = edit_modal.open;

    egui::Window::new("Rename / Edit Project")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_min_width(380.0);

            ui.label(
                RichText::new("Project Name:")
                    .size(12.5)
                    .strong()
                    .color(palette.text_primary),
            );
            let name_resp = ui.add_sized(
                [360.0, 28.0],
                egui::TextEdit::singleline(&mut edit_modal.name)
                    .hint_text("Enter project name..."),
            );
            let enter_save =
                name_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

            ui.add_space(6.0);
            ui.label(
                RichText::new("Description:")
                    .size(12.5)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.add_sized(
                [360.0, 58.0],
                egui::TextEdit::multiline(&mut edit_modal.description)
                    .hint_text("Goals, scope, or primary research questions..."),
            );

            ui.add_space(6.0);
            ui.label(
                RichText::new("Color:")
                    .size(12.5)
                    .strong()
                    .color(palette.text_primary),
            );
            ui.horizontal_wrapped(|ui| {
                for (label, hex) in PROJECT_COLORS {
                    let col = parse_hex_color(hex);
                    let selected = edit_modal.color_hex.eq_ignore_ascii_case(hex);
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new(*label).size(11.5).color(Color32::WHITE),
                            )
                            .fill(col)
                            .stroke(Stroke::new(
                                if selected { 2.0_f32 } else { 0.0_f32 },
                                palette.text_primary,
                            )),
                        )
                        .clicked()
                    {
                        edit_modal.color_hex = (*hex).to_string();
                    }
                }
            });

            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let can_save = !edit_modal.name.trim().is_empty();
                let save_clicked = ui
                    .add_enabled(
                        can_save,
                        egui::Button::new(
                            RichText::new("Save Changes")
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(palette.accent),
                    )
                    .clicked();

                if (save_clicked || enter_save) && can_save {
                    let new_name = edit_modal.name.trim().to_string();
                    store.rename_project(
                        &edit_modal.project_id,
                        new_name.clone(),
                        Some(edit_modal.description.clone()),
                        Some(edit_modal.color_hex.clone()),
                    );
                    toast = Some(format!("Updated project '{new_name}'."));
                    edit_modal.open = false;
                }

                if ui.button("Cancel").clicked() {
                    edit_modal.open = false;
                }
            });
        });

    if !keep_open {
        edit_modal.open = false;
    }

    toast
}
