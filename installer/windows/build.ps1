<#
.SYNOPSIS
    Сборка Windows-инсталлятора «Менеджера паролей Ara» (Inno Setup .exe):
    1. Версия берётся из файла VERSION в корне репозитория.
    2. UI публикуется self-contained (win-x64) — .NET-рантайм встроен,
       на целевой системе .NET ставить не нужно.
    3. Inno Setup компилирует installer\windows\AraPM.iss в dist\.

.DESCRIPTION
    Собирает всё одной командой: пересобирает мост ядра (cargo),
    кладёт его в ui\AraPM.Desktop\Native\, публикует UI self-contained
    и компилирует Inno Setup .exe в dist\.

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File installer\windows\build.ps1
#>

$ErrorActionPreference = "Stop"

# Скрипт лежит в installer\windows\, поэтому корень репозитория - на два
# уровня выше (Split-Path не принимает -Parent дважды - вложенный вызов).
$RepoRoot = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$UiDir = Join-Path $RepoRoot "ui\AraPM.Desktop"
$Csproj = Join-Path $UiDir "AraPM.Desktop.csproj"
$PublishDir = Join-Path $UiDir "bin\publish-win-x64"
$DistDir = Join-Path $RepoRoot "dist"
$Iscc = Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"

# --- 1. Версия из единого источника (VERSION в корне) ---
$version = ([System.IO.File]::ReadAllText((Join-Path $RepoRoot "VERSION"))).Trim()
if (-not $version) { throw "VERSION file is empty" }
Write-Host "Version: $version" -ForegroundColor Cyan

# --- 2. Пересборка моста ядра: cargo build + копия в Native\ ---
# Делегируем scripts\build.ps1 -SkipDotnet: он синхронизирует версию
# из VERSION, собирает ara-bridge и кладёт его в ui\...\Native\.
$CoreScript = Join-Path $RepoRoot "scripts\build.ps1"
Write-Host "`n--- Rebuilding core bridge ---" -ForegroundColor Yellow
& powershell -ExecutionPolicy Bypass -File $CoreScript -SkipDotnet
if ($LASTEXITCODE -ne 0) { throw "Core build failed" }

# --- 3. Мост ядра должен быть на месте ---
$Bridge = Join-Path $UiDir "Native\ara-bridge.exe"
if (-not (Test-Path $Bridge)) {
    throw "ara-bridge.exe not found in Native\."
}

# --- 4. Self-contained публикация ---
Write-Host "`n--- Publishing (self-contained win-x64) ---" -ForegroundColor Yellow
dotnet publish $Csproj -c Release -r win-x64 --self-contained true -o $PublishDir
if ($LASTEXITCODE -ne 0) { throw "dotnet publish failed" }
Write-Host "  Publish: OK" -ForegroundColor Green

# --- 5. Установщик ---
if (-not (Test-Path $Iscc)) { throw "ISCC.exe not found (Inno Setup 6)" }
New-Item -ItemType Directory -Path $DistDir -Force | Out-Null

Write-Host "`n--- Compiling installer ---" -ForegroundColor Yellow
& $Iscc "/DMyAppVersion=$version" (Join-Path $PSScriptRoot "AraPM.iss")
if ($LASTEXITCODE -ne 0) { throw "ISCC failed" }

$setup = Join-Path $DistDir "AraPM-Setup-$version.exe"
Write-Host "`n=== Done ===" -ForegroundColor Cyan
Write-Host "Installer: $setup" -ForegroundColor Gray
