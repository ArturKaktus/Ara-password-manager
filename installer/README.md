# Установочники «Менеджера паролей Ara»

## Что нужно на компьютере

| ОС | Инструменты |
|---|---|
| **Windows** | .NET SDK, Inno Setup 6 (`ISCC.exe` в `%LOCALAPPDATA%\Programs\Inno Setup 6\`), собранный мост `ui\AraPM.Desktop\Native\ara-bridge.exe` (кладёт `scripts\build.ps1`) |
| **macOS** | Xcode Command Line Tools, .NET SDK, Rust (cargo) |
| **Linux** | `flatpak`, `flatpak-builder`, .NET SDK, Rust (cargo) |

## Как собирать

Запускать из корня репозитория (скрипты сами находят пути):

**Windows** (в PowerShell):
```powershell
powershell -ExecutionPolicy Bypass -File installer\windows\build.ps1
```

**macOS** (в терминале, на самом Mac):
```bash
./installer/macos/build.sh            # Apple Silicon (по умолчанию)
./installer/macos/build.sh x86_64     # Intel
```

**Linux** (в терминале, на самом Linux):
```bash
./installer/linux/build.sh
```

## Где лежат установочники

Все артефакты складываются в папку `dist\` в корне репозитория:

| ОС | Файл |
|---|---|
| Windows | `dist\AraPM-Setup-1.0.0.exe` |
| macOS | `dist\AraPM-1.0.0-macos-arm64.pkg` (или `-x86_64.pkg`) |
| Linux | `dist\AraPM-1.0.0-linux.x86_64.flatpak` |

Папка `dist\` игнорируется git — артефакты сборки не попадают в репозиторий.