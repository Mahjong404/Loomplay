param(
    [string]$LibMpvDll = "",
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

Compress-Archive -Path (Join-Path $distDir '*') -DestinationPath $zipPath -CompressionLevel Optimal
Write-Host "Packaged isolated Windows release:" -ForegroundColor Green
Write-Host "  Dir: $distDir"
Write-Host "  Zip: $zipPath"
