param(
    [string]$BinDir = "target/release",
    [string]$OutDir = "packaging/windows/dist",
    [string]$Version = "0.1.0"
)

$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path

function Resolve-RepoPath {
    param([string]$InputPath)
    if ([System.IO.Path]::IsPathRooted($InputPath)) {
        return $InputPath
    }
    return (Join-Path $RepoRoot $InputPath)
}

$ResolvedBinDir = Resolve-RepoPath $BinDir
$ResolvedOutDir = Resolve-RepoPath $OutDir

$DesktopExe = Join-Path $ResolvedBinDir "worldtree-desktop.exe"
$CliExe = Join-Path $ResolvedBinDir "worldtree-cli.exe"
$IconPath = Join-Path $RepoRoot "src-tauri\icons\icon.ico"
$SeedCorpusDir = Join-Path $RepoRoot "seed-corpus"
$ReadmePath = Join-Path $RepoRoot "README.md"

if (-not (Test-Path -Path $DesktopExe -PathType Leaf)) {
    Write-Error "Missing release binary: $DesktopExe"
    exit 1
}
if (-not (Test-Path -Path $CliExe -PathType Leaf)) {
    Write-Error "Missing release binary: $CliExe"
    exit 1
}
if (-not (Test-Path -Path $IconPath -PathType Leaf)) {
    Write-Error "Missing application icon: $IconPath"
    exit 1
}
if (-not (Test-Path -Path $SeedCorpusDir -PathType Container)) {
    Write-Error "Missing seed-corpus directory: $SeedCorpusDir"
    exit 1
}

$PackageName = "worldtree-$Version-windows-x86_64"
$StageRoot = Join-Path $ResolvedOutDir "stage\$PackageName"
$ZipPath = Join-Path $ResolvedOutDir "$PackageName.zip"

if (Test-Path $StageRoot) {
    Remove-Item -Path $StageRoot -Recurse -Force
}
New-Item -ItemType Directory -Path $StageRoot -Force | Out-Null
New-Item -ItemType Directory -Path $ResolvedOutDir -Force | Out-Null

Copy-Item -Path $DesktopExe -Destination (Join-Path $StageRoot "worldtree-desktop.exe") -Force
Copy-Item -Path $CliExe -Destination (Join-Path $StageRoot "worldtree-cli.exe") -Force
Copy-Item -Path $IconPath -Destination (Join-Path $StageRoot "icon.ico") -Force
Copy-Item -Path $SeedCorpusDir -Destination (Join-Path $StageRoot "seed-corpus") -Recurse -Force

if (Test-Path -Path $ReadmePath -PathType Leaf) {
    Copy-Item -Path $ReadmePath -Destination (Join-Path $StageRoot "README.md") -Force
}

if (Test-Path $ZipPath) {
    Remove-Item -Path $ZipPath -Force
}

Compress-Archive -Path (Join-Path $StageRoot "*") -DestinationPath $ZipPath -CompressionLevel Optimal -Force
Remove-Item -Path (Join-Path $ResolvedOutDir "stage") -Recurse -Force

Write-Host "Created Windows package: $ZipPath"
Get-Item $ZipPath | Select-Object Name, Length, FullName
