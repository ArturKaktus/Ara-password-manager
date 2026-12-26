<#
.SYNOPSIS
    Полная сборка проекта Ara-Password-Manager:
    1. Rust-воркспейс (release-бинарь ara-bridge.exe)
    2. Копирование моста в ui\AraPM.Desktop\Native\
    3. .NET-сборка Avalonia-приложения

.DESCRIPTION
    Скрипт собирает все компоненты в единое рабочее состояние.
    UI-приложение ожидает найти ara-bridge.exe в папке Native\.

.EXAMPLE
    .\scripts\build.ps1          # полная сборка
    .\scripts\build.ps1 -SkipRust  # только UI (если Rust уже собран)
    .\scripts\build.ps1 -SkipDotnet # только Rust
#>

param(
    [switch]$SkipRust,
    [switch]$SkipDotnet,
    [string]$Configuration = "Release"
)

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path $PSScriptRoot -Parent
$RustDir = Join-Path $RepoRoot "rust"
$UiDir = Join-Path $RepoRoot "ui\AraPM.Desktop"
$NativeDir = Join-Path $UiDir "Native"

# --- 0. Версия: единственный источник - файл VERSION в корне репозитория ---
# Синхронизируем rust/Cargo.toml (cargo не умеет читать версию из файла,
# поэтому записываем её сюда же). UI-проект читает VERSION сам, а
# установщик - из csproj.
$VersionFile = Join-Path $RepoRoot "VERSION"
if (-not (Test-Path $VersionFile)) { throw "VERSION file not found in $RepoRoot" }
$version = ([System.IO.File]::ReadAllText($VersionFile)).Trim()
$CargoManifest = Join-Path $RustDir "Cargo.toml"
# Читаем и пишем через .NET: UTF-8 без BOM, иначе кириллица в комментариях
# Cargo.toml побьётся (Get-Content в Windows PowerShell читает как ANSI).
$cargoText = [System.IO.File]::ReadAllText($CargoManifest)
$cargoText = $cargoText -replace '(?m)^version = "[^"]*"', "version = `"$version`""
[System.IO.File]::WriteAllText($CargoManifest, $cargoText, (New-Object System.Text.UTF8Encoding($false)))
Write-Host "Version: $version (synced to rust/Cargo.toml)" -ForegroundColor Cyan

Write-Host "=== Ara PM Build ===" -ForegroundColor Cyan

# --- 1. Rust ---
if (-not $SkipRust) {
    Write-Host "`n--- Building Rust workspace ---" -ForegroundColor Yellow
    
    # Убедиться что cargo на PATH
    $CargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
    if (-not (Test-Path (Join-Path $CargoBin "cargo.exe"))) {
        throw "Rust toolchain not found. Install: winget install Rustlang.Rustup"
    }
    
    $env:PATH = "$CargoBin;$env:PATH"
    
    # Сборка (release по умолчанию, можно debug через -Configuration Debug)
    Push-Location $RustDir
    try {
        cargo build --release -p ara-bridge
        if ($LASTEXITCODE -ne 0) {
            throw "Rust build failed"
        }
    }
    finally {
        Pop-Location
    }
    
    Write-Host "  Rust build: OK" -ForegroundColor Green
}

# --- 2. Copy bridge to Native ---
Write-Host "`n--- Copying bridge to UI Native folder ---" -ForegroundColor Yellow

$BridgeExe = Join-Path $RustDir "target\release\ara-bridge.exe"
if (-not (Test-Path $BridgeExe)) {
    $BridgeExe = Join-Path $RustDir "target\debug\ara-bridge.exe"
}

if (-not (Test-Path $BridgeExe)) {
    throw "ara-bridge.exe not found. Run with -SkipRust=`$false first."
}

if (-not (Test-Path $NativeDir)) {
    New-Item -ItemType Directory -Path $NativeDir -Force | Out-Null
}

Copy-Item $BridgeExe (Join-Path $NativeDir "ara-bridge.exe") -Force
Write-Host "  Bridge copied: OK" -ForegroundColor Green

# --- 3. .NET UI ---
if (-not $SkipDotnet) {
    Write-Host "`n--- Building .NET UI ---" -ForegroundColor Yellow
    
    Push-Location $UiDir
    try {
        # restore + build одной командой; при успехе LASTEXITCODE = 0
        dotnet build -c $Configuration
        if ($LASTEXITCODE -ne 0) {
            throw ".NET build failed"
        }
    }
    finally {
        Pop-Location
    }
    
    Write-Host "  UI build: OK" -ForegroundColor Green
}

Write-Host "`n=== Build complete ===" -ForegroundColor Cyan
Write-Host "Bridge: $NativeDir\ara-bridge.exe"
Write-Host "UI:     $(Join-Path $UiDir "bin\$Configuration")" -ForegroundColor Gray