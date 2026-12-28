# CiteLens — Pure-Rust Windows Scholarly Research App

**CiteLens** is a fast, native Windows desktop application written in **Rust** (`egui` / `eframe`) for answering research questions with credible peer-reviewed journals, automatic & manual answer highlighting, bookmarks, and project categorization.

## Features

- **Question-to-Journal Search (Multi-Threaded Rust)**: Enter natural-language research questions and query credible scholarly databases in parallel:
  - **OpenAlex** (250M+ scholarly works, abstracts, citations, OA links)
  - **Crossref** (authoritative DOI registry covering major publishers including Nature, Science, Elsevier, Springer, Wiley, IEEE, The Lancet, NEJM)
  - **Europe PMC / PubMed** (peer-reviewed biomedical & life sciences full abstracts and PMC Open Access)
  - **arXiv** (CS, physics, math, and quantitative biology)
  - **Optional Official Publisher APIs**: Supply your own authorized **Elsevier ScienceDirect API Key** or **Springer Nature Meta API Key** in Settings.
- **Automatic & Interactive Answer Highlighting**:
  - Automatically scores sentences in every journal abstract against your question and highlights the exact passages containing empirical findings, statistics, or conclusions.
  - Click any sentence in the Reader to save permanent highlights in four categories (**Answer**, **Key Finding**, **Methodology**, **Caveat / Limit**) with notes, or add custom quotes from PDFs.
- **Bookmarks for Fast Reference**:
  - One-click bookmarking preserves the research question context, highlighted answer, custom tags, personal notes, and one-click **APA / BibTeX / RIS** citation copy.
- **Project Categorization & Export**:
  - Create color-coded Projects with custom sub-categories (e.g., *Key Evidence*, *Background*, *Methodology*), track project status, assign journals into sub-categories, and export full **Markdown Research Reports (with highlights)**, **BibTeX**, or **RIS** files.
- **Legitimate Paid & Subscription Journal Access**:
  - Indexes paid/subscription journals via Crossref & OpenAlex.
  - One-click **Find Legal OA (Unpaywall)** to discover legal Green/Gold/Hybrid Open Access repository copies or accepted manuscripts for paywalled DOIs.
  - Built-in **Institutional EZproxy** & **OpenURL Link Resolver** configuration so you can open subscription journals through your university/organization library.
  - **Local PDF / BibTeX / RIS Import**: Import legally purchased or institutional PDFs (with built-in pure-Rust text extraction and DOI detection) so they become searchable alongside live web journals.

## Verified Downloads & Security

- **Download Page:** [nobelalbert.github.io/citelens](https://nobelalbert.github.io/citelens/) (standalone Windows x64 `.exe`, portable `.zip`, and `SHA256SUMS.txt`)
- **Cryptographic Build Provenance:** Every official release is built publicly on GitHub-hosted `windows-latest` runners and attested with Sigstore SLSA provenance — inspect the public ledger at [github.com/nobelalbert/citelens/attestations](https://github.com/nobelalbert/citelens/attestations) or verify locally with:
  ```powershell
  gh attestation verify CiteLens-Windows-x64.exe --repo nobelalbert/citelens
  ```
- **One-Click Local Verification:** Run [`scripts/verify-download.ps1`](scripts/verify-download.ps1) to verify SHA-256 checksums, Authenticode status, and GitHub build attestations automatically.
- **Full Verification & Code-Signing Guide:** See [`docs/VERIFICATION.md`](docs/VERIFICATION.md) for 3-step download verification, an explanation of Windows SmartScreen, and maintainer instructions for activating Authenticode signing and Winget distribution.

## Build & Run on Windows

Make sure `%USERPROFILE%\.cargo\bin` is in your `PATH`, then run:

```powershell
# Run automated tests
cargo test

# Build optimized standalone Windows executable
cargo build --release

# Launch CiteLens
.\target\release\citelens.exe
```

Or double-click `Launch-CiteLens.bat` after building.
