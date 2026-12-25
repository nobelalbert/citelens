use crate::models::{AccessStatus, JournalSource};
use crate::storage::WorkspaceStore;
use crate::ui::theme::{render_pill, Palette};
use egui::{Color32, CornerRadius, Margin, RichText, Stroke};

const PERPUSNAS_ERESOURCES_URL: &str = "https://e-resources.perpusnas.go.id/";
const SEAMLESS_ACCESS_URL: &str = "https://seamlessaccess.org/";
const EXAMPLE_EZPROXY_PREFIX: &str = "https://ezproxy.youruniversity.edu/login?url=";
const SAMPLE_DOI: &str = "10.1038/s41586-020-2649-2";
const SAMPLE_DOI_URL: &str = "https://doi.org/10.1038/s41586-020-2649-2";

#[derive(Debug, Clone)]
pub enum SettingsAction {
    ImportLocalFiles,
    OpenUrl(String),
    Toast(String),
}

fn format_proxy_preview(prefix: &str, target_url: &str) -> String {
    let trimmed = prefix.trim();
    let encoded = urlencoding::encode(target_url);
    if trimmed.contains("{url}") {
        trimmed.replace("{url}", &encoded)
    } else if trimmed.ends_with('=') || trimmed.ends_with('?') || trimmed.ends_with('/') {
        format!("{trimmed}{encoded}")
    } else {
        format!("{trimmed}?url={encoded}")
    }
}

fn format_openurl_preview(base: &str, doi: &str) -> String {
    let trimmed = base.trim();
    let sep = if trimmed.contains('?') { '&' } else { '?' };
    format!(
        "{trimmed}{sep}ctx_ver=Z39.88-2004&rft_val_fmt=info:ofi/fmt:kev:mtx:journal&rft_id=info:doi/{}",
        urlencoding::encode(doi)
    )
}

fn is_valid_http_url(raw: &str) -> bool {
    let t = raw.trim();
    (t.starts_with("https://") || t.starts_with("http://"))
        && t.len() > 10
        && !t.contains(char::is_whitespace)
}

fn render_guide_step(
    ui: &mut egui::Ui,
    palette: Palette,
    step_num: &str,
    title: &str,
    body: &str,
    action_button: Option<(&str, bool)>,
) -> bool {
    let mut clicked = false;
    egui::Frame::NONE
        .fill(palette.bg_subtle)
        .stroke(Stroke::new(1.0_f32, palette.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                render_pill(ui, step_num, palette.accent_soft, palette.accent);
                ui.label(
                    RichText::new(title)
                        .size(13.0)
                        .strong()
                        .color(palette.text_primary),
                );
            });
            ui.add_space(3.0);
            ui.label(
                RichText::new(body)
                    .size(12.0)
                    .color(palette.text_secondary),
            );
            if let Some((btn_label, primary)) = action_button {
                ui.add_space(5.0);
                let resp = if primary {
                    ui.add(
                        egui::Button::new(
                            RichText::new(btn_label)
                                .size(12.0)
                                .strong()
                                .color(Color32::WHITE),
                        )
                        .fill(palette.accent),
                    )
                } else {
                    ui.small_button(btn_label)
                };
                if resp.clicked() {
                    clicked = true;
                }
            }
        });
    clicked
}

pub fn render_settings_view(
    ui: &mut egui::Ui,
    store: &mut WorkspaceStore,
    palette: Palette,
) -> Vec<SettingsAction> {
    let mut actions: Vec<SettingsAction> = Vec::new();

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
                RichText::new(
                    "CiteLens indexes both Open Access and subscription/paid journals (Nature, Science, Elsevier, Springer, Wiley, IEEE, The Lancet) via authoritative APIs and provides 100% legal access paths — never bypassing paywalls.",
                )
                .size(12.5)
                .color(palette.text_secondary),
            );
            ui.add_space(12.0);

            // Quick Guide Card: How to Access Paid Journals Legally
            egui::Frame::NONE
                .fill(palette.bg_card)
                .stroke(Stroke::new(1.2_f32, palette.accent))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::same(14))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("How to Access Paid Journals Legally")
                                .size(15.0)
                                .strong()
                                .color(palette.text_primary),
                        );
                        let (oa_bg, oa_fg) = palette.access_badge_colors(AccessStatus::OpenAccess);
                        render_pill(ui, "4 Built-In Legal Pathways", oa_bg, oa_fg);
                    });
                    ui.label(
                        RichText::new(
                            "Follow any of these four legal pathways built into CiteLens to obtain full text for paywalled papers:",
                        )
                        .size(12.0)
                        .color(palette.text_muted),
                    );
                    ui.add_space(8.0);

                    render_guide_step(
                        ui,
                        palette,
                        "1",
                        "4-Source Legal OA Check (Automatic)",
                        "Checks Unpaywall + OpenAlex Repositories + Semantic Scholar + Europe PMC to find free legal author manuscripts, preprints, and institutional repository PDFs automatically.",
                        None,
                    );
                    ui.add_space(6.0);

                    if render_guide_step(
                        ui,
                        palette,
                        "2",
                        "Perpusnas RI e-Resources (FREE for Indonesian researchers & students)",
                        "Register for a free Perpusnas RI membership to unlock legal full-text access to ScienceDirect, Springer, ProQuest, EBSCO, IEEE, Taylor & Francis, and more directly in your browser.",
                        Some(("Open Perpusnas RI e-Resources", true)),
                    ) {
                        actions.push(SettingsAction::OpenUrl(
                            PERPUSNAS_ERESOURCES_URL.to_string(),
                        ));
                    }
                    ui.add_space(6.0);

                    render_guide_step(
                        ui,
                        palette,
                        "3",
                        "University Library EZproxy / OpenURL",
                        "Configure your university's EZproxy prefix or OpenURL link resolver in Section 2 below (or look up your institution via SeamlessAccess) so CiteLens can route any DOI through your campus login.",
                        None,
                    );
                    ui.add_space(6.0);

                    if render_guide_step(
                        ui,
                        palette,
                        "4",
                        "Attach Downloaded PDF",
                        "Download any subscribed PDF through your university library or Perpusnas RI, then click Attach PDF on any paper in CiteLens (or import directly) to read, search, and highlight it inside the app.",
                        Some(("Import Subscribed Local PDF / BibTeX / RIS", false)),
                    ) {
                        actions.push(SettingsAction::ImportLocalFiles);
                    }
                });

            ui.add_space(10.0);

            // Card 1: Active Scholarly Indexes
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
                        let mut enabled = store.state.settings.enabled_sources.contains(&src);
                        if ui.checkbox(&mut enabled, desc).changed() {
                            if enabled {
                                if !store.state.settings.enabled_sources.contains(&src) {
                                    store.state.settings.enabled_sources.push(src);
                                }
                            } else if store.state.settings.enabled_sources.len() > 1 {
                                store
                                    .state
                                    .settings
                                    .enabled_sources
                                    .retain(|s| *s != src);
                            }
                            changed = true;
                        }
                    }
                    if changed {
                        store.persist();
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
                        RichText::new(
                            "2. Paid Journals — Unpaywall Legal OA & Institutional Library Proxy",
                        )
                        .size(14.5)
                        .strong()
                        .color(palette.text_primary),
                    );
                    ui.label(
                        RichText::new(
                            "When a journal is paywalled, CiteLens first runs a 4-source legal OA check (Unpaywall, OpenAlex Repositories, Semantic Scholar, Europe PMC). You can also connect your university or organization's EZproxy / OpenURL resolver below.",
                        )
                        .size(12.0)
                        .color(palette.text_muted),
                    );
                    ui.add_space(8.0);

                    // Quick Institutional Setup Buttons
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new("Quick Institutional Setup:")
                                .size(12.0)
                                .strong()
                                .color(palette.text_secondary),
                        );
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Open Perpusnas RI e-Resources")
                                        .size(12.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                )
                                .fill(palette.accent),
                            )
                            .clicked()
                        {
                            actions.push(SettingsAction::OpenUrl(
                                PERPUSNAS_ERESOURCES_URL.to_string(),
                            ));
                        }
                        if ui.button("Open SeamlessAccess.org").clicked() {
                            actions.push(SettingsAction::OpenUrl(SEAMLESS_ACCESS_URL.to_string()));
                        }
                        if ui
                            .small_button("Insert EZproxy Example")
                            .on_hover_text(
                                "Fills the standard EZproxy URL pattern so you can replace the domain with your university's EZproxy host.",
                            )
                            .clicked()
                        {
                            store.state.settings.institutional_proxy_prefix =
                                EXAMPLE_EZPROXY_PREFIX.to_string();
                            actions.push(SettingsAction::Toast(
                                "Inserted EZproxy template — replace 'youruniversity.edu' with your library's EZproxy host, then click Save."
                                    .to_string(),
                            ));
                        }
                    });

                    ui.add_space(10.0);

                    egui::Grid::new("proxy_grid")
                        .num_columns(2)
                        .spacing([12.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("Unpaywall Email (polite pool):");
                            ui.add_sized(
                                [360.0, 26.0],
                                egui::TextEdit::singleline(
                                    &mut store.state.settings.unpaywall_email,
                                )
                                .hint_text("you@university.edu"),
                            );
                            ui.end_row();

                            ui.label("Institution / Library Name:");
                            ui.add_sized(
                                [360.0, 26.0],
                                egui::TextEdit::singleline(
                                    &mut store.state.settings.institution_name,
                                )
                                .hint_text("e.g., State University Library"),
                            );
                            ui.end_row();

                            ui.label("EZproxy Prefix URL:");
                            ui.add_sized(
                                [360.0, 26.0],
                                egui::TextEdit::singleline(
                                    &mut store.state.settings.institutional_proxy_prefix,
                                )
                                .hint_text(EXAMPLE_EZPROXY_PREFIX),
                            );
                            ui.end_row();

                            ui.label("OpenURL Link Resolver Base:");
                            ui.add_sized(
                                [360.0, 26.0],
                                egui::TextEdit::singleline(
                                    &mut store.state.settings.openurl_resolver_base,
                                )
                                .hint_text(
                                    "https://university.alma.exlibrisgroup.com/view/uresolver/...",
                                ),
                            );
                            ui.end_row();
                        });

                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "EZproxy format example: {EXAMPLE_EZPROXY_PREFIX}  (or include {{url}} where the encoded DOI URL should be inserted)"
                        ))
                        .size(11.5)
                        .color(palette.text_muted),
                    );

                    ui.add_space(8.0);

                    // Inline "Test Proxy URL Format" Preview
                    let raw_prefix = store.state.settings.institutional_proxy_prefix.trim();
                    let has_prefix = !raw_prefix.is_empty();
                    let prefix_valid = has_prefix && is_valid_http_url(raw_prefix);
                    let effective_prefix = if has_prefix {
                        raw_prefix
                    } else {
                        EXAMPLE_EZPROXY_PREFIX
                    };
                    let proxy_preview = format_proxy_preview(effective_prefix, SAMPLE_DOI_URL);

                    let preview_border = if !has_prefix {
                        palette.border
                    } else if prefix_valid {
                        palette.success
                    } else {
                        palette.warning
                    };

                    egui::Frame::NONE
                        .fill(palette.bg_subtle)
                        .stroke(Stroke::new(1.0_f32, preview_border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new("Test Proxy URL Format")
                                        .size(12.5)
                                        .strong()
                                        .color(palette.text_primary),
                                );
                                if !has_prefix {
                                    render_pill(
                                        ui,
                                        "Example Preview",
                                        palette.bg_card,
                                        palette.text_muted,
                                    );
                                } else if prefix_valid {
                                    let (ok_bg, ok_fg) =
                                        palette.access_badge_colors(AccessStatus::OpenAccess);
                                    render_pill(ui, "Valid Prefix", ok_bg, ok_fg);
                                } else {
                                    let (warn_bg, warn_fg) =
                                        palette.access_badge_colors(AccessStatus::Subscription);
                                    render_pill(
                                        ui,
                                        "Start with https:// (no spaces)",
                                        warn_bg,
                                        warn_fg,
                                    );
                                }
                            });

                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!(
                                    "Sample DOI ({SAMPLE_DOI}) will open as:"
                                ))
                                .size(11.5)
                                .color(palette.text_secondary),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(&proxy_preview)
                                    .monospace()
                                    .size(11.5)
                                    .color(if has_prefix {
                                        palette.text_primary
                                    } else {
                                        palette.text_muted
                                    }),
                            );

                            if prefix_valid {
                                ui.add_space(6.0);
                                ui.horizontal_wrapped(|ui| {
                                    if ui
                                        .small_button("Test Proxy Link in Browser")
                                        .on_hover_text(
                                            "Opens the sample DOI through your configured EZproxy prefix to verify your library login page.",
                                        )
                                        .clicked()
                                    {
                                        actions.push(SettingsAction::OpenUrl(
                                            proxy_preview.clone(),
                                        ));
                                    }
                                });
                            }

                            // Also preview OpenURL if configured
                            let raw_openurl = store.state.settings.openurl_resolver_base.trim();
                            if !raw_openurl.is_empty() {
                                let openurl_valid = is_valid_http_url(raw_openurl);
                                let openurl_preview =
                                    format_openurl_preview(raw_openurl, SAMPLE_DOI);
                                ui.add_space(8.0);
                                ui.separator();
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(
                                        RichText::new("OpenURL Resolver Preview:")
                                            .size(11.5)
                                            .strong()
                                            .color(palette.text_secondary),
                                    );
                                    if !openurl_valid {
                                        let (warn_bg, warn_fg) = palette
                                            .access_badge_colors(AccessStatus::Subscription);
                                        render_pill(
                                            ui,
                                            "Start with https:// (no spaces)",
                                            warn_bg,
                                            warn_fg,
                                        );
                                    }
                                });
                                ui.label(
                                    RichText::new(&openurl_preview)
                                        .monospace()
                                        .size(11.0)
                                        .color(palette.text_primary),
                                );
                                if openurl_valid
                                    && ui.small_button("Test OpenURL in Browser").clicked()
                                {
                                    actions.push(SettingsAction::OpenUrl(openurl_preview));
                                }
                            }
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
                        RichText::new(
                            "Supply your own authorized API keys from dev.elsevier.com or dev.springernature.com to query paid publisher metadata directly.",
                        )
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
                                    &mut store.state.settings.elsevier_api_key,
                                )
                                .password(true)
                                .hint_text("Optional X-ELS-APIKey"),
                            );
                            ui.end_row();

                            ui.label("Springer Nature Meta API Key:");
                            ui.add_sized(
                                [360.0, 26.0],
                                egui::TextEdit::singleline(
                                    &mut store.state.settings.springer_api_key,
                                )
                                .password(true)
                                .hint_text("Optional Springer Nature API key"),
                            );
                            ui.end_row();
                        });

                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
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
                            store.persist();
                            actions.push(SettingsAction::Toast(
                                "Saved Paid & Institutional Access settings.".to_string(),
                            ));
                        }
                        if ui
                            .button("Import Subscribed Local PDF / BibTeX / RIS")
                            .clicked()
                        {
                            actions.push(SettingsAction::ImportLocalFiles);
                        }
                    });
                });

            ui.add_space(10.0);
            ui.label(
                RichText::new(format!(
                    "Workspace stored locally at: {}",
                    store.storage_path().display()
                ))
                .size(11.0)
                .color(palette.text_muted),
            );
        });

    actions
}
