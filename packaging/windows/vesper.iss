; Installer for the current user only, so it never asks for an administrator.
; Built by scripts/package_windows.ps1, which passes Version, Exe and OutDir.

#define AppGuid "0F3B8C52-6E0B-4C7E-9D39-6B7C1C2A5E84"

[Setup]
; src/update/single_file.rs knows this id too.
AppId={{{#AppGuid}}
AppName=Vesper
AppVersion={#Version}
AppPublisher=Vesper
AppPublisherURL=https://github.com/ESAK9781/vesper
UninstallDisplayName=Vesper
UninstallDisplayIcon={app}\Vesper.exe
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\Vesper
DisableDirPage=yes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
CloseApplications=yes
RestartApplications=no
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
SetupIconFile=vesper.ico
OutputDir={#OutDir}
OutputBaseFilename=Vesper-windows-x64-setup

[Tasks]
Name: desktopicon; Description: "Put a shortcut on the desktop"; Flags: unchecked

[Files]
Source: "{#Exe}"; DestDir: "{app}"; DestName: "Vesper.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Vesper"; Filename: "{app}\Vesper.exe"
Name: "{autodesktop}\Vesper"; Filename: "{app}\Vesper.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Vesper.exe"; Description: "Open Vesper"; Flags: nowait postinstall skipifsilent

; Left by the self-updater. The reader's notes are kept.
[UninstallDelete]
Type: files; Name: "{app}\Vesper.exe.*.old"
Type: filesandordirs; Name: "{app}\.Vesper.exe.update"
