<#
.SYNOPSIS
    Signs a CiteLens Windows executable using Authenticode (PFX/P12 file or Windows Certificate Store)
    and verifies the resulting signature and RFC 3161 timestamp.

.DESCRIPTION
    Locates signtool.exe from the Windows 10/11 SDK or PATH, signs the target binary with a SHA-256
    file digest and RFC 3161 SHA-256 timestamp, and verifies the signature via both signtool.exe
    and PowerShell Get-AuthenticodeSignature.

    Compatible with Windows PowerShell 5.1+ and PowerShell 7+.

.PARAMETER FilePath
    Path to the executable to sign. Defaults to .\target\release\citelens.exe.

.PARAMETER PfxPath
    Path to a PKCS#12 (.pfx / .p12) code-signing certificate file.

.PARAMETER PfxPassword
    Password for the PFX/P12 certificate file. Never logged to console output.

.PARAMETER Thumbprint
    SHA-1 thumbprint of a code-signing certificate installed in Cert:\CurrentUser\My
    (or Cert:\LocalMachine\My).

.PARAMETER TimestampUrl
    RFC 3161 timestamp authority URL. Defaults to http://timestamp.digicert.com.

.PARAMETER Description
    Signed content description (/d). Defaults to "CiteLens".

.PARAMETER DescriptionUrl
    Signed content URL (/du). Defaults to "https://nobelalbert.github.io/citelens/".

.EXAMPLE
    .\scripts\sign-release.ps1 -FilePath .\target\release\citelens.exe -PfxPath .\cert.pfx -PfxPassword $env:WINDOWS_CERT_PASSWORD

.EXAMPLE
    .\scripts\sign-release.ps1 -FilePath .\target\release\citelens.exe -Thumbprint "0123456789ABCDEF0123456789ABCDEF01234567"
#>
[CmdletBinding(DefaultParameterSetName = 'Pfx')]
param(
    [Parameter(Mandatory = $false)]
    [string]$FilePath = (Join-Path "target" "release\citelens.exe"),

    [Parameter(Mandatory = $true, ParameterSetName = 'Pfx')]
    [string]$PfxPath,

    [Parameter(Mandatory = $false, ParameterSetName = 'Pfx')]
    [string]$PfxPassword = "",

    [Parameter(Mandatory = $true, ParameterSetName = 'Store')]
    [string]$Thumbprint,

    [Parameter(Mandatory = $false)]
    [string]$TimestampUrl = "http://timestamp.digicert.com",

    [Parameter(Mandatory = $false)]
    [string]$Description = "CiteLens",

    [Parameter(Mandatory = $false)]
    [string]$DescriptionUrl = "https://nobelalbert.github.io/citelens/"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'

function Find-SignTool {
    $cmd = Get-Command -Name "signtool.exe" -ErrorAction SilentlyContinue
    if ($null -ne $cmd -and -not [string]::IsNullOrWhiteSpace($cmd.Source)) {
        return $cmd.Source
    }

    $kitRoots = @(
        "C:\Program Files (x86)\Windows Kits\10\bin",
        "C:\Program Files\Windows Kits\10\bin"
    )

    $candidates = @()
    foreach ($root in $kitRoots) {
        if (-not (Test-Path -Path $root)) {
            continue
        }

        # Versioned SDK directories, e.g. 10.0.26100.0\x64\signtool.exe
        $versioned = Get-ChildItem -Path $root -Directory -ErrorAction SilentlyContinue |
            Sort-Object Name -Descending
        foreach ($dir in $versioned) {
            foreach ($arch in @("x64", "x86", "arm64")) {
                $candidate = Join-Path (Join-Path $dir.FullName $arch) "signtool.exe"
                if (Test-Path -Path $candidate) {
                    $candidates += $candidate
                }
            }
        }

        # Direct architecture subdirectories
        foreach ($arch in @("x64", "x86", "arm64")) {
            $direct = Join-Path (Join-Path $root $arch) "signtool.exe"
            if (Test-Path -Path $direct) {
                $candidates += $direct
            }
        }
    }

    if ($candidates.Count -gt 0) {
        return $candidates[0]
    }

    throw "signtool.exe was not found in PATH or Windows Kits (C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe). Install the Windows 10/11 SDK."
}

if (-not (Test-Path -Path $FilePath -PathType Leaf)) {
    throw "Target file to sign not found: $FilePath"
}
$resolvedFile = (Resolve-Path -Path $FilePath).Path

$signTool = Find-SignTool
Write-Host "[INFO] Using signtool: $signTool" -ForegroundColor Cyan
Write-Host "[INFO] Target binary : $resolvedFile" -ForegroundColor Cyan

$signArgs = @(
    "sign",
    "/fd", "SHA256",
    "/tr", $TimestampUrl,
    "/td", "SHA256",
    "/d", $Description,
    "/du", $DescriptionUrl
)

if ($PSCmdlet.ParameterSetName -eq 'Pfx') {
    if (-not (Test-Path -Path $PfxPath -PathType Leaf)) {
        throw "PFX certificate file not found: $PfxPath"
    }
    $resolvedPfx = (Resolve-Path -Path $PfxPath).Path
    $signArgs += @("/f", $resolvedPfx)
    if (-not [string]::IsNullOrEmpty($PfxPassword)) {
        $signArgs += @("/p", $PfxPassword)
    }
    Write-Host "[INFO] Signing mode  : PFX/P12 file" -ForegroundColor Cyan
} else {
    $cleanThumbprint = ($Thumbprint -replace '[^0-9A-Fa-f]', '').ToUpperInvariant()
    if ($cleanThumbprint.Length -ne 40) {
        throw "Invalid certificate thumbprint '$Thumbprint'. Expected a 40-character hexadecimal SHA-1 thumbprint."
    }

    $inCurrentUser = Test-Path -Path ("Cert:\CurrentUser\My\" + $cleanThumbprint)
    $inLocalMachine = Test-Path -Path ("Cert:\LocalMachine\My\" + $cleanThumbprint)

    if (-not $inCurrentUser -and -not $inLocalMachine) {
        throw "Certificate with thumbprint $cleanThumbprint was not found in Cert:\CurrentUser\My or Cert:\LocalMachine\My."
    }

    if (-not $inCurrentUser -and $inLocalMachine) {
        $signArgs += "/sm"
        Write-Host "[INFO] Signing mode  : Windows Certificate Store (Cert:\LocalMachine\My)" -ForegroundColor Cyan
    } else {
        Write-Host "[INFO] Signing mode  : Windows Certificate Store (Cert:\CurrentUser\My)" -ForegroundColor Cyan
    }
    $signArgs += @("/sha1", $cleanThumbprint)
}

$signArgs += $resolvedFile

Write-Host "[INFO] Applying Authenticode SHA-256 signature and RFC 3161 timestamp..." -ForegroundColor Cyan
& $signTool @signArgs
if ($LASTEXITCODE -ne 0) {
    throw "signtool.exe sign failed with exit code $LASTEXITCODE."
}

Write-Host "[INFO] Verifying signature with signtool.exe verify /pa /v..." -ForegroundColor Cyan
& $signTool verify /pa /v $resolvedFile
if ($LASTEXITCODE -ne 0) {
    throw "signtool.exe verify failed with exit code $LASTEXITCODE."
}

Write-Host "[INFO] Verifying signature with Get-AuthenticodeSignature..." -ForegroundColor Cyan
$sig = Get-AuthenticodeSignature -FilePath $resolvedFile
if ($sig.Status -ne 'Valid') {
    throw "Get-AuthenticodeSignature reported status '$($sig.Status)': $($sig.StatusMessage)"
}

Write-Host "[PASS] Authenticode signature verified successfully." -ForegroundColor Green
Write-Host "       Subject    : $($sig.SignerCertificate.Subject)"
Write-Host "       Issuer     : $($sig.SignerCertificate.Issuer)"
Write-Host "       Thumbprint : $($sig.SignerCertificate.Thumbprint)"
if ($null -ne $sig.TimeStamperCertificate) {
    Write-Host "       Timestamp  : $($sig.TimeStamperCertificate.Subject)"
} else {
    Write-Host "[WARN] No RFC 3161 timestamp certificate was reported." -ForegroundColor Yellow
}
