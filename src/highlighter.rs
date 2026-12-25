use crate::models::AutoHighlightSpan;
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

/// Comprehensive English + Indonesian stopwords (grammatical words, particles,
/// pronouns, conjunctions, and generic conversational fillers).
const STOP_WORDS: &[&str] = &[
    // English stopwords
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
    // Indonesian stopwords
    "dan", "nya", "yang", "di", "ke", "dari", "untuk", "pada", "dengan", "adalah", "ini", "itu",
    "atau", "sebagai", "dalam", "oleh", "akan", "juga", "dapat", "bisa", "tidak", "ada", "apa",
    "bagaimana", "mengapa", "kenapa", "siapa", "kapan", "dimana", "berapa", "tentang", "mengenai",
    "seperti", "antara", "terhadap", "melalui", "secara", "lebih", "sangat", "telah", "sudah",
    "masih", "hanya", "serta", "karena", "sehingga", "namun", "tetapi", "bila", "jika", "agar",
    "supaya", "berbagai", "para", "suatu", "sebuah", "tersebut", "lain", "lainnya", "satu", "dua",
    "tiga", "empat", "lima", "merupakan", "yaitu", "yakni", "ialah", "jadi", "menjadi", "bagi",
    "atas", "bawah", "hingga", "sampai", "ketika", "saat", "saya", "aku", "kamu", "anda", "kita",
    "kami", "mereka", "dia", "ia", "beliau", "terdiri", "beberapa", "semua", "seluruh", "setiap",
    "tiap", "banyak", "sedikit", "paling", "pun", "lah", "kah", "saja", "bahwa", "tapi", "kalau",
    "walaupun", "meskipun", "sedangkan", "sementara", "kecuali", "tanpa", "selain", "sebenarnya",
    "dimaksud", "disebut", "jelaskan", "sebutkan", "uraikan", "tolong", "carikan", "cari",
];

/// Generic meta-question words (Indonesian + English) that describe the *intent*
/// of the question rather than the *domain subject*.
const META_QUESTION_WORDS: &[&str] = &[
    // Indonesian meta-question words
    "definisi",
    "pengertian",
    "arti",
    "makna",
    "konsep",
    "jenis",
    "jenis-jenis",
    "macam",
    "macam-macam",
    "bentuk",
    "bentuk-bentuk",
    "tipe",
    "tipe-tipe",
    "kategori",
    "klasifikasi",
    "contoh",
    "contoh-contoh",
    "penjelasan",
    "fungsi",
    "tujuan",
    "manfaat",
    "faktor",
    "faktor-faktor",
    "dampak",
    "pengaruh",
    "analisis",
    "kajian",
    "studi",
    "penelitian",
    "jurnal",
    "artikel",
    "ciri",
    "ciri-ciri",
    "karakteristik",
    "perbedaan",
    "perbandingan",
    "kelebihan",
    "kekurangan",
    "mekanisme",
    "penyebab",
    "tahapan",
    "langkah",
    "cara",
    "prinsip",
    "syarat",
    // English meta-question words
    "definition",
    "define",
    "meaning",
    "types",
    "type",
    "kinds",
    "kind",
    "forms",
    "form",
    "examples",
    "example",
    "overview",
    "introduction",
    "concept",
    "concepts",
    "classification",
    "categories",
    "category",
    "analysis",
    "review",
    "effects",
    "effect",
    "impact",
    "impacts",
    "affect",
    "affects",
    "influence",
    "role",
    "roles",
    "comparison",
    "compare",
    "difference",
    "differences",
    "characteristics",
    "advantages",
    "disadvantages",
    "mechanism",
    "mechanisms",
    "causes",
    "cause",
];

/// Broad generic domain modifiers that are real content words when paired with
/// a distinctive subject term (e.g. "kerja assembly"), but too vague to qualify
/// an article or sentence on their own.
const BROAD_GENERIC_TERMS: &[&str] = &[
    // Indonesian broad modifiers
    "kerja",
    "pekerjaan",
    "proses",
    "sistem",
    "metode",
    "model",
    "teknik",
    "teknologi",
    "alat",
    "bahan",
    "mesin",
    "industri",
    "manajemen",
    "strategi",
    "data",
    "informasi",
    "program",
    "aplikasi",
    "hasil",
    "tingkat",
    "nilai",
    "kualitas",
    "kinerja",
    "manusia",
    "orang",
    "aktivitas",
    "kegiatan",
    "operasi",
    "produk",
    "bidang",
    "dunia",
    "dasar",
    "umum",
    // English broad modifiers
    "work",
    "working",
    "system",
    "systems",
    "method",
    "methods",
    "model",
    "models",
    "process",
    "processes",
    "technique",
    "techniques",
    "technology",
    "tool",
    "tools",
    "material",
    "materials",
    "machine",
    "machines",
    "industry",
    "industrial",
    "management",
    "strategy",
    "data",
    "information",
    "program",
    "application",
    "result",
    "results",
    "level",
    "levels",
    "value",
    "quality",
    "performance",
    "human",
    "humans",
    "adults",
    "people",
    "patient",
    "patients",
    "operation",
    "operations",
    "product",
    "products",
    "general",
    "basic",
];

const INDONESIAN_LANGUAGE_MARKERS: &[&str] = &[
    "dan", "nya", "yang", "dari", "untuk", "pada", "dengan", "adalah", "dalam", "definisi",
    "pengertian", "jenis", "jenis-jenis", "macam", "macam-macam", "bentuk", "bentuk-bentuk",
    "kerja", "bagaimana", "mengapa", "apa", "tentang", "mengenai", "merupakan", "terdiri",
    "perakitan", "permesinan", "pemesinan", "pengelasan", "pembubutan", "bubut", "pengecoran",
    "frais", "pengeboran", "manufaktur", "produksi", "perencanaan", "pengendalian", "praktikum",
    "alat", "kelistrikan", "termodinamika", "puasa", "sensitivitas", "pembelajaran",
    "kecerdasan", "energi", "limbah", "ergonomi", "otomasi", "robotika", "pengaruh", "dampak",
    "contoh", "fungsi", "tujuan", "manfaat", "perbedaan", "faktor", "analisis", "kajian",
];

fn stop_word_set() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| STOP_WORDS.iter().copied().collect())
}

fn meta_word_set() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| META_QUESTION_WORDS.iter().copied().collect())
}

fn broad_term_set() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| BROAD_GENERIC_TERMS.iter().copied().collect())
}

fn indonesian_marker_set() -> &'static HashSet<&'static str> {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| INDONESIAN_LANGUAGE_MARKERS.iter().copied().collect())
}

pub fn is_broad_generic_term(term: &str) -> bool {
    broad_term_set().contains(term.to_lowercase().as_str())
}

/// Structured analysis of a user's natural-language research question (English,
/// Indonesian, or bilingual).
#[derive(Debug, Clone)]
pub struct QuestionContext {
    /// Specific subject terms from the question (excluding stopwords AND meta-question words).
    pub core_terms: Vec<String>,
    /// Contiguous multi-word subject phrases extracted from the question (e.g. "kerja assembly", "intermittent fasting").
    pub subject_phrases: Vec<String>,
    /// Contextually related scholarly domain keywords (e.g. bilingual engineering/science expansions).
    pub expanded_domain_terms: Vec<String>,
    /// Detected question intents: "definition", "types", "mechanism", "comparison", "effect".
    pub intent_terms: Vec<String>,
    /// Focused, high-signal query string combining core subject & domain context (without stopwords/meta noise).
    pub search_query: String,
    /// Optional native-language focused query for bilingual searches so local/Indonesian papers can also be retrieved.
    pub bilingual_native_query: Option<String>,
}

impl QuestionContext {
    /// Core terms that are distinctive to the domain (excluding broad modifiers like "kerja", "system", "model").
    /// Falls back to `core_terms` if every core term is broad.
    pub fn distinctive_core_terms(&self) -> Vec<String> {
        let distinctive: Vec<String> = self
            .core_terms
            .iter()
            .filter(|t| !is_broad_generic_term(t))
            .cloned()
            .collect();
        if distinctive.is_empty() {
            self.core_terms.clone()
        } else {
            distinctive
        }
    }

    /// True if the question has at least one distinctive (non-broad) core term.
    pub fn has_distinctive_core_terms(&self) -> bool {
        self.core_terms.iter().any(|t| !is_broad_generic_term(t))
    }

    /// Broad generic core terms that appeared in the question (e.g. "kerja", "adults").
    pub fn broad_core_terms(&self) -> Vec<String> {
        self.core_terms
            .iter()
            .filter(|t| is_broad_generic_term(t))
            .cloned()
            .collect()
    }
}

/// Normalize Indonesian possessive suffixes (`-nya`) and reduplications (`jenis-jenis` -> `jenis`,
/// `jenis-jenisnya` -> `jenis`). Preserves normal English hyphenated compounds like `time-restricted`.
fn normalize_token(raw: &str) -> String {
    let trimmed = raw.trim_matches('-');
    if trimmed.is_empty() {
        return String::new();
    }

    // Handle hyphenated forms (e.g. "jenis-jenis", "jenis-jenisnya", "macam-macamnya")
    if let Some((left, right)) = trimmed.split_once('-') {
        if !left.is_empty() && !right.is_empty() && !right.contains('-') {
            let right_no_nya = if right.len() >= 5 {
                right.strip_suffix("nya").unwrap_or(right)
            } else {
                right
            };
            if left == right_no_nya && left.len() >= 2 {
                return left.to_string();
            }
            if right.len() >= 6 && right_no_nya.len() < right.len() {
                return format!("{left}-{right_no_nya}");
            }
        }
        return trimmed.to_string();
    }

    // Keep exact stopwords / meta words untouched
    if stop_word_set().contains(trimmed) || meta_word_set().contains(trimmed) {
        return trimmed.to_string();
    }

    // Strip Indonesian possessive suffix "-nya" (e.g. "prosesnya" -> "proses", "jenisnya" -> "jenis")
    if trimmed.len() >= 6 {
        if let Some(base) = trimmed.strip_suffix("nya") {
            if base.len() >= 3 {
                return base.to_string();
            }
        }
    }

    trimmed.to_string()
}

fn push_unique(vec: &mut Vec<String>, val: impl Into<String>) {
    let s = val.into();
    if !s.is_empty() && !vec.iter().any(|existing| existing == &s) {
        vec.push(s);
    }
}

fn detect_intents(question_lower: &str, normalized_tokens: &[String]) -> Vec<String> {
    let mut intents = Vec::new();

    if question_lower.contains("what is ")
        || question_lower.contains("what are ")
        || question_lower.contains("apa itu")
        || question_lower.contains("apa yang dimaksud")
    {
        push_unique(&mut intents, "definition");
    }
    if question_lower.contains("cara kerja")
        || question_lower.contains("prinsip kerja")
        || question_lower.contains("working principle")
        || question_lower.contains("how does")
        || question_lower.contains("how do")
    {
        push_unique(&mut intents, "mechanism");
    }
    if question_lower.contains("compared to")
        || question_lower.contains("compared with")
        || question_lower.contains("dibandingkan dengan")
    {
        push_unique(&mut intents, "comparison");
    }

    for tok in normalized_tokens {
        match tok.as_str() {
            "definisi" | "pengertian" | "arti" | "makna" | "konsep" | "definition" | "define"
            | "meaning" | "concept" | "concepts" | "overview" | "introduction" => {
                push_unique(&mut intents, "definition");
            }
            "jenis" | "jenis-jenis" | "macam" | "macam-macam" | "bentuk" | "bentuk-bentuk"
            | "tipe" | "tipe-tipe" | "kategori" | "klasifikasi" | "contoh" | "contoh-contoh"
            | "types" | "type" | "kinds" | "kind" | "forms" | "form" | "categories"
            | "category" | "classification" | "examples" | "example" => {
                push_unique(&mut intents, "types");
            }
            "bagaimana" | "how" | "mekanisme" | "mechanism" | "mechanisms" | "tahapan"
            | "langkah" | "cara" | "prinsip" => {
                push_unique(&mut intents, "mechanism");
            }
            "perbedaan" | "perbandingan" | "bandingkan" | "compare" | "comparison"
            | "difference" | "differences" | "vs" | "versus" | "kelebihan" | "kekurangan"
            | "advantages" | "disadvantages" => {
                push_unique(&mut intents, "comparison");
            }
            "pengaruh" | "dampak" | "efek" | "akibat" | "manfaat" | "faktor" | "faktor-faktor"
            | "penyebab" | "affect" | "affects" | "effect" | "effects" | "impact" | "impacts"
            | "influence" | "cause" | "causes" | "benefit" | "benefits" => {
                push_unique(&mut intents, "effect");
            }
            _ => {}
        }
    }

    intents
}

fn contains_phrase(padded: &str, phrase: &str) -> bool {
    padded.contains(&format!(" {phrase} "))
}

/// Analyze a user's question into core domain subjects, contiguous phrases,
/// bilingual/domain scholarly expansions, question intents, and a focused search query.
pub fn analyze_question_context(question: &str) -> QuestionContext {
    let stop = stop_word_set();
    let meta = meta_word_set();
    let id_markers = indonesian_marker_set();

    let question_lower = question.to_lowercase();

    // Split into punctuation-delimited clauses so phrases don't cross commas or question marks.
    let mut core_terms: Vec<String> = Vec::new();
    let mut subject_phrases: Vec<String> = Vec::new();
    let mut all_normalized: Vec<String> = Vec::new();
    let mut is_indonesian_context = false;

    for clause in question_lower.split(|c: char| matches!(c, ',' | '.' | '?' | '!' | ';' | ':' | '(' | ')' | '/' | '"' | '\'')) {
        let cleaned_clause: String = clause
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' {
                    c
                } else {
                    ' '
                }
            })
            .collect();

        let mut current_phrase: Vec<String> = Vec::new();

        for raw_tok in cleaned_clause.split_whitespace() {
            let trimmed = raw_tok.trim_matches('-');
            if trimmed.len() < 2 {
                if current_phrase.len() >= 2 {
                    push_unique(&mut subject_phrases, current_phrase.join(" "));
                }
                current_phrase.clear();
                continue;
            }

            if id_markers.contains(trimmed) {
                is_indonesian_context = true;
            }

            let norm = normalize_token(trimmed);
            if norm.len() < 2 {
                if current_phrase.len() >= 2 {
                    push_unique(&mut subject_phrases, current_phrase.join(" "));
                }
                current_phrase.clear();
                continue;
            }

            if id_markers.contains(norm.as_str()) {
                is_indonesian_context = true;
            }

            all_normalized.push(norm.clone());

            let is_stop = stop.contains(trimmed) || stop.contains(norm.as_str());
            let is_meta = meta.contains(trimmed) || meta.contains(norm.as_str());

            if is_stop || is_meta {
                if current_phrase.len() >= 2 {
                    if current_phrase.len() <= 4 {
                        push_unique(&mut subject_phrases, current_phrase.join(" "));
                    } else {
                        for win in current_phrase.windows(2) {
                            push_unique(&mut subject_phrases, win.join(" "));
                        }
                    }
                }
                current_phrase.clear();
            } else {
                if core_terms.len() < 12 {
                    push_unique(&mut core_terms, norm.clone());
                }
                current_phrase.push(norm);
            }
        }

        if current_phrase.len() >= 2 {
            if current_phrase.len() <= 4 {
                push_unique(&mut subject_phrases, current_phrase.join(" "));
            } else {
                for win in current_phrase.windows(2) {
                    push_unique(&mut subject_phrases, win.join(" "));
                }
            }
        }
    }

    let intent_terms = detect_intents(&question_lower, &all_normalized);

    // Build normalized padded string and token set for domain expansion matching
    let norm_padded = format!(" {} ", all_normalized.join(" "));
    let norm_set: HashSet<&str> = all_normalized.iter().map(String::as_str).collect();

    let mut expanded_domain_terms: Vec<String> = Vec::new();
    let mut english_query_expansions: Vec<String> = Vec::new();
    let mut translated_id_terms: HashSet<&'static str> = HashSet::new();

    let mut add_expansions = |terms: &[&str], english_for_query: &[&str]| {
        for &t in terms {
            push_unique(&mut expanded_domain_terms, t);
        }
        for &e in english_for_query {
            push_unique(&mut english_query_expansions, e);
        }
    };

    // Context-aware disambiguation for "assembly"
    if norm_set.contains("assembly") {
        let is_bio_context = [
            "genome",
            "genom",
            "dna",
            "rna",
            "transcriptome",
            "sequence",
            "sequencing",
            "metagenome",
            "contig",
            "protein",
            "viral",
            "virus",
            "molecular",
            "supramolecular",
            "self-assembly",
        ]
        .iter()
        .any(|t| norm_set.contains(t));

        let is_cs_context = [
            "language",
            "bahasa",
            "x86",
            "arm",
            "cpu",
            "register",
            "compiler",
            "opcode",
            "microprocessor",
            "mikroprosesor",
            "webassembly",
            "wasm",
            "pemrograman",
            "programming",
        ]
        .iter()
        .any(|t| norm_set.contains(t));

        let is_manufacturing_context = contains_phrase(&norm_padded, "kerja assembly")
            || [
                "kerja",
                "proses",
                "mesin",
                "manufaktur",
                "perakitan",
                "produksi",
                "industri",
                "komponen",
                "mekanik",
                "bengkel",
                "pabrik",
                "lini",
                "line",
                "manufacturing",
                "mechanical",
                "machining",
                "otomotif",
                "automotive",
                "manual",
                "otomatis",
                "automated",
                "robotic",
            ]
            .iter()
            .any(|t| norm_set.contains(t))
            || (is_indonesian_context && !is_bio_context && !is_cs_context);

        if is_bio_context {
            add_expansions(
                &["genome assembly", "sequence assembly", "bioinformatics"],
                &["genome", "sequence"],
            );
        } else if is_cs_context {
            add_expansions(
                &["assembly language", "instruction set", "machine code"],
                &["language", "instruction"],
            );
        } else if is_manufacturing_context {
            translated_id_terms.insert("kerja");
            add_expansions(
                &[
                    "manufacturing",
                    "machining",
                    "assembly line",
                    "mechanical assembly",
                    "production",
                    "perakitan",
                ],
                &["manufacturing", "mechanical", "production"],
            );
        }
    }

    // Context-aware disambiguation for "ppc" (Industrial Engineering: Production Planning and Control)
    if norm_set.contains("ppc") {
        let is_marketing_ppc = [
            "advertising",
            "ads",
            "marketing",
            "click",
            "pay-per-click",
            "seo",
            "sem",
            "campaign",
            "iklan",
            "pemasaran",
        ]
        .iter()
        .any(|t| norm_set.contains(t));

        let is_bio_med_ppc = [
            "parietal",
            "cortex",
            "pulmonary",
            "postoperative",
            "pancreatic",
            "clinical",
            "patient",
            "patients",
            "surgery",
            "brain",
            "neuron",
            "plant",
            "physiological",
        ]
        .iter()
        .any(|t| norm_set.contains(t));

        let is_ie_ppc = [
            "produksi",
            "perencanaan",
            "pengendalian",
            "praktikum",
            "manufaktur",
            "industri",
            "production",
            "planning",
            "inventory",
            "scheduling",
            "manufacturing",
            "mrp",
            "erp",
            "pabrik",
            "gudang",
            "persediaan",
            "penjadwalan",
            "kapasitas",
        ]
        .iter()
        .any(|t| norm_set.contains(t))
            || (is_indonesian_context && !is_marketing_ppc && !is_bio_med_ppc);

        if is_ie_ppc {
            translated_id_terms.insert("produksi");
            translated_id_terms.insert("perencanaan");
            translated_id_terms.insert("pengendalian");
            translated_id_terms.insert("praktikum");
            translated_id_terms.insert("manufaktur");
            translated_id_terms.insert("industri");
            add_expansions(
                &[
                    "production planning and control",
                    "production planning",
                    "inventory control",
                    "manufacturing",
                    "perencanaan dan pengendalian produksi",
                ],
                &["production", "planning", "control", "manufacturing"],
            );
        }
    }

    // Indonesian & bilingual scholarly domain expansions
    if norm_set.contains("perakitan") {
        translated_id_terms.insert("perakitan");
        add_expansions(
            &[
                "assembly",
                "manufacturing",
                "assembly line",
                "mechanical assembly",
                "production",
            ],
            &["assembly", "manufacturing", "mechanical"],
        );
    }
    if norm_set.contains("permesinan") || norm_set.contains("pemesinan") {
        translated_id_terms.insert("permesinan");
        translated_id_terms.insert("pemesinan");
        add_expansions(
            &["machining", "manufacturing", "metal cutting", "cnc"],
            &["machining", "manufacturing", "cutting"],
        );
    }
    if norm_set.contains("pengelasan")
        || contains_phrase(&norm_padded, "kerja las")
        || contains_phrase(&norm_padded, "proses las")
        || contains_phrase(&norm_padded, "teknik las")
    {
        translated_id_terms.insert("pengelasan");
        translated_id_terms.insert("las");
        translated_id_terms.insert("kerja");
        add_expansions(
            &["welding", "arc welding", "joining process", "metallurgy"],
            &["welding", "arc", "joining"],
        );
    }
    if (norm_set.contains("turning") && !contains_phrase(&norm_padded, "turning point"))
        || contains_phrase(&norm_padded, "kerja turning")
        || norm_set.contains("pembubutan")
        || norm_set.contains("bubut")
    {
        translated_id_terms.insert("pembubutan");
        translated_id_terms.insert("bubut");
        translated_id_terms.insert("kerja");
        translated_id_terms.insert("alat");
        let query_exp: &[&str] = if norm_set.contains("alat")
            || norm_set.contains("tool")
            || norm_set.contains("tools")
            || norm_set.contains("pahat")
        {
            &["turning", "lathe", "cutting", "tools", "machining"]
        } else {
            &["turning", "lathe", "machining", "cutting", "tools"]
        };
        add_expansions(
            &[
                "turning",
                "lathe",
                "cutting tools",
                "machining",
                "metal cutting",
                "pahat bubut",
            ],
            query_exp,
        );
    }
    if norm_set.contains("pengecoran") || contains_phrase(&norm_padded, "cor logam") {
        translated_id_terms.insert("pengecoran");
        translated_id_terms.insert("cor");
        add_expansions(
            &["casting", "foundry", "metal casting", "solidification"],
            &["casting", "metal", "foundry"],
        );
    }
    if norm_set.contains("milling")
        || contains_phrase(&norm_padded, "kerja milling")
        || norm_set.contains("frais")
        || norm_set.contains("pengefrais")
    {
        translated_id_terms.insert("frais");
        translated_id_terms.insert("pengefrais");
        translated_id_terms.insert("kerja");
        translated_id_terms.insert("alat");
        let query_exp: &[&str] = if norm_set.contains("alat")
            || norm_set.contains("tool")
            || norm_set.contains("tools")
            || norm_set.contains("pisau")
        {
            &["milling", "cutting", "tools", "machining", "cnc"]
        } else {
            &["milling", "machining", "cnc", "cutting", "tools"]
        };
        add_expansions(
            &["milling", "machining", "cutting tools", "cnc"],
            query_exp,
        );
    }
    if norm_set.contains("drilling")
        || contains_phrase(&norm_padded, "kerja drilling")
        || norm_set.contains("pengeboran")
        || contains_phrase(&norm_padded, "kerja bor")
    {
        translated_id_terms.insert("pengeboran");
        translated_id_terms.insert("bor");
        translated_id_terms.insert("kerja");
        translated_id_terms.insert("alat");
        add_expansions(
            &["drilling", "machining", "drill bit"],
            &["drilling", "machining", "drill", "bit"],
        );
    }
    if contains_phrase(&norm_padded, "kerja bangku") {
        translated_id_terms.insert("kerja");
        translated_id_terms.insert("bangku");
        add_expansions(
            &["bench work", "metalworking", "fitting", "hand tools", "machining"],
            &["metalworking", "fitting", "machining"],
        );
    }
    if contains_phrase(&norm_padded, "kerja plat") || contains_phrase(&norm_padded, "kerja pelat") {
        translated_id_terms.insert("kerja");
        translated_id_terms.insert("plat");
        translated_id_terms.insert("pelat");
        add_expansions(
            &["sheet metal", "metal forming", "fabrication", "bending"],
            &["sheet", "metal", "forming"],
        );
    }
    if norm_set.contains("manufaktur") {
        translated_id_terms.insert("manufaktur");
        add_expansions(
            &["manufacturing", "production engineering", "industrial engineering"],
            &["manufacturing", "production"],
        );
    }
    if norm_set.contains("otomotif") {
        translated_id_terms.insert("otomotif");
        add_expansions(&["automotive", "vehicle engineering"], &["automotive"]);
    }
    if norm_set.contains("kelistrikan")
        || contains_phrase(&norm_padded, "teknik listrik")
        || contains_phrase(&norm_padded, "sistem listrik")
    {
        translated_id_terms.insert("kelistrikan");
        translated_id_terms.insert("listrik");
        add_expansions(
            &["electrical", "electrical engineering", "power systems"],
            &["electrical", "power"],
        );
    }
    if norm_set.contains("termodinamika") {
        translated_id_terms.insert("termodinamika");
        add_expansions(
            &["thermodynamics", "heat transfer", "energy"],
            &["thermodynamics", "heat"],
        );
    }
    if contains_phrase(&norm_padded, "mekanika fluida") {
        translated_id_terms.insert("mekanika");
        translated_id_terms.insert("fluida");
        add_expansions(
            &["fluid mechanics", "hydrodynamics", "computational fluid dynamics"],
            &["fluid", "mechanics"],
        );
    }
    if contains_phrase(&norm_padded, "perpindahan panas") {
        translated_id_terms.insert("perpindahan");
        translated_id_terms.insert("panas");
        add_expansions(
            &["heat transfer", "thermal conductivity", "convection"],
            &["heat", "transfer", "thermal"],
        );
    }
    if norm_set.contains("korosi") {
        translated_id_terms.insert("korosi");
        add_expansions(
            &["corrosion", "metal degradation", "protective coating"],
            &["corrosion", "metal"],
        );
    }
    if norm_set.contains("polimer") {
        translated_id_terms.insert("polimer");
        add_expansions(
            &["polymer", "materials science", "macromolecules"],
            &["polymer", "materials"],
        );
    }
    if contains_phrase(&norm_padded, "puasa intermiten") {
        translated_id_terms.insert("puasa");
        translated_id_terms.insert("intermiten");
        add_expansions(
            &["intermittent fasting", "time-restricted eating", "metabolic health"],
            &["intermittent", "fasting"],
        );
    }
    if contains_phrase(&norm_padded, "sensitivitas insulin") {
        translated_id_terms.insert("sensitivitas");
        add_expansions(
            &["insulin sensitivity", "insulin resistance", "glucose metabolism"],
            &["insulin", "sensitivity"],
        );
    }
    if contains_phrase(&norm_padded, "pembelajaran mesin") {
        translated_id_terms.insert("pembelajaran");
        translated_id_terms.insert("mesin");
        add_expansions(
            &["machine learning", "deep learning", "neural networks"],
            &["machine", "learning"],
        );
    }
    if contains_phrase(&norm_padded, "kecerdasan buatan") {
        translated_id_terms.insert("kecerdasan");
        translated_id_terms.insert("buatan");
        add_expansions(
            &["artificial intelligence", "machine learning"],
            &["artificial", "intelligence"],
        );
    }
    if contains_phrase(&norm_padded, "energi terbarukan") {
        translated_id_terms.insert("energi");
        translated_id_terms.insert("terbarukan");
        add_expansions(
            &["renewable energy", "clean energy", "sustainability"],
            &["renewable", "energy"],
        );
    }
    if contains_phrase(&norm_padded, "pengolahan limbah") {
        translated_id_terms.insert("pengolahan");
        translated_id_terms.insert("limbah");
        add_expansions(
            &["wastewater treatment", "waste management", "environmental engineering"],
            &["wastewater", "treatment", "waste"],
        );
    }
    if norm_set.contains("ergonomi") {
        translated_id_terms.insert("ergonomi");
        add_expansions(
            &["ergonomics", "human factors", "occupational safety"],
            &["ergonomics", "human", "factors"],
        );
    }
    if contains_phrase(&norm_padded, "pengendalian kualitas")
        || contains_phrase(&norm_padded, "kontrol kualitas")
    {
        translated_id_terms.insert("pengendalian");
        translated_id_terms.insert("kontrol");
        translated_id_terms.insert("kualitas");
        add_expansions(
            &["quality control", "statistical process control", "six sigma"],
            &["quality", "control"],
        );
    }
    if contains_phrase(&norm_padded, "rantai pasok") {
        translated_id_terms.insert("rantai");
        translated_id_terms.insert("pasok");
        add_expansions(
            &["supply chain", "logistics", "operations management"],
            &["supply", "chain", "logistics"],
        );
    }
    if norm_set.contains("otomasi") {
        translated_id_terms.insert("otomasi");
        add_expansions(
            &["automation", "industrial robotics", "manufacturing"],
            &["automation", "industrial"],
        );
    }
    if norm_set.contains("robotika") {
        translated_id_terms.insert("robotika");
        add_expansions(
            &["robotics", "kinematics", "automation"],
            &["robotics", "automation"],
        );
    }
    if norm_set.contains("beton") {
        translated_id_terms.insert("beton");
        add_expansions(
            &["concrete", "structural engineering", "civil engineering"],
            &["concrete", "structural"],
        );
    }
    if contains_phrase(&norm_padded, "manajemen risiko") {
        translated_id_terms.insert("manajemen");
        translated_id_terms.insert("risiko");
        add_expansions(
            &["risk management", "risk assessment", "mitigation"],
            &["risk", "management"],
        );
    }

    // Build focused, high-signal search_query (NO stopwords, NO generic meta-words!)
    let mut query_words: Vec<String> = Vec::new();
    let has_bilingual_expansion = !english_query_expansions.is_empty();

    if has_bilingual_expansion {
        // Put distinctive non-translated core terms first (e.g. "assembly"),
        // then concise English domain context words (e.g. "manufacturing", "mechanical", "production").
        for term in &core_terms {
            let is_translated = translated_id_terms.contains(term.as_str());
            let is_id_broad = is_indonesian_context && is_broad_generic_term(term);
            if !is_translated && !is_id_broad {
                push_unique(&mut query_words, term.clone());
            }
        }
        for exp in &english_query_expansions {
            for w in exp.split_whitespace() {
                if query_words.len() < 5 {
                    push_unique(&mut query_words, w.to_string());
                }
            }
        }
    } else {
        // Pure English or non-expanded query: prioritize distinctive core terms, then remaining core terms.
        for term in &core_terms {
            if !is_broad_generic_term(term) && query_words.len() < 8 {
                push_unique(&mut query_words, term.clone());
            }
        }
        for term in &core_terms {
            if query_words.len() < 8 {
                push_unique(&mut query_words, term.clone());
            }
        }
    }

    let search_query = if query_words.is_empty() {
        question.trim().to_string()
    } else {
        query_words.join(" ")
    };

    // Build optional native-language focused query when Indonesian subject terms were expanded to English,
    // so Indonesian scholarly papers specifically on the core subject can also be found in parallel.
    let bilingual_native_query = if is_indonesian_context && has_bilingual_expansion && !core_terms.is_empty() {
        let mut native_terms: Vec<String> = core_terms.iter().take(4).cloned().collect();
        if expanded_domain_terms.iter().any(|t| t == "perakitan") {
            push_unique(&mut native_terms, "perakitan");
        }
        if expanded_domain_terms
            .iter()
            .any(|t| t == "perencanaan dan pengendalian produksi")
        {
            push_unique(&mut native_terms, "perencanaan");
            push_unique(&mut native_terms, "pengendalian");
            push_unique(&mut native_terms, "produksi");
        }
        if expanded_domain_terms.iter().any(|t| t == "pahat bubut")
            && !native_terms.iter().any(|t| t == "bubut" || t == "pembubutan")
        {
            push_unique(&mut native_terms, "bubut");
        }
        let q = native_terms.join(" ");
        if q != search_query && !q.is_empty() {
            Some(q)
        } else {
            None
        }
    } else {
        None
    };

    QuestionContext {
        core_terms,
        subject_phrases,
        expanded_domain_terms,
        intent_terms,
        search_query,
        bilingual_native_query,
    }
}

/// Returns clean core subject keywords from the user's question (excluding
/// English/Indonesian stopwords and generic meta-question words).
pub fn extract_question_keywords(question: &str) -> Vec<String> {
    let ctx = analyze_question_context(question);
    if !ctx.core_terms.is_empty() {
        return ctx.core_terms;
    }

    // Fallback if a user entered only meta-words: strip only stopwords.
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
    let mut out = Vec::new();
    for raw in cleaned.split_whitespace() {
        let norm = normalize_token(raw);
        if norm.len() >= 2 && !stop.contains(norm.as_str()) {
            push_unique(&mut out, norm);
            if out.len() >= 12 {
                break;
            }
        }
    }
    out
}

pub fn stem_word(word: &str) -> String {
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

/// Tokenize text into:
/// - a space-padded normalized lowercase string (for exact phrase matching),
/// - a set of exact lowercase tokens (including hyphen-split sub-tokens),
/// - a set of stemmed lowercase tokens.
pub fn tokenize_text(text: &str) -> (String, HashSet<String>, HashSet<String>) {
    let cleaned: String = text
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

    let mut words = Vec::new();
    let mut exact_set = HashSet::new();
    let mut stem_set = HashSet::new();

    for raw in cleaned.split_whitespace() {
        let trimmed = raw.trim_matches('-');
        if trimmed.is_empty() {
            continue;
        }
        words.push(trimmed.to_string());
        exact_set.insert(trimmed.to_string());
        stem_set.insert(stem_word(trimmed));

        let norm = normalize_token(trimmed);
        if !norm.is_empty() && norm != trimmed {
            exact_set.insert(norm.clone());
            stem_set.insert(stem_word(&norm));
        }

        if trimmed.contains('-') {
            for part in trimmed.split('-') {
                if part.len() >= 2 {
                    exact_set.insert(part.to_string());
                    stem_set.insert(stem_word(part));
                }
            }
        }
    }

    let padded = format!(" {} ", words.join(" "));
    (padded, exact_set, stem_set)
}

/// Check if a term (single word or multi-word phrase) matches tokenized text.
/// Returns `Some(true)` for exact token/phrase match, `Some(false)` for stem match, `None` for no match.
pub fn match_term_in_tokens(
    term: &str,
    padded: &str,
    exact_set: &HashSet<String>,
    stem_set: &HashSet<String>,
) -> Option<bool> {
    let lower = term.to_lowercase();
    if lower.contains(' ') {
        if contains_phrase(padded, &lower) {
            return Some(true);
        }
        return None;
    }

    if exact_set.contains(&lower) {
        return Some(true);
    }

    let stem = stem_word(&lower);
    if stem.len() >= 4 && stem_set.contains(&stem) {
        return Some(false);
    }

    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CueKind {
    Definition,
    Types,
    Empirical,
    Conclusion,
    Statistical,
    Causal,
    Quantitative,
    Comparative,
}

struct EvidenceCue {
    regex: Regex,
    label: &'static str,
    weight: f32,
    kind: CueKind,
}

fn evidence_cues() -> &'static Vec<EvidenceCue> {
    static CUES: OnceLock<Vec<EvidenceCue>> = OnceLock::new();
    CUES.get_or_init(|| {
        vec![
            EvidenceCue {
                regex: Regex::new(
                    r"(?i)\b(is\s+defined\s+as|defined\s+as|refers?\s+to|known\s+as|can\s+be\s+defined\s+as|didefinisikan\s+sebagai|pengertian|merupakan\s+(proses|suatu|kegiatan|metode|teknik|tahapan|sistem)|adalah\s+(proses|suatu|kegiatan|metode|teknik))\b",
                )
                .unwrap(),
                label: "Definition",
                weight: 1.4,
                kind: CueKind::Definition,
            },
            EvidenceCue {
                regex: Regex::new(
                    r"(?i)\b(classified\s+into|categorized\s+into|divided\s+into|consists?\s+of|comprises?|types?\s+of|kinds?\s+of|forms?\s+of|categories\s+of|main\s+types?|terdiri\s+(dari|atas)|meliputi|dibagi\s+menjadi|diklasifikasikan\s+(menjadi|ke\s+dalam)|digolongkan\s+menjadi)\b",
                )
                .unwrap(),
                label: "Classification / types",
                weight: 1.38,
                kind: CueKind::Types,
            },
            EvidenceCue {
                regex: Regex::new(
                    r"(?i)\b(results?\s+(show|demonstrate|indicate|reveal|suggest|confirm)|we\s+found|findings?\s+(show|indicate|suggest|demonstrate)|hasil\s+penelitian\s+menunjukkan|penelitian\s+ini\s+menunjukkan|hasil\s+menunjukkan|temuan\s+menunjukkan)\b",
                )
                .unwrap(),
                label: "Empirical finding",
                weight: 1.55,
                kind: CueKind::Empirical,
            },
            EvidenceCue {
                regex: Regex::new(
                    r"(?i)\b(conclude|conclusion|in\s+summary|overall|taken\s+together|therefore|thus|dapat\s+disimpulkan|kesimpulan(nya)?|oleh\s+karena\s+itu|dengan\s+demikian)\b",
                )
                .unwrap(),
                label: "Conclusion",
                weight: 1.4,
                kind: CueKind::Conclusion,
            },
            EvidenceCue {
                regex: Regex::new(
                    r"(?i)\b(significantly|statistically|p\s*[<≤=]\s*0?\.\d+|ci\s*[:=]?\s*\d|odds\s+ratio|hazard\s+ratio|effect\s+size|meta-analysis|secara\s+signifikan)\b",
                )
                .unwrap(),
                label: "Statistical evidence",
                weight: 1.45,
                kind: CueKind::Statistical,
            },
            EvidenceCue {
                regex: Regex::new(
                    r"(?i)\b(increas(ed|es|ing)|decreas(ed|es|ing)|reduc(ed|es|ing)|improv(ed|es|ing)|associat(ed|ion)|correlat(ed|ion)|caus(es|ed|al)|mediated\s+by|mechanism|meningkatkan|menurunkan|mengurangi|berpengaruh|mempengaruhi|berkorelasi)\b",
                )
                .unwrap(),
                label: "Causal / directional effect",
                weight: 1.3,
                kind: CueKind::Causal,
            },
            EvidenceCue {
                regex: Regex::new(r"(?i)\b(\d+(?:\.\d+)?%|\d+(?:\.\d+)?-fold)\b").unwrap(),
                label: "Quantitative result",
                weight: 1.25,
                kind: CueKind::Quantitative,
            },
            EvidenceCue {
                regex: Regex::new(
                    r"(?i)\b(compared\s+(to|with)|versus|outperform(s|ed)?|higher\s+than|lower\s+than|dibandingkan\s+dengan|lebih\s+tinggi\s+dari|lebih\s+rendah\s+dari)\b",
                )
                .unwrap(),
                label: "Comparative evidence",
                weight: 1.22,
                kind: CueKind::Comparative,
            },
        ]
    })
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
            if let Some(rest) = protected.get(i + 2..) {
                let next_char = rest.chars().next().unwrap_or(' ');
                if next_char.is_uppercase()
                    || next_char.is_ascii_digit()
                    || next_char == '"'
                    || next_char == '\''
                    || next_char == '('
                    || next_char == '“'
                    || next_char == '‘'
                {
                    if let Some(raw_seg) = protected.get(start..=i) {
                        let segment = raw_seg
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
            }
        }
        i += 1;
    }

    if let Some(raw_tail) = protected.get(start..) {
        let tail = raw_tail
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
    let ctx = analyze_question_context(question);
    let sentences = split_into_sentences(abstract_text);

    if (ctx.core_terms.is_empty() && ctx.expanded_domain_terms.is_empty()) || sentences.is_empty() {
        return (Vec::new(), 0);
    }

    let has_distinctive = ctx.has_distinctive_core_terms();
    let distinctive_terms: Vec<String> = if has_distinctive {
        ctx.distinctive_core_terms()
    } else {
        Vec::new()
    };
    let broad_terms: Vec<String> = if has_distinctive {
        ctx.broad_core_terms()
    } else {
        ctx.core_terms.clone()
    };

    let wants_def = ctx.intent_terms.iter().any(|i| i == "definition");
    let wants_types = ctx.intent_terms.iter().any(|i| i == "types");
    let wants_def_or_types = wants_def || wants_types;
    let wants_comparison = ctx.intent_terms.iter().any(|i| i == "comparison");
    let wants_effect = ctx.intent_terms.iter().any(|i| i == "effect");

    let cues = evidence_cues();
    let mut scored: Vec<AutoHighlightSpan> = Vec::new();
    let total_sentences = sentences.len();

    for (idx, sentence) in sentences.iter().enumerate() {
        let (padded, exact_set, stem_set) = tokenize_text(sentence);

        let mut matched_terms: Vec<String> = Vec::new();
        let mut term_score = 0.0f32;
        let mut distinctive_hits = 0usize;
        let mut phrase_hits = 0usize;
        let mut domain_hits = 0usize;
        let mut broad_hits = 0usize;

        // 1. Exact subject phrases (highest signal)
        for phrase in &ctx.subject_phrases {
            if contains_phrase(&padded, phrase) {
                phrase_hits += 1;
                term_score += 3.5;
                push_unique(&mut matched_terms, phrase.clone());
            }
        }

        // 2. Distinctive core subject terms
        for term in &distinctive_terms {
            if let Some(exact) = match_term_in_tokens(term, &padded, &exact_set, &stem_set) {
                distinctive_hits += 1;
                term_score += if exact { 2.6 } else { 1.8 };
                push_unique(&mut matched_terms, term.clone());
            }
        }

        // 3. Expanded domain terms
        for term in &ctx.expanded_domain_terms {
            if let Some(exact) = match_term_in_tokens(term, &padded, &exact_set, &stem_set) {
                domain_hits += 1;
                term_score += if exact { 2.0 } else { 1.35 };
                push_unique(&mut matched_terms, term.clone());
            }
        }

        // CRITICAL GATE:
        // If the question has distinctive core terms, subject phrases, or expanded domain terms,
        // the sentence MUST match at least one of those — NEVER highlight on broad filler words,
        // stopwords, or meta-question words alone!
        let has_specific_targets =
            !distinctive_terms.is_empty() || !ctx.expanded_domain_terms.is_empty();
        if has_specific_targets {
            if distinctive_hits == 0 && domain_hits == 0 && phrase_hits == 0 {
                continue;
            }
        }

        // 4. Broad generic terms (only add modest bonus after passing the core-subject gate,
        //    or act as primary match if the question contained ONLY broad terms).
        for term in &broad_terms {
            if let Some(exact) = match_term_in_tokens(term, &padded, &exact_set, &stem_set) {
                broad_hits += 1;
                term_score += if has_specific_targets {
                    if exact { 0.85 } else { 0.5 }
                } else if exact {
                    2.0
                } else {
                    1.3
                };
                if !has_specific_targets || matched_terms.len() < 4 {
                    push_unique(&mut matched_terms, term.clone());
                }
            }
        }

        if !has_specific_targets && broad_hits == 0 && phrase_hits == 0 {
            continue;
        }

        // 5. Intent-aware evidence & definition cue scoring
        let mut best_cue_label: Option<&'static str> = None;
        let mut cue_multiplier = 1.0f32;
        let mut matched_def_or_types_cue = false;

        for cue in cues {
            if cue.regex.is_match(sentence) {
                let effective_weight = match cue.kind {
                    CueKind::Definition => {
                        matched_def_or_types_cue = true;
                        if wants_def {
                            1.85
                        } else if wants_types {
                            1.65
                        } else {
                            cue.weight
                        }
                    }
                    CueKind::Types => {
                        matched_def_or_types_cue = true;
                        if wants_types {
                            1.85
                        } else if wants_def {
                            1.65
                        } else {
                            cue.weight
                        }
                    }
                    CueKind::Comparative if wants_comparison => cue.weight * 1.2,
                    CueKind::Causal if wants_effect => cue.weight * 1.12,
                    _ => cue.weight,
                };
                if effective_weight > cue_multiplier {
                    cue_multiplier = effective_weight;
                    best_cue_label = Some(cue.label);
                }
            }
        }

        let position_ratio = if total_sentences > 1 {
            idx as f32 / (total_sentences - 1) as f32
        } else {
            0.5
        };
        let position_boost = if wants_def_or_types && matched_def_or_types_cue {
            1.16
        } else if position_ratio >= 0.45 {
            1.18
        } else {
            1.0
        };

        let length_factor = if (45..=420).contains(&sentence.len()) {
            1.1
        } else {
            0.92
        };

        let target_count = if has_specific_targets {
            (distinctive_terms.len() + ctx.expanded_domain_terms.len().min(3)).clamp(1, 6) as f32
        } else {
            ctx.core_terms.len().clamp(1, 6) as f32
        };
        let core_match_count = (distinctive_hits + domain_hits.min(3) + phrase_hits) as f32;
        let coverage_bonus = (core_match_count.min(target_count) / target_count) * 3.0;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn analyzes_indonesian_kerja_assembly_question_cleanly() {
        let ctx = analyze_question_context("definisi kerja assembly dan jenis-jenis nya");
        assert!(ctx.core_terms.contains(&"assembly".to_string()));
        assert!(ctx.core_terms.contains(&"kerja".to_string()));
        assert!(!ctx.core_terms.contains(&"definisi".to_string()));
        assert!(!ctx.core_terms.contains(&"dan".to_string()));
        assert!(!ctx.core_terms.contains(&"nya".to_string()));
        assert!(!ctx.core_terms.contains(&"jenis".to_string()));
        assert!(!ctx.core_terms.contains(&"jenis-jenis".to_string()));

        assert!(ctx.subject_phrases.contains(&"kerja assembly".to_string()));
        assert!(ctx.expanded_domain_terms.contains(&"manufacturing".to_string()));
        assert!(ctx.expanded_domain_terms.contains(&"machining".to_string()));
        assert!(ctx.expanded_domain_terms.contains(&"perakitan".to_string()));
        assert!(ctx.intent_terms.contains(&"definition".to_string()));
        assert!(ctx.intent_terms.contains(&"types".to_string()));

        assert!(!ctx.search_query.contains("definisi"));
        assert!(!ctx.search_query.contains("dan"));
        assert!(!ctx.search_query.contains("nya"));
        assert!(!ctx.search_query.contains("jenis"));
        assert!(ctx.search_query.contains("assembly"));
        assert!(ctx.search_query.contains("manufacturing"));
    }

    #[test]
    fn strips_possessive_nya_and_reduplication() {
        let ctx = analyze_question_context("pengertian pengelasan dan jenis-jenisnya serta prosesnya");
        assert!(ctx.core_terms.contains(&"pengelasan".to_string()));
        assert!(ctx.core_terms.contains(&"proses".to_string()));
        assert!(!ctx.core_terms.iter().any(|t| t.contains("jenis")));
        assert!(!ctx.core_terms.iter().any(|t| t.contains("pengertian")));
        assert!(ctx.expanded_domain_terms.contains(&"welding".to_string()));
        assert!(ctx.intent_terms.contains(&"definition".to_string()));
        assert!(ctx.intent_terms.contains(&"types".to_string()));
    }

    #[test]
    fn rejects_irrelevant_corruption_and_hr_abstracts_in_highlighter() {
        let q = "definisi kerja assembly dan jenis-jenis nya";

        let corruption_abs = "Korupsi memiliki berbagai definisi dari sudut pandang hukum dan sosial. Analisis jenis dan bentuknya menunjukkan dampak signifikan terhadap ekonomi.";
        let (hl_corr, score_corr) = compute_answer_highlights(q, corruption_abs, 2);
        assert!(hl_corr.is_empty(), "Corruption paper must NOT be highlighted: {:?}", hl_corr);
        assert_eq!(score_corr, 0);

        let hr_abs = "Lingkungan kerja yang kondusif meningkatkan motivasi karyawan secara signifikan. Hasil penelitian menunjukkan budaya kerja berpengaruh terhadap kinerja.";
        let (hl_hr, score_hr) = compute_answer_highlights(q, hr_abs, 2);
        assert!(hl_hr.is_empty(), "HR paper matching only 'kerja' must NOT be highlighted: {:?}", hl_hr);
        assert_eq!(score_hr, 0);
    }

    #[test]
    fn highlights_mechanical_assembly_definition_and_types() {
        let q = "definisi kerja assembly dan jenis-jenis nya";
        let eng_abs = "Background: Modern factories rely on efficient production workflows. Mechanical assembly is defined as the process of joining individual components into a complete product. Industrial assembly systems are classified into manual assembly, semi-automated assembly, and fully automated assembly lines.";
        let (hl, score) = compute_answer_highlights(q, eng_abs, 2);
        assert_eq!(hl.len(), 2);
        assert!(score >= 60, "Expected high definition/types score, got {score}");
        assert!(hl.iter().any(|h| h.text.contains("is defined as")));
        assert!(hl.iter().any(|h| h.text.contains("classified into")));
        for span in &hl {
            assert!(!span.reason.contains(" dan"));
            assert!(!span.reason.contains(" nya"));
        }

        let id_abs = "Pendahuluan: Industri manufaktur berkembang pesat. Kerja assembly merupakan proses perakitan komponen mekanik menjadi satu kesatuan produk jadi. Proses perakitan terdiri dari perakitan manual dan perakitan otomatis.";
        let (hl_id, score_id) = compute_answer_highlights(q, id_abs, 2);
        assert!(!hl_id.is_empty());
        assert!(score_id >= 60);
        assert!(hl_id.iter().any(|h| h.text.contains("merupakan proses perakitan")));
    }

    #[test]
    fn disambiguates_genome_assembly_from_manufacturing() {
        let ctx = analyze_question_context("How does long-read genome assembly improve contig quality?");
        assert!(ctx.expanded_domain_terms.contains(&"genome assembly".to_string()));
        assert!(!ctx.expanded_domain_terms.contains(&"manufacturing".to_string()));
        assert!(!ctx.expanded_domain_terms.contains(&"machining".to_string()));
    }

    #[test]
    fn analyzes_indonesian_ppc_definition_question() {
        let ctx = analyze_question_context("Apa definisi dari ppc.");
        assert_eq!(ctx.core_terms, vec!["ppc".to_string()]);
        assert!(ctx.intent_terms.contains(&"definition".to_string()));
        assert!(ctx
            .expanded_domain_terms
            .contains(&"production planning and control".to_string()));
        assert!(ctx
            .expanded_domain_terms
            .contains(&"production planning".to_string()));
        assert!(ctx
            .expanded_domain_terms
            .contains(&"inventory control".to_string()));
        assert!(ctx
            .expanded_domain_terms
            .contains(&"manufacturing".to_string()));
        assert!(ctx
            .expanded_domain_terms
            .contains(&"perencanaan dan pengendalian produksi".to_string()));

        assert!(ctx.search_query.contains("production"));
        assert!(ctx.search_query.contains("planning"));
        assert!(ctx.search_query.contains("control"));
        assert!(!ctx.search_query.contains("apa"));
        assert!(!ctx.search_query.contains("definisi"));
        assert!(!ctx.search_query.contains("dari"));

        let native = ctx
            .bilingual_native_query
            .as_deref()
            .expect("expected Indonesian native query for PPC");
        assert!(native.contains("perencanaan"));
        assert!(native.contains("pengendalian"));
        assert!(native.contains("produksi"));

        let ie_abs = "Production planning and control (PPC) is defined as the coordination of manufacturing activities, inventory control, and production scheduling. Effective PPC reduces lead times and improves factory throughput.";
        let (hl, score) = compute_answer_highlights("Apa definisi dari ppc.", ie_abs, 2);
        assert!(!hl.is_empty());
        assert!(score >= 60, "Expected strong PPC highlight score, got {score}");
        assert!(hl.iter().any(|h| h.text.contains("is defined as")));
    }

    #[test]
    fn analyzes_indonesian_kerja_turning_tools_question() {
        let ctx = analyze_question_context("Jenis jenis alat di kerja turning");
        assert!(ctx.core_terms.contains(&"turning".to_string()));
        assert!(ctx.core_terms.contains(&"kerja".to_string()));
        assert!(ctx.core_terms.contains(&"alat".to_string()));
        assert!(!ctx.core_terms.contains(&"jenis".to_string()));
        assert!(!ctx.core_terms.contains(&"di".to_string()));

        assert!(ctx.intent_terms.contains(&"types".to_string()));
        assert!(ctx.subject_phrases.contains(&"kerja turning".to_string()));

        for expected in [
            "turning",
            "lathe",
            "cutting tools",
            "machining",
            "metal cutting",
            "pahat bubut",
        ] {
            assert!(
                ctx.expanded_domain_terms.contains(&expected.to_string()),
                "Missing expected expansion '{expected}' in {:?}",
                ctx.expanded_domain_terms
            );
        }

        assert!(ctx.search_query.contains("turning"));
        assert!(ctx.search_query.contains("lathe"));
        assert!(ctx.search_query.contains("cutting"));
        assert!(ctx.search_query.contains("tools"));
        assert!(!ctx.search_query.contains("jenis"));
        assert!(!ctx.search_query.contains("alat"));
        assert!(!ctx.search_query.contains("kerja"));
    }

    #[test]
    fn analyzes_milling_and_drilling_domain_expansions() {
        let milling_ctx = analyze_question_context("Jenis jenis alat di kerja milling");
        assert!(milling_ctx.core_terms.contains(&"milling".to_string()));
        for expected in ["milling", "machining", "cutting tools", "cnc"] {
            assert!(milling_ctx
                .expanded_domain_terms
                .contains(&expected.to_string()));
        }

        let drilling_ctx = analyze_question_context("Definisi kerja drilling dan pengeboran");
        assert!(drilling_ctx.core_terms.contains(&"drilling".to_string()));
        for expected in ["drilling", "machining", "drill bit"] {
            assert!(drilling_ctx
                .expanded_domain_terms
                .contains(&expected.to_string()));
        }
    }

    #[test]
    fn handles_utf8_and_punctuation_heavy_text_without_panicking() {
        let tricky_text = "Background: Temperature was 25.5°C ± 0.3°C (α = 0.05; p ≤ 0.01) — see Smith et al. (2024). “Production planning and control (PPC)” is defined as koordinasi manufaktur… Hasilnya 98.7% efektif! “Apakah bekerja?” Ya — pada kecepatan potong 120 m/min (β = 15°, Ra = 1.2 μm) dengan pahat bubut HSS–TiN. 中文测试。العربية.";
        let sentences = split_into_sentences(tricky_text);
        assert!(sentences.len() >= 3, "Expected multiple split sentences, got {:?}", sentences);

        let (hl_ppc, _) = compute_answer_highlights("Apa definisi dari ppc.", tricky_text, 2);
        assert!(!hl_ppc.is_empty());

        let (hl_turn, _) = compute_answer_highlights("Jenis jenis alat di kerja turning", tricky_text, 2);
        assert!(!hl_turn.is_empty());

        // Edge cases: empty, punctuation only, multi-byte boundary stress
        assert!(split_into_sentences("").is_empty());
        assert!(!split_into_sentences("… – — ’ “ ” ° ± α β.").is_empty());
        let _ = analyze_question_context("“Apa definisi dari ppc…?” — 100% ± α/β!");
        let _ = strip_html_and_jats("<p>α–β &amp; <b>PPC</b> &nbsp; 25°C ± 1°C</p>");
    }
}
