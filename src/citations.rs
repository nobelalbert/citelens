use crate::models::{JournalArticle, ProjectCategory, UserHighlight};
use chrono::Utc;
use std::collections::BTreeMap;

fn format_authors_apa(authors: &[String]) -> String {
    if authors.is_empty() {
        return "Unknown Author".to_string();
    }
    let formatted: Vec<String> = authors
        .iter()
        .take(6)
        .map(|full| {
            let parts: Vec<&str> = full.split_whitespace().collect();
            if parts.len() <= 1 {
                return full.trim().to_string();
            }
            let last = parts[parts.len() - 1];
            let initials: Vec<String> = parts[..parts.len() - 1]
                .iter()
                .filter_map(|p| p.chars().next())
                .map(|c| format!("{}.", c.to_uppercase()))
                .collect();
            format!("{}, {}", last, initials.join(" "))
        })
        .collect();

    if authors.len() > 6 {
        return format!("{}, ... {}", formatted.join(", "), authors[authors.len() - 1]);
    }
    if formatted.len() == 1 {
        return formatted[0].clone();
    }
    format!(
        "{}, & {}",
        formatted[..formatted.len() - 1].join(", "),
        formatted[formatted.len() - 1]
    )
}

pub fn format_apa_citation(article: &JournalArticle) -> String {
    let authors = format_authors_apa(&article.authors);
    let year = article
        .year
        .map(|y| format!("({y})"))
        .unwrap_or_else(|| "(n.d.)".to_string());
    let venue = if article.journal_name.is_empty() {
        String::new()
    } else {
        format!(" {}.", article.journal_name)
    };
    let link = if let Some(doi) = &article.doi {
        format!(" https://doi.org/{doi}")
    } else if let Some(url) = &article.url {
        format!(" {url}")
    } else {
        String::new()
    };

    format!("{authors} {year}. {}.{venue}{link}", article.title.trim_end_matches('.'))
}

pub fn format_bibtex_citation(article: &JournalArticle) -> String {
    let first_author = article
        .authors
        .first()
        .and_then(|a| a.split_whitespace().last())
        .map(|s| {
            s.chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
                .to_lowercase()
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "ref".to_string());

    let year = article
        .year
        .map(|y| y.to_string())
        .unwrap_or_else(|| "nd".to_string());

    let title_word = article
        .title
        .split_whitespace()
        .find(|w| w.len() > 3)
        .map(|s| {
            s.chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
                .to_lowercase()
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "work".to_string());

    let key = format!("{first_author}{year}{title_word}");
    let clean = |s: &str| s.replace('{', "").replace('}', "");

    let mut fields = vec![
        format!("  title = {{{}}}", clean(&article.title)),
        format!(
            "  author = {{{}}}",
            clean(&if article.authors.is_empty() {
                "Unknown".to_string()
            } else {
                article.authors.join(" and ")
            })
        ),
    ];
    if !article.journal_name.is_empty() {
        fields.push(format!("  journal = {{{}}}", clean(&article.journal_name)));
    }
    if let Some(pub_name) = &article.publisher {
        if !pub_name.is_empty() {
            fields.push(format!("  publisher = {{{}}}", clean(pub_name)));
        }
    }
    if let Some(y) = article.year {
        fields.push(format!("  year = {{{y}}}"));
    }
    if let Some(doi) = &article.doi {
        fields.push(format!("  doi = {{{}}}", clean(doi)));
    }
    if let Some(url) = &article.url {
        fields.push(format!("  url = {{{}}}", clean(url)));
    }

    format!("@article{{{key},\n{}\n}}", fields.join(",\n"))
}

pub fn format_ris_citation(article: &JournalArticle) -> String {
    let mut lines = vec!["TY  - JOUR".to_string(), format!("TI  - {}", article.title)];
    for author in &article.authors {
        lines.push(format!("AU  - {author}"));
    }
    if !article.journal_name.is_empty() {
        lines.push(format!("JO  - {}", article.journal_name));
    }
    if let Some(pub_name) = &article.publisher {
        lines.push(format!("PB  - {pub_name}"));
    }
    if let Some(y) = article.year {
        lines.push(format!("PY  - {y}"));
    }
    if let Some(doi) = &article.doi {
        lines.push(format!("DO  - {doi}"));
    }
    if let Some(url) = &article.url {
        lines.push(format!("UR  - {url}"));
    }
    if !article.abstract_text.is_empty() {
        let single_line = article
            .abstract_text
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        lines.push(format!("AB  - {single_line}"));
    }
    lines.push("ER  - ".to_string());
    lines.join("\n")
}

pub struct ProjectExportEntry<'a> {
    pub article: &'a JournalArticle,
    pub sub_category: &'a str,
    pub highlights: Vec<&'a UserHighlight>,
    pub question_context: Option<&'a str>,
    pub notes: Option<&'a str>,
}

pub fn build_project_markdown_report(
    project: &ProjectCategory,
    entries: &[ProjectExportEntry<'_>],
) -> String {
    let mut lines = vec![
        format!("# {}", project.name),
        String::new(),
        if project.description.is_empty() {
            "_No project description provided._".to_string()
        } else {
            project.description.clone()
        },
        String::new(),
        format!("- **Status**: {}", project.status.label()),
        format!("- **References**: {}", entries.len()),
        format!("- **Exported**: {}", Utc::now().to_rfc3339()),
        String::new(),
    ];

    let mut grouped: BTreeMap<&str, Vec<&ProjectExportEntry<'_>>> = BTreeMap::new();
    for entry in entries {
        let cat = if entry.sub_category.is_empty() {
            "General"
        } else {
            entry.sub_category
        };
        grouped.entry(cat).or_default().push(entry);
    }

    for (cat, items) in grouped {
        lines.push(format!("## {cat}"));
        lines.push(String::new());
        for item in items {
            lines.push(format!("### {}", item.article.title));
            lines.push(format!(
                "- **Citation (APA)**: {}",
                format_apa_citation(item.article)
            ));
            if let Some(q) = item.question_context {
                if !q.is_empty() {
                    lines.push(format!("- **Research Question**: {q}"));
                }
            }
            if !item.article.auto_highlights.is_empty() {
                lines.push("- **Auto-Highlighted Answer**:".to_string());
                for ah in item.article.auto_highlights.iter().take(2) {
                    lines.push(format!("  > \"{}\" _({})_", ah.text, ah.reason));
                }
            }
            if !item.highlights.is_empty() {
                lines.push("- **Saved Highlights**:".to_string());
                for h in &item.highlights {
                    let note_part = if h.note.is_empty() {
                        String::new()
                    } else {
                        format!(" — {}", h.note)
                    };
                    lines.push(format!(
                        "  - **[{}]** \"{}\"{}",
                        h.color.label().to_uppercase(),
                        h.text,
                        note_part
                    ));
                }
            }
            if let Some(notes) = item.notes {
                if !notes.is_empty() {
                    lines.push(format!("- **Notes**: {notes}"));
                }
            }
            lines.push(String::new());
        }
    }

    lines.join("\n")
}
