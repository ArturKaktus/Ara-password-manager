; Установщик «Менеджера паролей Ara» (Inno Setup 6).
;
; Сборка: installer\windows\build.ps1 — он читает версию из файла VERSION
; в корне репозитория, публикует self-contained-сборку UI (win-x64,
; .NET встроен) и вызывает ISCC:
;   powershell -ExecutionPolicy Bypass -File installer\windows\build.ps1
;
; Приложение работает без прав администратора (устанавливается в
; профиль пользователя); драйвер устройства ставится из самого
; приложения — кнопка в настройках повышает права через UAC.

#define MyAppName "Ara Password Manager"
#define MyAppNameRu "Менеджер паролей Ara"
#define MyAppExeName "AraPM.Desktop.exe"
#define MyAppPublisher "Milovidov Artur"

; Версия берётся из файла VERSION (единый источник для ядра, UI и
; установщика) и передаётся ISCC параметром /DMyAppVersion=...
#ifndef MyAppVersion
  #error MyAppVersion не задан — собирайте через installer\windows\build.ps1
#endif

[Setup]
AppId={{5F3480F5-45E6-4133-A73D-B3311B0F7DD6}
AppName={#MyAppNameRu}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={localappdata}\Programs\Ara Password Manager
DefaultGroupName={#MyAppNameRu}
DisableProgramGroupPage=yes
OutputDir=..\..\dist
OutputBaseFilename=AraPM-Setup-{#MyAppVersion}
Compression=lzma2/max
SolidCompression=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
WizardStyle=modern
SetupIconFile=..\..\ui\AraPM.Desktop\Assets\ara-logo.ico
UninstallDisplayIcon={app}\{#MyAppExeName}
ArchitecturesInstallIn64BitMode=x64compatible

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
; Self-contained-публикация UI (win-x64): .NET-рантайм встроен, система
; чистая — работать будет. Плюс драйверы (Drivers\), мост ядра
; (Native\ara-bridge.exe), локали ru\.
Source: "..\..\ui\AraPM.Desktop\bin\publish-win-x64\*"; DestDir: "{app}"; \
    Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#MyAppNameRu}"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\Удалить {#MyAppNameRu}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppNameRu}"; Filename: "{app}\{#MyAppExeName}"; \
    Tasks: desktopicon

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "{cm:LaunchProgram,{#StringChange(MyAppNameRu, '&', '&&')}}"; \
    Flags: nowait postinstall skipifsilent
