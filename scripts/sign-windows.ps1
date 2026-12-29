<#
.SYNOPSIS
    Bygger (valgfrit) og signerer Bille's IDE (sf-agent-ide.exe) med Authenticode + SHA256 timestamp.

.EXAMPLE
    # Signer med lokalt certifikat i Windows Certificate Store (auto-vælg / thumbprint)
    .\scripts\sign-windows.ps1 -Build -Mode Cert -Thumbprint "<SHA1-THUMBPRINT>"

.EXAMPLE
    # Signer med Microsoft Azure Trusted Signing
    .\scripts\sign-windows.ps1 -Build -Mode Azure -Endpoint "https://weu.codesigning.azure.net" -Account "billes-ide" -Profile "billes-ide-prod" -DlibPath "C:\Tools\TrustedSigning\Azure.CodeSigning.Dlib.dll"
#>
param(
    [switch]$Build,
    [ValidateSet("Cert", "Azure")]
    [string]$Mode = "Cert",
    [string]$TargetExe = "target\release\sf-agent-ide.exe",
    [string]$Thumbprint = "",
    [string]$PfxPath = "",
    [string]$PfxPassword = "",
    [string]$Endpoint = "",
    [string]$Account = "",
    [string]$Profile = "",
    [string]$DlibPath = ""
)

$ErrorActionPreference = "Stop"

if ($Build) {
    Write-Host "==> Bygger release-binær (cargo build --release)..." -ForegroundColor Cyan
    cargo build --release
    if ($LASTEXITCODE -ne 0) { throw "cargo build --release fejlede." }
}

if (-not (Test-Path $TargetExe)) {
    throw "Fandt ikke binær: $TargetExe. Kør med -Build eller byg først."
}

$signtool = Get-Command signtool.exe -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source
if (-not $signtool) {
    $signtool = Get-ChildItem "C:\Program Files (x86)\Windows Kits\10\bin\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
        Sort-Object FullName -Descending |
        Select-Object -First 1 -ExpandProperty FullName
}
if (-not $signtool) {
    throw "signtool.exe blev ikke fundet. Installer Windows 10/11 SDK (Signing Tools)."
}

Write-Host "==> Bruger signtool: $signtool" -ForegroundColor DarkGray

if ($Mode -eq "Azure") {
    if (-not $Endpoint -or -not $Account -or -not $Profile -or -not (Test-Path $DlibPath)) {
        throw "Azure-mode kræver -Endpoint, -Account, -Profile og en gyldig -DlibPath til Azure.CodeSigning.Dlib.dll."
    }
    $metaPath = Join-Path $env:TEMP "billes-trusted-signing-meta.json"
    @{
        Endpoint = $Endpoint
        CodeSigningAccountName = $Account
        CertificateProfileName = $Profile
    } | ConvertTo-Json | Set-Content -Path $metaPath -Encoding UTF8

    & $signtool sign /v /fd SHA256 /tr "http://timestamp.acs.microsoft.com" /td SHA256 /dlib $DlibPath /dmdf $metaPath $TargetExe
    if ($LASTEXITCODE -ne 0) { throw "Azure Trusted Signing fejlede." }
} else {
    $argsList = @("sign", "/v", "/fd", "SHA256", "/tr", "http://timestamp.digicert.com", "/td", "SHA256")
    if ($PfxPath) {
        $argsList += @("/f", $PfxPath)
        if ($PfxPassword) { $argsList += @("/p", $PfxPassword) }
    } elseif ($Thumbprint) {
        $argsList += @("/sha1", $Thumbprint)
    } else {
        $argsList += "/a"
    }
    $argsList += $TargetExe

    & $signtool @argsList
    if ($LASTEXITCODE -ne 0) { throw "signtool sign fejlede." }
}

Write-Host "==> Verificerer signatur..." -ForegroundColor Cyan
& $signtool verify /pa /v $TargetExe
if ($LASTEXITCODE -ne 0) { throw "Signatur-verifikation fejlede." }

Write-Host "OK: $TargetExe er signeret og verificeret." -ForegroundColor Green
