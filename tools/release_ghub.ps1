param(
    [ValidateSet("patch", "minor", "major", "none")]
    [string]$Bump = "patch",
    [string]$Changelog = "",
    [switch]$SkipBuild,
    [switch]$NoPush,
    [switch]$NonInteractive
)

$ErrorActionPreference = "Stop"
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$CargoTomlPath = Join-Path $RepoRoot "Cargo.toml"
$IssPath = Join-Path $PSScriptRoot "hau_sticky_notes.iss"
$IconPath = Join-Path $RepoRoot "app_icon.ico"
$ExePath = Join-Path $RepoRoot "target\release\hau_sticky_notes.exe"
$Utf8NoBom = New-Object System.Text.UTF8Encoding($false)

function Write-Utf8NoBom {
    param([string]$Path, [string]$Content)
    $parent = Split-Path -Parent $Path
    if ($parent -and -not (Test-Path $parent)) {
        New-Item -ItemType Directory -Path $parent -Force | Out-Null
    }
    [System.IO.File]::WriteAllText($Path, $Content, $Utf8NoBom)
}

function Format-FileSize {
    param([long]$Bytes)
    $units = @("B", "KB", "MB", "GB")
    [double]$size = $Bytes
    foreach ($unit in $units) {
        if ($size -lt 1024.0 -or $unit -eq "GB") {
            return ("{0:F1} {1}" -f $size, $unit)
        }
        $size = $size / 1024.0
    }
}

function Find-InnoSetupCompiler {
    $cmd = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
    if (-not $cmd) { $cmd = Get-Command "iscc" -ErrorAction SilentlyContinue }
    if ($cmd) { return $cmd.Source }

    $candidates = @(
        (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "C:\Program Files\Inno Setup 6\ISCC.exe"
    )
    foreach ($c in $candidates) {
        if ($c -and (Test-Path $c)) {
            return $c
        }
    }
    return $null
}

function Get-RepoSlug {
    param([string]$Root)
    try {
        $remoteUrl = (git -C $Root remote get-url origin 2>$null).Trim()
        if ($remoteUrl -match "github\.com[:/]([^/]+/[^/]+?)(?:\.git)?$") {
            return $Matches[1]
        }
    } catch {}
    return "harrung3-sys/HAU-Sticky-Notes"
}

Write-Host "============================================================" -ForegroundColor Cyan
Write-Host "  HAU Sticky Notes - Phat hanh tu dong len GHub" -ForegroundColor Cyan
Write-Host "============================================================" -ForegroundColor Cyan

# 1. Pre-flight checks
foreach ($tool in @("cargo", "git", "gh")) {
    if (-not (Get-Command $tool -ErrorAction SilentlyContinue)) {
        if ($tool -eq "gh") {
            Write-Host "[LOI] Khong tim thay GitHub CLI (gh). Hay cai dat bang lenh:" -ForegroundColor Red
            Write-Host "      winget install GitHub.cli" -ForegroundColor Yellow
        } else {
            Write-Host "[LOI] Khong tim thay '$tool' trong PATH." -ForegroundColor Red
        }
        exit 1
    }
}

$prevEap = $ErrorActionPreference
$ErrorActionPreference = "Continue"
& gh auth status 2>&1 | Out-Null
$ghAuthOk = ($LASTEXITCODE -eq 0)
$ErrorActionPreference = $prevEap
if (-not $ghAuthOk) {
    Write-Host "[LOI] Ban chua dang nhap GitHub CLI. Hay chay lenh sau 1 lan:" -ForegroundColor Red
    Write-Host "      gh auth login" -ForegroundColor Yellow
    exit 1
}

if (-not (Test-Path $CargoTomlPath)) {
    Write-Host "[LOI] Khong tim thay Cargo.toml tai: $CargoTomlPath" -ForegroundColor Red
    exit 1
}

$RepoSlug = Get-RepoSlug -Root $RepoRoot
Write-Host "[INFO] Repository: $RepoSlug"

# 2. Read & bump Cargo.toml
$cargoContent = [System.IO.File]::ReadAllText($CargoTomlPath, $Utf8NoBom)

$verMatch = [regex]::Match($cargoContent, '(?m)^version\s*=\s*"([^"]+)"')
if (-not $verMatch.Success) {
    Write-Host "[LOI] Khong doc duoc version trong Cargo.toml." -ForegroundColor Red
    exit 1
}
$currentVer = $verMatch.Groups[1].Value.Trim()

$codeMatch = [regex]::Match($cargoContent, '(?m)^version_code\s*=\s*(\d+)')
[int]$currentCode = if ($codeMatch.Success) { [int]$codeMatch.Groups[1].Value } else { 1 }

$baseVer = ($currentVer -split '-')[0].Trim()
$parts = $baseVer -split '\.'
[int]$major = if ($parts.Length -gt 0 -and $parts[0]) { [int]$parts[0] } else { 1 }
[int]$minor = if ($parts.Length -gt 1 -and $parts[1]) { [int]$parts[1] } else { 0 }
[int]$patch = if ($parts.Length -gt 2 -and $parts[2]) { [int]$parts[2] } else { 0 }

$newVer = $currentVer
$newCode = $currentCode

if ($Bump -ne "none") {
    switch ($Bump) {
        "major" { $major++; $minor = 0; $patch = 0 }
        "minor" { $minor++; $patch = 0 }
        "patch" { $patch++ }
    }
    $newVer = "$major.$minor.$patch"
    $newCode = $currentCode + 1

    $cargoContent = [regex]::Replace($cargoContent, '(?m)^version\s*=\s*"[^"]+"', "version = `"$newVer`"", 1)
    if ($cargoContent -match '(?m)^\[package\.metadata\.ghub\]\s*$') {
        if ($cargoContent -match '(?m)^version_code\s*=\s*\d+') {
            $cargoContent = [regex]::Replace($cargoContent, '(?m)^version_code\s*=\s*\d+', "version_code = $newCode", 1)
        } else {
            $cargoContent = [regex]::Replace($cargoContent, '(?m)^\[package\.metadata\.ghub\]\s*$', "[package.metadata.ghub]`r`nversion_code = $newCode", 1)
        }
    } else {
        if (-not $cargoContent.EndsWith("`n")) { $cargoContent += "`r`n" }
        $cargoContent += "`r`n[package.metadata.ghub]`r`nversion_code = $newCode`r`n"
    }
    Write-Utf8NoBom -Path $CargoTomlPath -Content $cargoContent
    Write-Host "[OK] Tang phien ban: v$currentVer ($currentCode) -> v$newVer ($newCode)" -ForegroundColor Green
} else {
    Write-Host "[INFO] Giu nguyen phien ban: v$newVer (version_code = $newCode)"
}

# 3. Changelog prompt
$finalChangelog = $Changelog.Trim()
if ([string]::IsNullOrWhiteSpace($finalChangelog)) {
    if (-not $NonInteractive) {
        $inputNote = Read-Host "Nhap mo ta cap nhat (Enter de dung mac dinh)"
        if (-not [string]::IsNullOrWhiteSpace($inputNote)) {
            $finalChangelog = $inputNote.Trim()
        }
    }
}
if ([string]::IsNullOrWhiteSpace($finalChangelog)) {
    $finalChangelog = "• Cập nhật HAU Sticky Notes v$newVer"
}

# 4. Build Rust release
if (-not $SkipBuild) {
    Write-Host ""
    Write-Host "[BUILD] Dang chay cargo build --release..." -ForegroundColor Cyan
    Push-Location $RepoRoot
    try {
        & cargo build --release
        if ($LASTEXITCODE -ne 0) {
            Write-Host "[LOI] cargo build --release that bai (exit code $LASTEXITCODE)." -ForegroundColor Red
            exit $LASTEXITCODE
        }
    } finally {
        Pop-Location
    }
}

if (-not (Test-Path $ExePath)) {
    Write-Host "[LOI] Khong tim thay file thuc thi tai: $ExePath" -ForegroundColor Red
    exit 1
}

# 5. Package installer (.exe via Inno Setup, fallback .zip)
$Tag = "v$newVer"
$OutDir = Join-Path $RepoRoot "dist\$Tag"
if (-not (Test-Path $OutDir)) {
    New-Item -ItemType Directory -Path $OutDir -Force | Out-Null
}

$Iscc = Find-InnoSetupCompiler
$AssetPath = $null
$InstallerType = "zip"

if ($Iscc -and (Test-Path $IssPath)) {
    $BaseName = "hau_sticky_notes-windows-setup"
    $CandidateExe = Join-Path $OutDir "$BaseName.exe"
    Write-Host "[PACKAGE] Dang dong goi bo cai Windows (.exe) bang Inno Setup..." -ForegroundColor Cyan
    $isccArgs = @(
        "/DMyAppVersion=$newVer",
        "/DMyExeSource=$ExePath",
        "/DMyOutputDir=$OutDir",
        "/DMyOutputBaseFilename=$BaseName"
    )
    if (Test-Path $IconPath) {
        $isccArgs += "/DMyIconSource=$IconPath"
    }
    $isccArgs += $IssPath
    & $Iscc @isccArgs
    if ($LASTEXITCODE -eq 0 -and (Test-Path $CandidateExe)) {
        $AssetPath = $CandidateExe
        $InstallerType = "exe"
    } else {
        Write-Host "[CANH BAO] Inno Setup that bai, chuyen sang dong goi ZIP." -ForegroundColor Yellow
    }
}

if (-not $AssetPath) {
    $ZipPath = Join-Path $OutDir "hau_sticky_notes-windows.zip"
    if (Test-Path $ZipPath) { Remove-Item $ZipPath -Force }
    Write-Host "[PACKAGE] Dang dong goi ZIP..." -ForegroundColor Cyan
    Compress-Archive -Path $ExePath -DestinationPath $ZipPath -CompressionLevel Optimal
    $AssetPath = $ZipPath
    $InstallerType = "zip"
}

$AssetName = Split-Path -Leaf $AssetPath
$FileBytes = (Get-Item $AssetPath).Length
$FileSizeStr = Format-FileSize -Bytes $FileBytes
$Sha256 = (Get-FileHash -Path $AssetPath -Algorithm SHA256).Hash.ToLowerInvariant()
$DownloadUrl = "https://github.com/$RepoSlug/releases/download/$Tag/$AssetName"

Write-Host "[OK] Da dong goi: $AssetName ($FileSizeStr, sha256=$Sha256)" -ForegroundColor Green

# 6. Write ghub_release.json
$MetadataObj = [ordered]@{
    app_id         = "hau_sticky_notes"
    exe_name       = "hau_sticky_notes.exe"
    version        = $newVer
    version_code   = $newCode
    installer_type = $InstallerType
    asset_name     = $AssetName
    download_url   = $DownloadUrl
    file_size      = $FileSizeStr
    sha256         = $Sha256
    changelog      = $finalChangelog
}
$MetadataJson = $MetadataObj | ConvertTo-Json -Depth 4
$MetadataPath = Join-Path $OutDir "ghub_release.json"
Write-Utf8NoBom -Path $MetadataPath -Content $MetadataJson

# 7. Git commit & push
if (-not $NoPush) {
    Write-Host ""
    Write-Host "[GIT] Dang commit & push thay doi phien ban..." -ForegroundColor Cyan
    & git -C $RepoRoot add Cargo.toml
    if (Test-Path (Join-Path $RepoRoot "Cargo.lock")) {
        & git -C $RepoRoot add Cargo.lock 2>$null
    }
    $diffStatus = & git -C $RepoRoot status --porcelain Cargo.toml Cargo.lock
    if ($diffStatus) {
        & git -C $RepoRoot commit -m "chore(release): $Tag"
        if ($LASTEXITCODE -ne 0) {
            Write-Host "[LOI] git commit that bai." -ForegroundColor Red
            exit $LASTEXITCODE
        }
    }
    & git -C $RepoRoot push origin HEAD
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[LOI] git push that bai." -ForegroundColor Red
        exit $LASTEXITCODE
    }
}

# 8. Create or update GitHub Release
Write-Host ""
Write-Host "[RELEASE] Dang tao/cap nhat GitHub Release $Tag tren $RepoSlug..." -ForegroundColor Cyan
$prevEap = $ErrorActionPreference
$ErrorActionPreference = "Continue"
& gh release view $Tag --repo $RepoSlug 2>&1 | Out-Null
$releaseExists = ($LASTEXITCODE -eq 0)
$ErrorActionPreference = $prevEap
if ($releaseExists) {
    & gh release upload $Tag $AssetPath $MetadataPath --repo $RepoSlug --clobber
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[LOI] Upload asset len GitHub Release that bai." -ForegroundColor Red
        exit $LASTEXITCODE
    }
    & gh release edit $Tag --repo $RepoSlug --title "HAU Sticky Notes $Tag" --notes $finalChangelog
} else {
    & gh release create $Tag $AssetPath $MetadataPath --repo $RepoSlug --title "HAU Sticky Notes $Tag" --notes $finalChangelog
    if ($LASTEXITCODE -ne 0) {
        Write-Host "[LOI] Tao GitHub Release that bai." -ForegroundColor Red
        exit $LASTEXITCODE
    }
}

Write-Host "[OK] GitHub Release da san sang: https://github.com/$RepoSlug/releases/tag/$Tag" -ForegroundColor Green

# 9. Best-effort instant GHub Store sync trigger
Write-Host ""
Write-Host "[GHUB] Dang kich hoat dong bo GHub Store..." -ForegroundColor Cyan
$prevEap = $ErrorActionPreference
$ErrorActionPreference = "Continue"
& gh workflow run sync_external_apps.yml --repo truonggiangle1997/ghub_store 2>&1 | Out-Null
$syncTriggered = ($LASTEXITCODE -eq 0)
$ErrorActionPreference = $prevEap
if ($syncTriggered) {
    Write-Host "[OK] Da kich hoat dong bo GHub Store ngay lap tuc!" -ForegroundColor Green
} else {
    Write-Host "[INFO] Release da len GitHub thanh cong. GHub Store se tu dong dong bo trong toi da ~15 phut." -ForegroundColor Yellow
}

Write-Host ""
Write-Host "HOAN TAT PHAT HANH $Tag!" -ForegroundColor Green
