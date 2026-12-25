use crate::models::AutoHighlightSpan;
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

const STOP_WORDS: &[&str] = &[
    "a", "an", "the", "and", "or", "but", "if", "then", "else", "when", "where", "why", "how",
    "what", "which", "who", "whom", "whose", "is", "are", "was", "were", "be", "been", "being",
    "have", "has", "had", "do", "does", "did", "can", "could", "should", "would", "may", "might",
    "must", "will", "shall", "of", "in", "on", "at", "to", "for", "with", "about", "against",
    "between", "into", "through", "during", "before", "after", "above", "below", "from", "up",
    "down", "out", "off", "over", "under", "again", "further", "once", "here", "there", "all",
    "any", "both", "each", "few", "more", "most", "other", "some", "such", "no", "nor", "not",
    "only", "own", "same", "so", "than", "too", "very", "just", "that", "this", "these", "those",
    "it", "its", "they", "them", "their", "we", "our", "you", "your", "i", "me", "my", "as", "by",
    "using", "used", "use", "study", "paper", "journal", "research", "question", "find",
    "explain", "tell", "show", "give", "need", "needed", "relates",
];

fn stop_word_set() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| STOP_WORDS.iter().copied().collect())
}

struct EvidenceCue {
    regex: Regex,
    label: &'static str,
    weight: f32,
}

fn evidence_cues() -> &'static Vec<EvidenceCue> {
    static CUES: OnceLock<Vec<EvidenceCue>> = OnceLock::new();
    CUES.get_or_init(|| {
        vec![
            EvidenceCue {
                regex: Regex::new(
                    r"(?i)\b(results?\s+(show|demonstrate|indicate|reveal|suggest|confirm)|we\s+found|findings?\s+(show|indicate|suggest|demonstrate))\b",
                )
                .unwrap(),
                label: "Empirical finding",
                weight: 1.55,
            },
            EvidenceCue {
                regex: Regex::new(
                    r"(?i)\b(conclude|conclusion|in\s+summary|overall|taken\s+together|therefore|thus)\b",
                )
                .unwrap(),
                label: "Conclusion",
                weight: 1.4,
            },
            EvidenceCue {
                regex: Regex::new(
                    r"(?i)\b(significantly|statistically|p\s*[<≤=]\s*0?\.\d+|ci\s*[:=]?\s*\d|odds\s+ratio|hazard\s+ratio|effect\s+size|meta-analysis)\b",
                )
                .unwrap(),
                label: "Statistical evidence",
                weight: 1.45,
            },
            EvidenceCue {
                regex: Regex::new(
                    r"(?i)\b(increas(ed|es|ing)|decreas(ed|es|ing)|reduc(ed|es|ing)|improv(ed|es|ing)|associat(ed|ion)|correlat(ed|ion)|caus(es|ed|al)|mediated\s+by|mechanism)\b",
                )
                .unwrap(),
                label: "Causal / directional effect",
                weight: 1.3,
            },
            EvidenceCue {
                regex: Regex::new(r"(?i)\b(\d+(?:\.\d+)?%|\d+(?:\.\d+)?-fold)\b").unwrap(),
                label: "Quantitative result",
                weight: 1.25,
            },
            EvidenceCue {
                regex: Regex::new(
                    r"(?i)\b(compared\s+(to|with)|versus|outperform(s|ed)?|higher\s+than|lower\s+than)\b",
                )
                .unwrap(),
                label: "Comparative evidence",
                weight: 1.2,
            },
        ]
    })
}

pub fn extract_question_keywords(question: &str) -> Vec<String> {
    let stop = stop_word_set();
    let cleaned: String = question
        .to_lowercase()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' {
                c
            } else {
                ' '
            }
        })
        .collect();

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for token in cleaned.split_whitespace() {
        let trimmed = token.trim_matches('-');
        if trimmed.len() >= 2 && !stop.contains(trimmed) && seen.insert(trimmed.to_string()) {
            out.push(trimmed.to_string());
            if out.len() >= 12 {
                break;
            }
        }
    }
    out
}

fn stem_lite(word: &str) -> String {
    let w = word.to_lowercase();
    if w.len() <= 4 {
        return w;
    }
    for suffix in [
        "ations", "ation", "ments", "ment", "ities", "ity", "ings", "ing", "ers", "ies", "ied",
        "es", "ed", "ly", "s",
    ] {
        if let Some(base) = w.strip_suffix(suffix) {
            if base.len() >= 3 {
                return base.to_string();
            }
        }
    }
    w
}

pub fn split_into_sentences(text: &str) -> Vec<String> {
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.is_empty() {
        return Vec::new();
    }

    static ABBR_RE: OnceLock<Regex> = OnceLock::new();
    let abbr_re = ABBR_RE.get_or_init(|| {
        Regex::new(r"(?i)\b(et\s+al|e\.g|i\.e|vs|Dr|Prof|Fig|Figs|No|Vol|Eq|Ref|al)\.").unwrap()
    });
    static DEC_RE: OnceLock<Regex> = OnceLock::new();
    let dec_re = DEC_RE.get_or_init(|| Regex::new(r"(\d)\.(\d)").unwrap());

    let protected = abbr_re.replace_all(&normalized, "${1}__DOT__");
    let protected = dec_re.replace_all(&protected, "${1}__DEC__${2}");

    let mut sentences = Vec::new();
    let mut start = 0usize;
    let bytes = protected.as_bytes();

    let mut i = 0usize;
    while i < bytes.len() {
        let b = bytes[i];
        if (b == b'.' || b == b'!' || b == b'?') && i + 2 < bytes.len() && bytes[i + 1] == b' ' {
            let next_char = protected[i + 2..].chars().next().unwrap_or(' ');
            if next_char.is_uppercase()
                || next_char.is_ascii_digit()
                || next_char == '"'
                || next_char == '\''
                || next_char == '('
            {
                let segment = protected[start..=i]
                    .replace("__DOT__", ".")
                    .replace("__DEC__", ".")
                    .trim()
                    .to_string();
                if !segment.is_empty() {
                    sentences.push(segment);
                }
                start = i + 2;
            }
        }
        i += 1;
    }

    if start < protected.len() {
        let tail = protected[start..]
            .replace("__DOT__", ".")
            .replace("__DEC__", ".")
            .trim()
            .to_string();
        if !tail.is_empty() {
            sentences.push(tail);
        }
    }

    sentences
}

pub fn compute_answer_highlights(
    question: &str,
    abstract_text: &str,
    max_highlights: usize,
) -> (Vec<AutoHighlightSpan>, u8) {
    let keywords = extract_question_keywords(question);
    let sentences = split_into_sentences(abstract_text);

    if keywords.is_empty() || sentences.is_empty() {
        return (Vec::new(), 0);
    }

    let kw_stems: Vec<(String, String)> = keywords
        .iter()
        .map(|k| (k.clone(), stem_lite(k)))
        .collect();
    let cues = evidence_cues();

    let mut scored: Vec<AutoHighlightSpan> = Vec::new();
    let total_sentences = sentences.len();

    for (idx, sentence) in sentences.iter().enumerate() {
        let lower = sentence.to_lowercase();
        let word_stems: HashSet<String> = lower
            .split(|c: char| !c.is_alphanumeric() && c != '-')
            .filter(|w| !w.is_empty())
            .map(stem_lite)
            .collect();

        let mut matched_terms = Vec::new();
        let mut term_score = 0.0f32;

        for (raw, stem) in &kw_stems {
            if lower.contains(raw.as_str()) {
                matched_terms.push(raw.clone());
                term_score += 2.2;
            } else if stem.len() >= 4 && word_stems.contains(stem) {
                matched_terms.push(raw.clone());
                term_score += 1.5;
            }
        }

        if matched_terms.is_empty() {
            continue;
        }

        let mut best_cue_label: Option<&'static str> = None;
        let mut cue_multiplier = 1.0f32;
        for cue in cues {
            if cue.regex.is_match(sentence) && cue.weight > cue_multiplier {
                cue_multiplier = cue.weight;
                best_cue_label = Some(cue.label);
            }
        }

        let position_ratio = if total_sentences > 1 {
            idx as f32 / (total_sentences - 1) as f32
        } else {
            0.5
        };
        let position_boost = if position_ratio >= 0.45 { 1.18 } else { 1.0 };
        let length_factor = if (45..=420).contains(&sentence.len()) {
            1.1
        } else {
            0.92
        };
        let denom = keywords.len().clamp(1, 6) as f32;
        let coverage_bonus = (matched_terms.len() as f32 / denom) * 3.0;

        let final_score =
            ((term_score + coverage_bonus) * cue_multiplier * position_boost * length_factor * 100.0)
                .round()
                / 100.0;

        let lead = if let Some(label) = best_cue_label {
            label
        } else if position_ratio >= 0.65 {
            "Key takeaway"
        } else {
            "Relevant passage"
        };

        let sample_terms: Vec<&str> = matched_terms.iter().take(4).map(String::as_str).collect();
        let reason = format!("{lead} — matches {}", sample_terms.join(", "));

        scored.push(AutoHighlightSpan {
            sentence_index: idx,
            text: sentence.clone(),
            score: final_score,
            matched_terms,
            reason,
        });
    }

    scored.sort_by(|a, b| b.score.total_cmp(&a.score));
    let answer_match_score = scored
        .first()
        .map(|top| (top.score * 10.0).round().clamp(0.0, 100.0) as u8)
        .unwrap_or(0);

    let mut top: Vec<AutoHighlightSpan> = scored.into_iter().take(max_highlights).collect();
    top.sort_by_key(|h| h.sentence_index);

    (top, answer_match_score)
}

pub fn strip_html_and_jats(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let tag_re = TAG_RE.get_or_init(|| Regex::new(r"<[^>]+>").unwrap());
    let no_tags = tag_re.replace_all(raw, " ");
    let decoded = no_tags
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    decoded.split_whitespace().collect::<Vec<_>>().join(" ")
}
