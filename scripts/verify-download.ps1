<#
.SYNOPSIS
    Verifies a downloaded CiteLens Windows release artifact against official SHA-256 checksums,
    Authenticode digital signature status, and GitHub SLSA Build Provenance attestations.

.DESCRIPTION
    Dependency-free verification script compatible with Windows PowerShell 5.1+ and PowerShell 7+.
    Performs four checks:
      1. Computes the local SHA-256 hash of the downloaded file.
      2. Downloads official SHA256SUMS.txt over HTTPS from GitHub Releases and compares verbatim.
      3. Inspects the Windows Authenticode digital signature via Get-AuthenticodeSignature.
      4. Verifies cryptographic SLSA Build Provenance via GitHub CLI (`gh attestation verify`)
         when installed, or prints exact verification commands and links.

.PARAMETER FilePath
    Path to the downloaded CiteLens file. Defaults to .\CiteLens-Windows-x64.exe.

.PARAMETER Tag
    Optional GitHub release tag (e.g. v1.0.0). Omit to verify against the latest release.

.PARAMETER Repo
    GitHub repository in owner/name format. Defaults to nobelalbert/citelens.

.EXAMPLE
    .\verify-download.ps1

.EXAMPLE
    .\verify-download.ps1 -FilePath .\CiteLens-Windows-x64.exe -Tag v1.0.0
#>
[CmdletBinding()]
param(
    [Parameter(Mandatory = $false)]
    [string]$FilePath = ".\CiteLens-Windows-x64.exe",

    [Parameter(Mandatory = $false)]
    [string]$Tag = "",

    [Parameter(Mandatory = $false)]
    [string]$Repo = "nobelalbert/citelens"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

# Ensure TLS 1.2 is enabled on Windows PowerShell 5.1
try {
    [Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
} catch {
    # Non-fatal on runtimes where ServicePointManager defaults to TLS 1.2/1.3
}

function Write-Section {
    param([string]$Title)
    Write-Host ""
    Write-Host "=== $Title ===" -ForegroundColor Cyan
}

function Write-Pass {
    param([string]$Message)
    Write-Host "[PASS] $Message" -ForegroundColor Green
}

function Write-Warn {
    param([string]$Message)
    Write-Host "[WARN] $Message" -ForegroundColor Yellow
}

function Write-Fail {
    param([string]$Message)
    Write-Host "[FAIL] $Message" -ForegroundColor Red
}

function Write-Info {
    param([string]$Message)
    Write-Host "[INFO] $Message" -ForegroundColor Gray
}

function Get-SubjectCommonName {
    param([string]$Subject)
    if ([string]::IsNullOrWhiteSpace($Subject)) {
        return "Unknown"
    }
    if ($Subject -match 'CN=([^,]+)') {
        return $Matches[1].Trim('"')
    }
    return $Subject
}

Write-Host ""
Write-Host "CiteLens Release Verification" -ForegroundColor White
Write-Host "Repository : https://github.com/$Repo" -ForegroundColor Gray

if (-not (Test-Path -Path $FilePath -PathType Leaf)) {
    Write-Fail "File not found: $FilePath"
    Write-Info "Pass the path to your downloaded executable or ZIP using -FilePath."
    exit 1
}

$resolvedPath = (Resolve-Path -Path $FilePath).Path
$fileName = Split-Path -Leaf $resolvedPath
$hasFailure = $false

Write-Host "Target File: $resolvedPath" -ForegroundColor Gray

# ---------------------------------------------------------------------------
# Check 1: Local SHA-256 Hash
# ---------------------------------------------------------------------------
Write-Section "1. Local SHA-256 Checksum"
$localHash = (Get-FileHash -Path $resolvedPath -Algorithm SHA256).Hash.ToLowerInvariant()
Write-Pass "Computed SHA-256: $localHash"

# ---------------------------------------------------------------------------
# Check 2: Compare against Official GitHub Release SHA256SUMS.txt
# ---------------------------------------------------------------------------
Write-Section "2. Official GitHub Release SHA256SUMS.txt"

if ([string]::IsNullOrWhiteSpace($Tag)) {
    $sumsUrl = "https://github.com/$Repo/releases/latest/download/SHA256SUMS.txt"
    Write-Info "Fetching latest release checksums from: $sumsUrl"
} else {
    $cleanTag = $Tag.Trim()
    $sumsUrl = "https://github.com/$Repo/releases/download/$cleanTag/SHA256SUMS.txt"
    Write-Info "Fetching checksums for tag '$cleanTag' from: $sumsUrl"
}

$sumsText = $null
try {
    $headers = @{ "User-Agent" = "CiteLens-Verify/1.0" }
    $response = Invoke-WebRequest -Uri $sumsUrl -Headers $headers -UseBasicParsing -ErrorAction Stop
    if ($response.Content -is [byte[]]) {
        $sumsText = [System.Text.Encoding]::UTF8.GetString($response.Content)
    } else {
        $sumsText = [string]$response.Content
    }
} catch {
    Write-Fail "Unable to download SHA256SUMS.txt from $sumsUrl"
    Write-Info "Error: $($_.Exception.Message)"
    $hasFailure = $true
}

if ($null -ne $sumsText) {
    $expectedByName = @{}
    $nameByHash = @{}

    foreach ($line in ($sumsText -split "`r?`n")) {
        $trimmed = $line.Trim()
        if ([string]::IsNullOrWhiteSpace($trimmed)) {
            continue
        }
        if ($trimmed -match '^([0-9a-fA-F]{64})\s+\*?(.+)$') {
            $entryHash = $Matches[1].ToLowerInvariant()
            $entryName = $Matches[2].Trim()
            $expectedByName[$entryName] = $entryHash
            $nameByHash[$entryHash] = $entryName
        }
    }

    if ($expectedByName.Count -eq 0) {
        Write-Fail "SHA256SUMS.txt was downloaded but contained no valid SHA-256 entries."
        $hasFailure = $true
    } elseif ($expectedByName.ContainsKey($fileName)) {
        $expectedHash = $expectedByName[$fileName]
        if ($localHash -eq $expectedHash) {
            Write-Pass "SHA-256 matches official release checksum for '$fileName' verbatim."
        } else {
            Write-Fail "SHA-256 MISMATCH for '$fileName'!"
            Write-Host "       Expected: $expectedHash" -ForegroundColor Red
            Write-Host "       Actual  : $localHash" -ForegroundColor Red
            Write-Host "       Do NOT run this file. Re-download directly from https://github.com/$Repo/releases" -ForegroundColor Red
            $hasFailure = $true
        }
    } elseif ($nameByHash.ContainsKey($localHash)) {
        $matchedArtifact = $nameByHash[$localHash]
        Write-Pass "SHA-256 matches official release artifact '$matchedArtifact' (local file is named '$fileName')."
    } else {
        Write-Fail "Local file '$fileName' (SHA-256: $localHash) does not match any entry in official SHA256SUMS.txt."
        Write-Info "Official entries found: $(($expectedByName.Keys | Sort-Object) -join ', ')"
        $hasFailure = $true
    }
}

# ---------------------------------------------------------------------------
# Check 3: Windows Authenticode Digital Signature
# ---------------------------------------------------------------------------
Write-Section "3. Windows Authenticode Signature"
$sig = Get-AuthenticodeSignature -FilePath $resolvedPath

if ($sig.Status -eq 'Valid') {
    $publisherCn = Get-SubjectCommonName -Subject $sig.SignerCertificate.Subject
    Write-Pass "Valid Authenticode signature detected."
    Write-Host "       Publisher  : $publisherCn" -ForegroundColor Green
    Write-Host "       Subject    : $($sig.SignerCertificate.Subject)" -ForegroundColor Gray
    Write-Host "       Thumbprint : $($sig.SignerCertificate.Thumbprint)" -ForegroundColor Gray
    if ($null -ne $sig.TimeStamperCertificate) {
        $tsaCn = Get-SubjectCommonName -Subject $sig.TimeStamperCertificate.Subject
        Write-Host "       Timestamp  : $tsaCn ($($sig.TimeStamperCertificate.Subject))" -ForegroundColor Gray
    } else {
        Write-Warn "Signature is valid, but no RFC 3161 timestamp authority certificate was found."
    }
} elseif ($sig.Status -eq 'NotSigned') {
    Write-Warn "Binary is not Authenticode-signed (Status: NotSigned)."
    Write-Info "This is expected for unsigned open-source CI builds without a paid Windows code-signing certificate."
    Write-Info "Rely on Check 2 (official SHA-256) and Check 4 (cryptographic GitHub SLSA Build Provenance) to verify integrity."
} else {
    Write-Fail "Authenticode signature check failed! Status: $($sig.Status)"
    Write-Info "Details: $($sig.StatusMessage)"
    Write-Host "       Do NOT run a binary with a corrupted or untrusted signature." -ForegroundColor Red
    $hasFailure = $true
}

# ---------------------------------------------------------------------------
# Check 4: GitHub Artifact Attestation (SLSA Build Provenance via Sigstore)
# ---------------------------------------------------------------------------
Write-Section "4. GitHub SLSA Build Provenance Attestation"
$ghCmd = Get-Command -Name "gh" -ErrorAction SilentlyContinue
$attestationsUrl = "https://github.com/$Repo/attestations"

if ($null -ne $ghCmd) {
    Write-Info "Running: gh attestation verify `"$resolvedPath`" --repo $Repo"
    $prevPref = $ErrorActionPreference
    $ErrorActionPreference = 'Continue'
    try {
        $ghOutput = & $ghCmd.Source attestation verify $resolvedPath --repo $Repo 2>&1
        $ghExit = $LASTEXITCODE
    } finally {
        $ErrorActionPreference = $prevPref
    }

    if ($ghExit -eq 0) {
        Write-Pass "Cryptographic SLSA Build Provenance verified via GitHub Sigstore."
        foreach ($line in $ghOutput) {
            $text = if ($line -is [System.Management.Automation.ErrorRecord]) { $line.Exception.Message } else { [string]$line }
            if (-not [string]::IsNullOrWhiteSpace($text)) {
                Write-Host "       $text" -ForegroundColor Gray
            }
        }
    } else {
        Write-Fail "gh attestation verify failed (exit code $ghExit)."
        foreach ($line in $ghOutput) {
            $text = if ($line -is [System.Management.Automation.ErrorRecord]) { $line.Exception.Message } else { [string]$line }
            if (-not [string]::IsNullOrWhiteSpace($text)) {
                Write-Host "       $text" -ForegroundColor Red
            }
        }
        Write-Info "Note: If you are not authenticated with GitHub CLI, run 'gh auth login' and retry."
        Write-Info "Online attestations ledger: $attestationsUrl"
        $hasFailure = $true
    }
} else {
    Write-Warn "GitHub CLI ('gh') is not installed; skipping automatic Sigstore attestation verification."
    Write-Info "Install GitHub CLI (https://cli.github.com/) and run:"
    Write-Host "       gh attestation verify `"$fileName`" --repo $Repo" -ForegroundColor White
    Write-Info "Or inspect build provenance online at:"
    Write-Host "       $attestationsUrl" -ForegroundColor White
}

# ---------------------------------------------------------------------------
# Summary & VirusTotal Lookup
# ---------------------------------------------------------------------------
Write-Section "Summary & Independent Scan Link"
$vtUrl = "https://www.virustotal.com/gui/file/$localHash"
Write-Host "VirusTotal  : $vtUrl" -ForegroundColor White
Write-Host "Attestations: $attestationsUrl" -ForegroundColor White

Write-Host ""
if ($hasFailure) {
    Write-Fail "Verification FAILED. Review the errors above before running this file."
    exit 1
} else {
    Write-Pass "Verification complete with no critical errors."
    exit 0
}
