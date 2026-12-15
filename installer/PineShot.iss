; Instalador do PineShot (Inno Setup 6) — instala em C:\Program Files\PineShot
; Compilar:  "C:\Program Files (x86)\Inno Setup 6\ISCC.exe" installer\PineShot.iss
; Pré-requisito: cargo build --release (com CARGO_TARGET_DIR=%LOCALAPPDATA%\PineShot-build)

#define AppName "PineShot"
#define AppVersion "0.1.0"
#define AppPublisher "Pinheiro Soluções"
#define BuildDir GetEnv("LOCALAPPDATA") + "\PineShot-build\release"

[Setup]
AppId={{6B0E8C1A-3F7E-4C55-9C1F-5A8D2B7E4F01}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
AppVerName={#AppName} {#AppVersion}
DefaultDirName={commonpf64}\PineShot
DisableDirPage=yes
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=..\dist
OutputBaseFilename=PineShot-Setup-{#AppVersion}
SetupIconFile=..\assets\PineShot.ico
UninstallDisplayIcon={app}\PineShot.exe
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
CloseApplications=force

[Languages]
Name: "ptbr"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "desktopicon"; Description: "Criar atalho na Área de Trabalho"; Flags: unchecked
Name: "startup"; Description: "Iniciar o PineShot com o Windows"

[Files]
Source: "{#BuildDir}\PineShot.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\PineShot"; Filename: "{app}\PineShot.exe"
Name: "{autodesktop}\PineShot"; Filename: "{app}\PineShot.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "PineShot"; ValueData: """{app}\PineShot.exe"" --silent"; Flags: uninsdeletevalue; Tasks: startup

[Run]
Filename: "{app}\PineShot.exe"; Description: "Abrir o PineShot"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "taskkill.exe"; Parameters: "/F /IM PineShot.exe"; Flags: runhidden; RunOnceId: "KillPineShot"
