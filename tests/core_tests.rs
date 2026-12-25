use citelens::access::{build_institutional_proxy_url, build_openurl_resolver_link, normalize_doi};
use citelens::citations::{
    build_project_markdown_report, format_apa_citation, format_bibtex_citation,
    format_ris_citation, ProjectExportEntry,
};
use citelens::highlighter::{
    analyze_question_context, compute_answer_highlights, extract_question_keywords,
    split_into_sentences,
};
use citelens::importer::import_local_reference_files;
use citelens::models::{
    AccessSettings, AccessStatus, HighlightColor, JournalArticle, JournalSource,
};
use citelens::storage::WorkspaceStore;
use std::fs;

fn sample_article() -> JournalArticle {
    JournalArticle {
        id: "doi:10.1056/nejmoa1905136".to_string(),
        title: "Effects of Intermittent Fasting on Insulin Sensitivity and Cardiometabolic Health"
            .to_string(),
        authors: vec![
            "Elena Vance".to_string(),
            "Marcus Chen".to_string(),
            "Priya Nair".to_string(),
        ],
        journal_name: "New England Journal of Medicine".to_string(),
        publisher: Some("Massachusetts Medical Society".to_string()),
        year: Some(2024),
        published_date: Some("2024-05-14".to_string()),
        doi: Some("10.1056/NEJMoa1905136".to_string()),
        url: Some("https://doi.org/10.1056/NEJMoa1905136".to_string()),
        pdf_url: None,
        oa_status: AccessStatus::Subscription,
        oa_source_note: None,
        abstract_text: "Background: Intermittent fasting has been proposed to improve metabolic outcomes. Methods: We conducted a 12-week randomized controlled trial (n = 140 adults). Results: Time-restricted intermittent fasting significantly improved insulin sensitivity by 24% compared to standard meal timing (p < 0.001) and reduced fasting glucose levels. Conclusion: These findings demonstrate that intermittent fasting enhances insulin sensitivity independently of total caloric restriction.".to_string(),
        full_text_excerpt: None,
        full_text_sections: Vec::new(),
        full_text_source: None,
        citation_count: 142,
        is_peer_reviewed: true,
        credibility_score: 94,
        credibility_badges: vec!["DOI Verified".to_string(), "Peer-Reviewed".to_string()],
        sources: vec![JournalSource::Crossref, JournalSource::OpenAlex],
        concepts: vec!["Intermittent fasting".to_string(), "Insulin sensitivity".to_string()],
        auto_highlights: Vec::new(),
        relevance_score: 0,
        matched_question: Some(
            "How does intermittent fasting affect insulin sensitivity in adults?".to_string(),
        ),
        local_file_path: None,
    }
}

#[test]
fn answer_highlighter_picks_empirical_result_sentence() {
    let art = sample_article();
    let question = "How does intermittent fasting affect insulin sensitivity in adults?";
    let keywords = extract_question_keywords(question);
    assert!(keywords.contains(&"intermittent".to_string()));
    assert!(keywords.contains(&"insulin".to_string()));
    assert!(keywords.contains(&"sensitivity".to_string()));

    let (highlights, score) = compute_answer_highlights(question, &art.abstract_text, 2);
    assert!(!highlights.is_empty());
    assert!(score >= 50);
    assert!(
        highlights
            .iter()
            .any(|h| h.text.contains("significantly improved insulin sensitivity by 24%")),
        "Expected quantitative result sentence to be highlighted, got: {:?}",
        highlights
    );
}

#[test]
fn sentence_splitter_preserves_abbreviations_and_decimals() {
    let text = "Smith et al. reported p < 0.05 in Fig. 2. Results showed a 12.5% gain.";
    let sentences = split_into_sentences(text);
    assert_eq!(sentences.len(), 2);
    assert!(sentences[0].contains("et al."));
    assert!(sentences[0].contains("0.05"));
    assert!(sentences[1].contains("12.5%"));
}

#[test]
fn institutional_proxy_and_openurl_builders_work() {
    let mut settings = AccessSettings::default();
    settings.institutional_proxy_prefix = "https://ezproxy.example.edu/login?url=".to_string();
    settings.openurl_resolver_base = "https://lib.example.edu/openurl".to_string();

    assert_eq!(
        normalize_doi("https://doi.org/10.1038/s41586-024-00001-1"),
        "10.1038/s41586-024-00001-1"
    );

    let proxy = build_institutional_proxy_url(
        None,
        Some("10.1038/s41586-024-00001-1"),
        &settings,
    )
    .unwrap();
    assert!(proxy.starts_with("https://ezproxy.example.edu/login?url=https%3A%2F%2Fdoi.org%2F"));

    let openurl =
        build_openurl_resolver_link(Some("10.1038/s41586-024-00001-1"), &settings).unwrap();
    assert!(openurl.contains("rft_id=info:doi/10.1038"));
}

#[test]
fn storage_persists_bookmarks_projects_and_deduplicates_highlights() {
    let temp_dir = std::env::temp_dir().join(format!("citelens-test-{}", uuid::Uuid::new_v4()));
    let mut store = WorkspaceStore::open(&temp_dir);
    let art = sample_article();

    // Bookmark categorization
    store.add_bookmark_category("Chapter 2 Citations");
    let bookmarked = store.toggle_bookmark_in_category(
        &art,
        art.matched_question.clone(),
        Some("Chapter 2 Citations"),
    );
    assert!(bookmarked);
    assert!(store.is_bookmarked(&art.id));
    assert_eq!(
        store.state.bookmarks[0].citation_category,
        "Chapter 2 Citations"
    );

    // Highlight study categorization with multiple questions
    let study_cat = store.create_highlight_category(
        "Fasting & Metabolism Study".to_string(),
        "Multi-question synthesis".to_string(),
        "#0D9488".to_string(),
        vec!["How does fasting impact insulin sensitivity?".to_string()],
    );
    store.add_question_to_highlight_category(
        &study_cat.id,
        "Does calorie restriction mediate the effect?",
    );
    let saved_cat = store
        .state
        .highlight_categories
        .iter()
        .find(|c| c.id == study_cat.id)
        .unwrap();
    assert_eq!(saved_cat.questions.len(), 2);

    // Duplicate highlight bug fix: adding the exact same sentence twice MUST NOT create 2 entries!
    let sentence =
        "Time-restricted intermittent fasting significantly improved insulin sensitivity by 24%."
            .to_string();
    let hl1 = store.add_highlight_categorized(
        &art,
        sentence.clone(),
        HighlightColor::Answer,
        "Primary RCT effect size".to_string(),
        Some(study_cat.id.clone()),
        Some("How does fasting impact insulin sensitivity?".to_string()),
    );
    let hl2 = store.add_highlight_categorized(
        &art,
        sentence,
        HighlightColor::Finding,
        "Updated note".to_string(),
        Some(study_cat.id.clone()),
        Some("Does calorie restriction mediate the effect?".to_string()),
    );
    assert_eq!(hl1.id, hl2.id, "Duplicate highlight should update in place");
    assert_eq!(store.highlights_for_journal(&art.id).len(), 1);
    assert_eq!(store.highlights_for_journal(&art.id)[0].color, HighlightColor::Finding);

    // Project create, rename, duplicate, delete
    let proj = store.create_project(
        "Metabolic Thesis".to_string(),
        "RCTs on fasting".to_string(),
        "#0D9488".to_string(),
        vec!["Clinical Trials".to_string(), "Mechanisms".to_string()],
    );
    store.assign_journal_to_project(&proj.id, &art, Some("Clinical Trials"));
    store.rename_project(&proj.id, "Metabolic Thesis v2".to_string(), None, None);
    let dup = store.duplicate_project(&proj.id).unwrap();
    assert_eq!(dup.name, "Metabolic Thesis v2 (Copy)");
    store.delete_project(&dup.id);

    // Reload fresh from disk to verify atomic persistence
    let reloaded = WorkspaceStore::open(&temp_dir);
    assert!(reloaded.is_bookmarked(&art.id));
    assert_eq!(reloaded.highlights_for_journal(&art.id).len(), 1);
    assert!(reloaded.project_ids_for_journal(&art.id).contains(&proj.id));
    assert_eq!(
        reloaded
            .state
            .projects
            .iter()
            .find(|p| p.id == proj.id)
            .unwrap()
            .name,
        "Metabolic Thesis v2"
    );

    // Verify citations & project report export
    let apa = format_apa_citation(&art);
    assert!(apa.contains("Vance, E."));
    assert!(apa.contains("(2024)"));
    assert!(format_bibtex_citation(&art).contains("@article{"));
    assert!(format_ris_citation(&art).contains("TY  - JOUR"));

    let hl_refs = reloaded.highlights_for_journal(&art.id);
    let proj_ref = reloaded
        .state
        .projects
        .iter()
        .find(|p| p.id == proj.id)
        .unwrap();
    let md = build_project_markdown_report(
        proj_ref,
        &[ProjectExportEntry {
            article: &art,
            sub_category: "Clinical Trials",
            highlights: hl_refs,
            question_context: art.matched_question.as_deref(),
            notes: Some("Core paper"),
        }],
    );
    assert!(md.contains("# Metabolic Thesis v2"));
    assert!(md.contains("Updated note"));

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn importer_parses_bibtex_and_ris_files() {
    let temp_dir = std::env::temp_dir().join(format!("citelens-imp-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).unwrap();

    let bib_path = temp_dir.join("refs.bib");
    fs::write(
        &bib_path,
        r#"@article{vaswani2017attention,
  title = {Attention Is All You Need},
  author = {Ashish Vaswani and Noam Shazeer},
  journal = {Advances in Neural Information Processing Systems},
  year = {2017},
  doi = {10.48550/arXiv.1706.03762},
  abstract = {The dominant sequence transduction models are based on complex recurrent or convolutional neural networks.}
}"#,
    )
    .unwrap();

    let ris_path = temp_dir.join("paper.ris");
    fs::write(
        &ris_path,
        "TY  - JOUR\nTI  - Solid-State Lithium Electrolytes\nAU  - Ada Lovelace\nJO  - Nature Energy\nPY  - 2023\nDO  - 10.1038/s41560-023-00001-x\nAB  - Results show improved ionic conductivity.\nER  - \n",
    )
    .unwrap();

    let result = import_local_reference_files(&[bib_path, ris_path]);
    assert!(result.warnings.is_empty(), "warnings: {:?}", result.warnings);
    assert_eq!(result.imported_articles.len(), 2);
    assert!(result
        .imported_articles
        .iter()
        .any(|a| a.title == "Attention Is All You Need"));
    assert!(result
        .imported_articles
        .iter()
        .any(|a| a.journal_name == "Nature Energy"));

    let _ = fs::remove_dir_all(&temp_dir);
}

#[test]
fn indonesian_assembly_context_ignores_stopwords_and_meta_words() {
    let ctx = analyze_question_context("definisi kerja assembly dan jenis-jenis nya");
    assert!(ctx.core_terms.contains(&"assembly".to_string()));
    assert!(!ctx.core_terms.contains(&"dan".to_string()));
    assert!(!ctx.core_terms.contains(&"nya".to_string()));
    assert!(!ctx.core_terms.contains(&"definisi".to_string()));
    assert!(!ctx.expanded_domain_terms.is_empty());
}

#[test]
#[ignore = "Requires live internet access to scholarly APIs"]
fn live_indonesian_assembly_search_returns_manufacturing_not_corruption() {
    let settings = AccessSettings::default();
    let filters = citelens::models::SearchFilters::default();
    let resp = citelens::search::run_federated_scholarly_search(
        "definisi kerja assembly dan jenis-jenis nya",
        &filters,
        &settings,
        &[],
    );
    println!(
        "Live assembly search returned {} results in {} ms; focus: {:?}",
        resp.results.len(),
        resp.took_ms,
        resp.extracted_keywords
    );
    for (i, a) in resp.results.iter().take(5).enumerate() {
        println!(
            "  #{}: [{}] {} ({})",
            i + 1,
            a.relevance_score,
            a.title,
            a.journal_name
        );
    }
    assert!(!resp.results.is_empty(), "Expected live assembly search results");
    // Top results must NOT be about corruption!
    for top in resp.results.iter().take(5) {
        assert!(
            !top.title.to_lowercase().contains("korupsi"),
            "Irrelevant corruption paper should not appear in top results: {}",
            top.title
        );
    }
}
