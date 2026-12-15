#ifndef MyAppVersion
  #define MyAppVersion "1.0.0"
#endif
#ifndef MyExeSource
  #define MyExeSource "..\target\release\hau_sticky_notes.exe"
#endif
#ifndef MyIconSource
  #define MyIconSource "..\app_icon.ico"
#endif
#ifndef MyOutputDir
  #define MyOutputDir "..\dist\v1.0.0"
#endif
#ifndef MyOutputBaseFilename
  #define MyOutputBaseFilename "hau_sticky_notes-windows-setup"
#endif

[Setup]
AppId={{7E4D2A1B-9C3F-4E8A-B5D6-1F2A3B4C5D6E}
AppName=HAU Sticky Notes
AppVersion={#MyAppVersion}
AppVerName=HAU Sticky Notes {#MyAppVersion}
AppPublisher=HAU
DefaultDirName={localappdata}\GHub\Apps\hau_sticky_notes
DefaultGroupName=HAU Sticky Notes
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir={#MyOutputDir}
OutputBaseFilename={#MyOutputBaseFilename}
SetupIconFile={#MyIconSource}
UninstallDisplayIcon={app}\hau_sticky_notes.exe
UninstallDisplayName=HAU Sticky Notes
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#MyExeSource}"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\HAU Sticky Notes"; Filename: "{app}\hau_sticky_notes.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\HAU Sticky Notes"; Filename: "{app}\hau_sticky_notes.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\hau_sticky_notes.exe"; Description: "{cm:LaunchProgram,HAU Sticky Notes}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "reg.exe"; Parameters: "delete ""HKCU\Software\Microsoft\Windows\CurrentVersion\Run"" /v ""HAU Sticky Notes"" /f"; Flags: runhidden; RunOnceId: "RemoveHAUStickyNotesAutostart"
