; Monet installer (Inno Setup 6). Build with tools\build-installer.ps1.
#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppId={{6F1B2C84-5D0E-4B7A-9C3D-4D0A7E1F9A21}
AppName=Monet
AppVersion={#AppVersion}
AppPublisher=Monet
DefaultDirName={localappdata}\Programs\Monet
DefaultGroupName=Monet
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=Monet-Setup-{#AppVersion}
SetupIconFile=..\assets\monet.ico
UninstallDisplayIcon={app}\monet.exe
UninstallDisplayName=Monet
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=no
RestartApplications=no

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; GroupDescription: "Shortcuts:"
Name: "startup"; Description: "Start Monet when I sign in to Windows"; GroupDescription: "Startup:"

[Files]
Source: "..\target\release\monet.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\monet.ico"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
; The Start Menu entry is what Monet's own app drawer lists.
Name: "{autoprograms}\Monet"; Filename: "{app}\monet.exe"; IconFilename: "{app}\monet.ico"
Name: "{autodesktop}\Monet"; Filename: "{app}\monet.exe"; IconFilename: "{app}\monet.ico"; Tasks: desktopicon

[Run]
; Monet writes its own start-up entry, and repairs it later if it goes missing.
Filename: "{app}\monet.exe"; Parameters: "--autostart on"; Flags: runhidden; Tasks: startup
Filename: "{app}\monet.exe"; Parameters: "--autostart off"; Flags: runhidden; Tasks: not startup
Filename: "{app}\monet.exe"; Description: "Start Monet now"; Flags: nowait postinstall skipifsilent
; An update from inside Monet is silent, and brings Monet back itself.
Filename: "{app}\monet.exe"; Flags: nowait; Check: Relaunch

[UninstallRun]
Filename: "{app}\monet.exe"; Parameters: "--autostart off"; Flags: runhidden; RunOnceId: "Autostart"
; Monet hides the Windows taskbar: bring it back.
Filename: "{app}\monet.exe"; Parameters: "--show-taskbar"; Flags: runhidden; RunOnceId: "ShowTaskbar"

[Code]
function Relaunch(): Boolean;
begin
  Result := ExpandConstant('{param:relaunch|0}') = '1';
end;

procedure StopMonet();
var
  code: Integer;
begin
  Exec(ExpandConstant('{sys}\taskkill.exe'), '/F /IM monet.exe', '', SW_HIDE, ewWaitUntilTerminated, code);
  Sleep(600);
end;

function InitializeSetup(): Boolean;
begin
  StopMonet();
  Result := True;
end;

function InitializeUninstall(): Boolean;
begin
  StopMonet();
  Result := True;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
  begin
    if (not UninstallSilent) and
       (MsgBox('Also remove Monet''s settings, snippets and saved sign-in?', mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
      DelTree(ExpandConstant('{userappdata}\Monet'), True, True, True);
  end;
end;
