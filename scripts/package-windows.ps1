param(
    [string]$LibMpvDll = "",
    [string]$FfmpegExe = "",
    [string]$ShadersDir = "",
    [switch]$SkipBuild
)

$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
Set-Location -LiteralPath $repoRoot

if (-not $SkipBuild) {
    & (Join-Path $PSScriptRoot 'loomplay-msvc.ps1') -Action Build -Release -Locked
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
}

$exePath = Join-Path $repoRoot 'target\release\loomplay.exe'
if (!(Test-Path -LiteralPath $exePath)) {
    throw "Missing release binary: $exePath"
}

if ([string]::IsNullOrWhiteSpace($LibMpvDll)) {
    $LibMpvDll = Join-Path $repoRoot 'vendor\mpv-dev\libmpv-2.dll'
}
if (!(Test-Path -LiteralPath $LibMpvDll)) {
    throw "Missing libmpv-2.dll at '$LibMpvDll'. Pass -LibMpvDll <path>."
}

$distDir = Join-Path $repoRoot 'target\release\Loomplay-windows-x64'
$zipPath = Join-Path $repoRoot 'target\release\Loomplay-windows-x64.zip'
if (Test-Path -LiteralPath $distDir) { Remove-Item -Recurse -Force -LiteralPath $distDir }
if (Test-Path -LiteralPath $zipPath) { Remove-Item -Force -LiteralPath $zipPath }
New-Item -ItemType Directory -Force -Path $distDir | Out-Null

Copy-Item -LiteralPath $exePath -Destination (Join-Path $distDir 'loomplay.exe')
Copy-Item -LiteralPath $LibMpvDll -Destination (Join-Path $distDir 'libmpv-2.dll')
Copy-Item -LiteralPath (Join-Path $repoRoot 'LICENSE') -Destination (Join-Path $distDir 'LICENSE')
Copy-Item -LiteralPath (Join-Path $repoRoot 'README.md') -Destination (Join-Path $distDir 'README.md')

# Bundle docs/ so README links remain valid inside the portable package
$docsSrc = Join-Path $repoRoot 'docs'
if (Test-Path -LiteralPath $docsSrc) {
    $docsDst = Join-Path $distDir 'docs'
    New-Item -ItemType Directory -Force -Path $docsDst | Out-Null
    Copy-Item -LiteralPath (Join-Path $docsSrc 'README.md') -Destination (Join-Path $docsDst 'README.md')
    foreach ($lang in @('zh_cn', 'en_us')) {
        $langSrc = Join-Path $docsSrc $lang
        if (Test-Path -LiteralPath $langSrc) {
            Copy-Item -Recurse -LiteralPath $langSrc -Destination (Join-Path $docsDst $lang)
        }
    }
}

# Optional FFmpeg bundling for hover timeline thumbnails (fallback: <data_root>/bin/ffmpeg.exe or PATH)
if ([string]::IsNullOrWhiteSpace($FfmpegExe)) {
    $vendorFfmpeg = Join-Path $repoRoot 'vendor\ffmpeg\ffmpeg.exe'
    if (Test-Path -LiteralPath $vendorFfmpeg) {
        $FfmpegExe = $vendorFfmpeg
    }
}
$bundledFfmpeg = $false
if (-not [string]::IsNullOrWhiteSpace($FfmpegExe) -and (Test-Path -LiteralPath $FfmpegExe)) {
    Copy-Item -LiteralPath $FfmpegExe -Destination (Join-Path $distDir 'ffmpeg.exe')
    $bundledFfmpeg = $true
}

# Optional GLSL shader bundle (fallback: <data_root>/shaders/ populated by user)
New-Item -ItemType Directory -Force -Path (Join-Path $distDir 'shaders') | Out-Null
$bundledShaders = $false
if (-not [string]::IsNullOrWhiteSpace($ShadersDir) -and (Test-Path -LiteralPath $ShadersDir)) {
    Copy-Item -Recurse -Force -Path (Join-Path $ShadersDir '*') -Destination (Join-Path $distDir 'shaders')
    $bundledShaders = $true
}

Compress-Archive -Path (Join-Path $distDir '*') -DestinationPath $zipPath -CompressionLevel Optimal
Write-Host "Packaged isolated Windows release:" -ForegroundColor Green
Write-Host "  Dir: $distDir"
Write-Host "  Zip: $zipPath"
Write-Host "  Optional ffmpeg.exe bundled: $bundledFfmpeg (otherwise searches <data_root>/bin/ffmpeg.exe then PATH)"
Write-Host "  Optional shaders bundled:    $bundledShaders (otherwise searches <data_root>/shaders then <exe_dir>/shaders)"
