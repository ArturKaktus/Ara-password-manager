<#
.SYNOPSIS
    Сборка установщика «Менеджера паролей Ara»:
    1. Версия берётся из ui\AraPM.Desktop.csproj (<Version>).
    2. UI публикуется self-contained (win-x64) — .NET-рантайм встроен,
       на целевой системе .NET ставить не нужно.
    3. Inno Setup компилирует installer\AraPM.iss в dist\.

.DESCRIPTION
    Требуется: dotnet, Inno Setup 6 (ISCC.exe), собранный мост
    ui\AraPM.Desktop\Native\ara-bridge.exe (кладёт scripts\build.ps1).

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File installer\build.ps1
#>

$ErrorActionPreference = "Stop"

$RepoRoot = Split-Path $PSScriptRoot -Parent
$UiDir = Join-Path $RepoRoot "ui\AraPM.Desktop"
$Csproj = Join-Path $UiDir "AraPM.Desktop.csproj"
$PublishDir = Join-Path $UiDir "bin\publish-win-x64"
$DistDir = Join-Path $RepoRoot "dist"
$Iscc = Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"

# --- 1. Версия из приложения ---
[xml]$csprojXml = Get-Content $Csproj
$version = $csprojXml.Project.PropertyGroup.Version
if (-not $version) { throw "Version not found in $Csproj" }
Write-Host "Version: $version" -ForegroundColor Cyan

# --- 2. Мост ядра должен быть на месте ---
$Bridge = Join-Path $UiDir "Native\ara-bridge.exe"
if (-not (Test-Path $Bridge)) {
    throw "ara-bridge.exe not found in Native\. Run scripts\build.ps1 first."
}

# --- 3. Self-contained публикация ---
Write-Host "`n--- Publishing (self-contained win-x64) ---" -ForegroundColor Yellow
dotnet publish $Csproj -c Release -r win-x64 --self-contained true -o $PublishDir
if ($LASTEXITCODE -ne 0) { throw "dotnet publish failed" }
Write-Host "  Publish: OK" -ForegroundColor Green

# --- 4. Установщик ---
if (-not (Test-Path $Iscc)) { throw "ISCC.exe not found (Inno Setup 6)" }
New-Item -ItemType Directory -Path $DistDir -Force | Out-Null

Write-Host "`n--- Compiling installer ---" -ForegroundColor Yellow
& $Iscc "/DMyAppVersion=$version" (Join-Path $PSScriptRoot "AraPM.iss")
if ($LASTEXITCODE -ne 0) { throw "ISCC failed" }

$setup = Join-Path $DistDir "AraPM-Setup-$version.exe"
Write-Host "`n=== Done ===" -ForegroundColor Cyan
Write-Host "Installer: $setup" -ForegroundColor Gray
