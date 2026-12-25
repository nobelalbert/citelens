use citelens::access::{build_institutional_proxy_url, build_openurl_resolver_link, normalize_doi};
use citelens::citations::{
    build_project_markdown_report, format_apa_citation, format_bibtex_citation,
    format_ris_citation, ProjectExportEntry,
};
use citelens::highlighter::{
    compute_answer_highlights, extract_question_keywords, split_into_sentences,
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
fn storage_persists_bookmarks_projects_and_highlights() {
    let temp_dir = std::env::temp_dir().join(format!("citelens-test-{}", uuid::Uuid::new_v4()));
    let mut store = WorkspaceStore::open(&temp_dir);
    let art = sample_article();

    let bookmarked = store.toggle_bookmark(&art, art.matched_question.clone());
    assert!(bookmarked);
    assert!(store.is_bookmarked(&art.id));

    let proj = store.create_project(
        "Metabolic Thesis".to_string(),
        "RCTs on fasting".to_string(),
        "#0D9488".to_string(),
        vec!["Clinical Trials".to_string(), "Mechanisms".to_string()],
    );
    store.assign_journal_to_project(&proj.id, &art, Some("Clinical Trials"));

    let hl = store.add_highlight(
        &art,
        "Time-restricted intermittent fasting significantly improved insulin sensitivity by 24%."
            .to_string(),
        HighlightColor::Answer,
        "Primary RCT effect size".to_string(),
        art.matched_question.clone(),
    );
    assert_eq!(hl.color, HighlightColor::Answer);

    // Reload fresh from disk to verify atomic persistence
    let reloaded = WorkspaceStore::open(&temp_dir);
    assert!(reloaded.is_bookmarked(&art.id));
    assert_eq!(reloaded.highlights_for_journal(&art.id).len(), 1);
    assert!(reloaded.project_ids_for_journal(&art.id).contains(&proj.id));

    // Verify citations & project report export
    let apa = format_apa_citation(&art);
    assert!(apa.contains("Vance, E."));
    assert!(apa.contains("(2024)"));
    assert!(format_bibtex_citation(&art).contains("@article{"));
    assert!(format_ris_citation(&art).contains("TY  - JOUR"));

    let hl_refs = reloaded.highlights_for_journal(&art.id);
    let md = build_project_markdown_report(
        &proj,
        &[ProjectExportEntry {
            article: &art,
            sub_category: "Clinical Trials",
            highlights: hl_refs,
            question_context: art.matched_question.as_deref(),
            notes: Some("Core paper"),
        }],
    );
    assert!(md.contains("# Metabolic Thesis"));
    assert!(md.contains("Primary RCT effect size"));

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
#[ignore = "Requires live internet access to scholarly APIs"]
fn live_federated_search_and_unpaywall_smoke_test() {
    let settings = AccessSettings::default();
    let filters = citelens::models::SearchFilters::default();
    let resp = citelens::search::run_federated_scholarly_search(
        "How does intermittent fasting affect insulin sensitivity in adults?",
        &filters,
        &settings,
        &[],
    );
    println!(
        "Live search returned {} results in {} ms; stats: {:?}",
        resp.results.len(),
        resp.took_ms,
        resp.source_stats
    );
    assert!(!resp.results.is_empty(), "Expected live scholarly results");
    let with_highlights = resp
        .results
        .iter()
        .filter(|a| !a.auto_highlights.is_empty())
        .count();
    println!("Results with auto-highlighted answers: {with_highlights}");
    assert!(with_highlights > 0, "Expected at least one auto-highlighted answer");

    if let Some(doi) = resp.results.iter().find_map(|a| a.doi.as_deref()) {
        let res = citelens::access::resolve_legitimate_journal_access(doi, &settings);
        println!("Unpaywall resolution for {doi}: {}", res.oa_status_label);
        assert!(!res.oa_status_label.is_empty());
    }
}

