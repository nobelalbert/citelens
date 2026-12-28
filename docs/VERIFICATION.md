# CiteLens Verification, Security & Code-Signing Guide

Every official CiteLens release for Windows is built transparently from this public repository on GitHub-hosted runners and published with cryptographic provenance attestations and SHA-256 checksums.

---

## 1. How to Verify Your CiteLens Download (3 Steps)

Before running any downloaded executable, you can independently verify that your copy of CiteLens matches the exact public source code in [`nobelalbert/citelens`](https://github.com/nobelalbert/citelens).

### Step 1 — Cryptographic SLSA Build Provenance (GitHub Attestations)

Every CiteLens release binary is compiled on a clean, ephemeral GitHub-hosted `windows-latest` runner and cryptographically attested with [Sigstore](https://www.sigstore.dev/) via `actions/attest-build-provenance`. This creates an unforgeable SLSA build provenance record tying the exact binary hash to the repository, Git commit, and workflow file that produced it.

Verify your downloaded executable locally using the [GitHub CLI (`gh`)](https://cli.github.com/):

```powershell
gh attestation verify CiteLens-Windows-x64.exe --repo nobelalbert/citelens
```

You can also verify the portable ZIP archive the same way:

```powershell
gh attestation verify CiteLens-v1.1.0-Windows-x64.zip --repo nobelalbert/citelens
```

Browse the public transparency ledger of all attested CiteLens builds online at:
- **GitHub Attestations Ledger:** https://github.com/nobelalbert/citelens/attestations

*(If you don't have the GitHub CLI installed yet, install it on Windows with `winget install GitHub.cli`.)*

### Step 2 — SHA-256 Checksum & One-Click Verification Script

Every GitHub Release includes a `SHA256SUMS.txt` file containing lowercase SHA-256 hashes for both the standalone `.exe` and the portable `.zip`.

**Option A — Run the one-click verification script:**

Place `verify-download.ps1` (included in the release package and at [`scripts/verify-download.ps1`](../scripts/verify-download.ps1)) in the same folder as your download and run:

```powershell
.\verify-download.ps1
```

The script checks the binary's SHA-256 hash against `SHA256SUMS.txt`, inspects any Authenticode digital signature, and runs `gh attestation verify` automatically when `gh` is available.

**Option B — Verify the SHA-256 checksum manually in PowerShell:**

```powershell
Get-FileHash CiteLens-Windows-x64.exe -Algorithm SHA256
```

Compare the returned `Hash` value (case-insensitive) against the `CiteLens-Windows-x64.exe` line in the release's `SHA256SUMS.txt`.

### Step 3 — Build From Source

Because CiteLens is a pure-Rust application with no proprietary binaries or external build services, you can always audit the source code and compile the executable yourself with the official [Rust toolchain](https://rustup.rs/):

```bash
git clone https://github.com/nobelalbert/citelens.git && cd citelens && cargo build --release
```

The compiled standalone Windows executable is written to `target\release\citelens.exe`.

---

## 2. Understanding Windows SmartScreen & Authenticode

When launching a freshly released open-source Windows `.exe`, **Windows Defender SmartScreen** may show a *"Windows protected your PC"* prompt listing **Publisher: Unknown publisher**.

Here is why that happens and what CiteLens does about it:

- **Why SmartScreen warns:** SmartScreen bases publisher identity and download reputation on **Authenticode code signing** using a certificate issued by a publicly trusted Certificate Authority (CA), combined with historical download telemetry. Until a release binary is signed with a trusted CA certificate and establishes reputation with Microsoft, Windows marks *any* newly built open-source binary as *"Unknown publisher"*—even when it is completely clean and built publicly on GitHub Actions.
- **What CiteLens already embeds in every binary:** CiteLens compiles full Windows PE version metadata (Product Name, File Description, Semantic Version, Copyright), an explicit `asInvoker` UAC application manifest (declaring that CiteLens runs strictly with standard user privileges and never requests administrator elevation), and the official embedded application icon.
- **How provenance and Authenticode complement each other:**
  - **SLSA Attestations + SHA-256 Checksums** cryptographically prove *supply-chain integrity* (the binary was built unmodified from this public repository by GitHub Actions).
  - **Authenticode Signing** establishes *OS-level publisher identity* and removes the *"Unknown publisher"* SmartScreen prompt.

If you see the SmartScreen prompt on an unsigned community build, verify the file using **Section 1** above before clicking **More info → Run anyway** (or build from source).

---

## 3. Maintainer Guide: Activating Trusted Windows Code Signing (Zero Code Changes Needed)

The release workflow in [`.github/workflows/release.yml`](../.github/workflows/release.yml) **already supports automatic Authenticode signing** with RFC 3161 timestamping—no Rust code or workflow edits are needed. Configuring the repository secrets below automatically activates signing on the next `v*` release tag.

Choose whichever legitimate signing path fits best:

### Option 1 — SignPath Foundation (Free for Open Source)

[SignPath Foundation](https://signpath.org/) provides **free, publicly trusted Authenticode code signing** for qualifying open-source projects. CiteLens qualifies because `nobelalbert/citelens` is a public, MIT-licensed repository built deterministically in GitHub Actions.

1. Apply for the free Open Source plan at https://signpath.org/ using the `https://github.com/nobelalbert/citelens` repository URL and MIT license details.
2. Once approved, create a SignPath Project, Artifact Configuration, and Signing Policy linked to the GitHub Actions release workflow.
3. Add the SignPath API token and project configuration secrets to GitHub Repository Secrets (**Settings → Secrets and variables → Actions**) and connect the `signpath/github-action-submit-signing-request` step so every tagged release is signed with a trusted certificate at zero cost.

### Option 2 — Microsoft Azure Trusted Signing (~$9.99/month, Instant SmartScreen Reputation)

[Microsoft Azure Trusted Signing](https://learn.microsoft.com/en-us/azure/trusted-signing/) issues short-lived HSM-backed Authenticode certificates directly from Microsoft's CA and provides **immediate SmartScreen reputation** for individual and organizational developers.

`.github/workflows/release.yml` is already wired for Azure Trusted Signing. To activate it:

1. In the Azure Portal, create a **Trusted Signing Account** and complete Identity Validation.
2. Create a **Public Trust** Certificate Profile under that account.
3. Create a Microsoft Entra ID App Registration (Service Principal), generate a client secret, and assign it the **Trusted Signing Certificate Profile Signer** role on the Trusted Signing account.
4. In GitHub (**Settings → Secrets and variables → Actions → New repository secret**), add all **6** required secrets:
   - `AZURE_TENANT_ID` — Entra ID Directory (tenant) ID
   - `AZURE_CLIENT_ID` — App Registration Application (client) ID
   - `AZURE_CLIENT_SECRET` — App Registration client secret value
   - `AZURE_TRUSTED_SIGNING_ENDPOINT` — Regional Trusted Signing endpoint URL (e.g. `https://eus.codesigning.azure.net/`)
   - `AZURE_TRUSTED_SIGNING_ACCOUNT` — Trusted Signing account name
   - `AZURE_TRUSTED_SIGNING_PROFILE` — Certificate profile name
5. Push a new `v*` release tag (or trigger the workflow via `workflow_dispatch`). CI will automatically sign `CiteLens-Windows-x64.exe` before packaging the ZIP, generating `SHA256SUMS.txt`, and creating SLSA attestations.

### Option 3 — Standard CA Certificate (PFX/P12 from DigiCert / Sectigo / SSL.com)

If you hold a standard code-signing certificate exported as a `.pfx` or `.p12` bundle (for example from DigiCert, Sectigo, or SSL.com):

1. Base64-encode the certificate file locally in PowerShell:
   ```powershell
   [Convert]::ToBase64String([IO.File]::ReadAllBytes("path\to\codesign.pfx")) | Set-Clipboard
   ```
2. In GitHub (**Settings → Secrets and variables → Actions**), add the **2** secrets already wired in `.github/workflows/release.yml`:
   - `WINDOWS_CERT_BASE64` — Base64-encoded contents of the `.pfx` / `.p12` file
   - `WINDOWS_CERT_PASSWORD` — Password protecting the `.pfx` / `.p12` file
3. For manual or local signing (including hardware-token/YubiKey or local PFX signing), use the included helper script:
   ```powershell
   .\scripts\sign-release.ps1
   ```

### 4. Submit Each Release Binary to Microsoft Defender Security Intelligence

To accelerate Microsoft Defender SmartScreen reputation and prevent false positives for every release:

1. Visit the **Microsoft Security Intelligence File Submission** portal: https://www.microsoft.com/en-us/wdsi/filesubmission
2. Select **Software developer** (not *Home customer*).
3. Upload `CiteLens-Windows-x64.exe` from the published GitHub Release.
4. Choose **Incorrectly detected as malware / PUA** (or **Clean file / SmartScreen reputation** as applicable), include the GitHub Release URL and the attestation ledger URL (`https://github.com/nobelalbert/citelens/attestations`), and submit.

### 5. Submit to Windows Package Manager (`winget`)

Ready-to-submit **Winget v1.9.0** portable package manifests are maintained in [`packaging/winget/`](../packaging/winget/):

- [`packaging/winget/nobelalbert.CiteLens.yaml`](../packaging/winget/nobelalbert.CiteLens.yaml)
- [`packaging/winget/nobelalbert.CiteLens.installer.yaml`](../packaging/winget/nobelalbert.CiteLens.installer.yaml)
- [`packaging/winget/nobelalbert.CiteLens.locale.en-US.yaml`](../packaging/winget/nobelalbert.CiteLens.locale.en-US.yaml)

After a release publishes on GitHub:

1. Copy the SHA-256 hash for `CiteLens-Windows-x64.exe` from the release's `SHA256SUMS.txt` into `InstallerSha256` inside `packaging/winget/nobelalbert.CiteLens.installer.yaml`.
2. Validate the manifests locally on Windows:
   ```powershell
   winget validate --manifest packaging\winget
   ```
3. Submit a pull request to [`microsoft/winget-pkgs`](https://github.com/microsoft/winget-pkgs) (or automate updates with `wingetcreate submit packaging\winget`). Once merged, users can install CiteLens directly via:
   ```powershell
   winget install nobelalbert.CiteLens
   ```
