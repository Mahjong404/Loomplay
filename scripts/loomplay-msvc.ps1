param(
    [ValidateSet('All', 'Fmt', 'Inv01', 'Clippy', 'Test', 'Build', 'Check')]
    [string]$Action = 'All',
    [switch]$Release,
    [switch]$Locked
)

$ErrorActionPreference = 'Stop'
$repoRoot = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$toolchain = '1.100.1-x86_64-pc-windows-msvc'
$rustRoot = Join-Path $env:USERPROFILE ".rustup\toolchains\$toolchain\bin"
$cargo = Join-Path $rustRoot 'cargo.exe'
$rustc = Join-Path $rustRoot 'rustc.exe'
if (!(Test-Path -LiteralPath $cargo)) { throw "Missing $cargo" }

$vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vsPath = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vsPath) { throw "Visual Studio x64 MSVC Build Tools not found" }
$vsDevCmd = Join-Path $vsPath 'Common7\Tools\VsDevCmd.bat'
$environment = & $env:ComSpec /d /s /c "call `"$vsDevCmd`" -no_logo -arch=x64 -host_arch=x64 && set"
foreach ($line in $environment) {
    $sep = $line.IndexOf('=')
    if ($sep -gt 0) {
        [Environment]::SetEnvironmentVariable($line.Substring(0, $sep), $line.Substring($sep + 1), 'Process')
    }
}

$env:PATH = "$rustRoot;$env:PATH"
$env:CARGO = $cargo
$env:RUSTC = $rustc
$env:CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER = (Get-Command link.exe).Source
$env:OS = 'Windows_NT'
Set-Location -LiteralPath $repoRoot

$lockFlag = @()
if ($Locked) { $lockFlag += '--locked' }
$relFlag = @()
if ($Release) { $relFlag += '--release' }

function Invoke-Step([string]$Title, [scriptblock]$Body) {
    Write-Host "==> $Title" -ForegroundColor Cyan
    & $Body
    if ($LASTEXITCODE -ne 0) { throw "Step failed: $Title (exit $LASTEXITCODE)" }
}

if ($Action -in @('All', 'Fmt')) {
    Invoke-Step 'cargo fmt --all -- --check' { & $cargo fmt --all -- --check }
}

if ($Action -in @('All', 'Inv01')) {
    Invoke-Step 'INV-01 zero-gpui check (loom-player-core, loom-mpv)' {
        foreach ($crate in @('loom-player-core', 'loom-mpv')) {
            $tree = (& $cargo tree --quiet --prefix none @lockFlag -p $crate) | Out-String
            if ($LASTEXITCODE -ne 0) { throw "cargo tree failed for $crate" }
            if ($tree -match '(?m)^gpui(\s|_|-)') {
                throw "INV-01 violation: $crate depends on gpui!`n$tree"
            }
        }
    }
}

if ($Action -in @('All', 'Check')) {
    Invoke-Step 'cargo check --workspace --all-targets' { & $cargo check @lockFlag --workspace --all-targets }
}

if ($Action -in @('All', 'Clippy')) {
    Invoke-Step 'cargo clippy --workspace --all-targets -- -D warnings' { & $cargo clippy @lockFlag --workspace --all-targets -- -D warnings }
}

if ($Action -in @('All', 'Test')) {
    Invoke-Step 'cargo test --workspace' { & $cargo test @lockFlag --workspace }
}

if ($Action -in @('All', 'Build')) {
    Invoke-Step 'cargo build --workspace' { & $cargo build @lockFlag --workspace @relFlag }
}

Write-Host "ALL CHECKS PASSED ($Action)" -ForegroundColor Green
