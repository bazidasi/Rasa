; rasa — per-user Inno Setup installer (no admin, no VC redist).
;
; Build:  iscc iscc.exe installer\installer.iss
; Override version/output for CI:
;         iscc installer\installer.iss /DAppVersion=0.3.1 /DSourceDir=<exe-dir>
; The exe (static CRT) + LICENSE + NOTICE + SHA256SUMS.txt are staged by the
; caller (CI/release pipeline or dist\). Default source dir: ..\dist

#ifndef AppVersion
  #define AppVersion "0.3.1"
#endif
#ifndef SourceDir
  #define SourceDir "..\dist"
#endif

#define AppName "rasa"
#define AppExeName "rasa.exe"
#define AppPublisher "Rasa contributors"
#define AppURL "https://github.com/bazidasi/Rasa"

[Setup]
AppId={{8E4A1C2D-7B3F-4E5A-9C1D-2F6A8B0E4D51}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}
AppUpdatesURL={#AppURL}
DefaultDirName={localappdata}\Programs\rasa
DefaultGroupName=rasa
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
; Short per-user path avoids deep/space exe-path failures; MinVersion = Win10.
MinVersion=10.0
LicenseFile={#SourceDir}\LICENSE
InfoBeforeFile={#SourceDir}\NOTICE
OutputDir=Output
OutputBaseFilename=rasa-setup-{#AppVersion}
SetupIconFile={#SourceDir}\..\assets\dictor.ico
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\{#AppExeName}
ArchitecturesInstallIn64BitMode=x64compatible
ShowTasksTreeLines=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
; Opt-in only (unchecked by default): a registry failure must never abort a
; default/silent install. The app's own Settings switch can enable it later.
Name: "autostart"; Description: "Start rasa with Windows (adds a per-user Run key)"; GroupDescription: "Startup:"; Flags: unchecked

[Files]
Source: "{#SourceDir}\{#AppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\NOTICE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\SHA256SUMS.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Run]
; Optional: launch on finish (not by default in silent mode).
Filename: "{app}\{#AppExeName}"; Description: "Launch rasa"; Flags: nowait postinstall skipifsilent

[Registry]
; Optional autostart (task "autostart"): per-user Run key, no admin.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "rasa"; ValueData: """{app}\{#AppExeName}"""; Flags: uninsdeletevalue; Tasks: autostart

[UninstallRun]
; Stop a running instance so uninstall can replace/delete the exe cleanly.
Filename: "taskkill.exe"; Parameters: "/F /IM {#AppExeName}"; Flags: runhidden waituntilterminated; RunOnceId: "KillDictorFA"
