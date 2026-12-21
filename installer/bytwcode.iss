; BytwCode — Inno Setup 6 installer (per-user, no UAC, auto-restart on update)
; Build:  ISCC.exe /DAppVersion=0.0.1 /DAppTag=v0.0.1-B211226-2-beta bytwcode.iss
; Inputs: src-tauri/target/release/{bytwcode.exe, WebView2Loader.dll} (tauri build --no-bundle)
;         installer/redist/MicrosoftEdgeWebview2Setup.exe (CI downloads, NOT committed)

#define AppName    "BytwCode"
#define AppExeName "bytwcode.exe"
#define AppId      "{{8F7A1C2E-5B3D-4E6F-9A0B-1C2D3E4F5A6B}"

#ifndef AppVersion
  #define AppVersion "0.0.1"
#endif
#ifndef AppTag
  #define AppTag "v0.0.1-dev"
#endif

[Setup]
AppId={#AppId}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} ({#AppTag})
AppPublisher=Bytw
AppPublisherURL=https://github.com/ninokiru/BytwCode
DefaultDirName={localappdata}\Programs\{#AppName}
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
OutputDir=..\src-tauri\target\installer
OutputBaseFilename=BytwCode_{#AppVersion}_x64-setup
SetupIconFile=..\src-tauri\icons\icon.ico
UninstallDisplayIcon={app}\{#AppExeName}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
WizardImageFile=assets\wizard-large.bmp
WizardSmallImageFile=assets\wizard-small.bmp
ChangesEnvironment=yes
CloseApplications=yes
CloseApplicationsFilter={#AppExeName}
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
; Vietnamese is an unofficial Inno translation — shipped in assets/ because
; the choco Inno Setup install does not include it.
Name: "vietnamese"; MessagesFile: "assets\Vietnamese.isl"

[CustomMessages]
english.AddToPath=Add BytwCode to PATH (use `bytwcode` and `mcp-serve` from terminal)
vietnamese.AddToPath=Them BytwCode vao PATH (goi `bytwcode` va `mcp-serve` tu terminal)
english.ContextMenu=Add "Open with BytwCode" to Windows Explorer context menu
vietnamese.ContextMenu=Them "Open with BytwCode" vao menu chuot phai Explorer
english.GroupDev=Developer integration:
vietnamese.GroupDev=Tich hop cong cu lap trinh:

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "addtopath";   Description: "{cm:AddToPath}";         GroupDescription: "{cm:GroupDev}";        Flags: checkedonce
Name: "contextmenu"; Description: "{cm:ContextMenu}";       GroupDescription: "{cm:GroupDev}";        Flags: checkedonce

[Files]
Source: "..\src-tauri\target\release\{#AppExeName}";     DestDir: "{app}"; Flags: ignoreversion
Source: "..\src-tauri\target\release\WebView2Loader.dll"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "redist\MicrosoftEdgeWebview2Setup.exe";          DestDir: "{tmp}"; Flags: deleteafterinstall

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}";  Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

[Registry]
; Explorer context menu on a folder
Root: HKCU; Subkey: "Software\Classes\Directory\shell\BytwCode"; ValueType: string; ValueData: "Open with {#AppName}"; Tasks: contextmenu; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\shell\BytwCode"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#AppExeName}"",0"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\shell\BytwCode\command"; ValueType: string; ValueData: """{app}\{#AppExeName}"" ""%1"""; Tasks: contextmenu
; Explorer context menu on the background of a folder
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\BytwCode"; ValueType: string; ValueData: "Open with {#AppName}"; Tasks: contextmenu; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\BytwCode"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#AppExeName}"",0"; Tasks: contextmenu
Root: HKCU; Subkey: "Software\Classes\Directory\Background\shell\BytwCode\command"; ValueType: string; ValueData: """{app}\{#AppExeName}"" ""%V"""; Tasks: contextmenu

[Run]
; Install the WebView2 runtime when the machine doesn't have it yet
Filename: "{tmp}\MicrosoftEdgeWebview2Setup.exe"; Parameters: "/silent /install"; Flags: skipifdoesntexist runhidden waituntilterminated; Check: NeedWebView2
; Normal launch after an interactive install
Filename: "{app}\{#AppExeName}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; Guaranteed relaunch when the updater runs silent with /RELAUNCH
Filename: "{app}\{#AppExeName}"; Flags: nowait; Check: ShouldRelaunch

[UninstallRun]
; Clean caches only — NEVER touch settings / sessions / checkpoints / audit.log
Filename: "{cmd}"; Parameters: "/C rmdir /S /Q ""{localappdata}\com.bytw.code\cache"""; Flags: runhidden

[Code]
function NeedWebView2(): Boolean;
var
  V: String;
  Found: Boolean;
begin
  Found :=
    (RegQueryStringValue(HKLM, 'SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', V) and (V <> '') and (V <> '0.0.0.0'))
    or (RegQueryStringValue(HKCU, 'SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}', 'pv', V) and (V <> '') and (V <> '0.0.0.0'));
  Result := not Found;
end;

function ShouldRelaunch(): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/RELAUNCH') = 0 then
    begin
      Result := True;
      Exit;
    end;
end;

procedure AddToUserPath(Dir: String);
var
  OldPath: String;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', OldPath) then
    OldPath := '';
  if Pos(';' + Lowercase(Dir) + ';', ';' + Lowercase(OldPath) + ';') > 0 then
    Exit;
  if (OldPath <> '') and (OldPath[Length(OldPath)] <> ';') then
    OldPath := OldPath + ';';
  RegWriteExpandStringValue(HKCU, 'Environment', 'Path', OldPath + Dir);
end;

procedure RemoveFromUserPath(Dir: String);
var
  OldPath, NewPath, Entry: String;
  P: Integer;
begin
  if not RegQueryStringValue(HKCU, 'Environment', 'Path', OldPath) then
    Exit;
  NewPath := '';
  while OldPath <> '' do
  begin
    P := Pos(';', OldPath);
    if P = 0 then begin Entry := OldPath; OldPath := ''; end
    else begin Entry := Copy(OldPath, 1, P - 1); OldPath := Copy(OldPath, P + 1, Length(OldPath)); end;
    if (Entry <> '') and (CompareText(Entry, Dir) <> 0) then
    begin
      if NewPath <> '' then NewPath := NewPath + ';';
      NewPath := NewPath + Entry;
    end;
  end;
  RegWriteExpandStringValue(HKCU, 'Environment', 'Path', NewPath);
end;

procedure CleanLegacyInstall();
var
  Uninst: String;
  RC: Integer;
begin
  // Best-effort removal of a previous Tauri NSIS install — never blocks setup
  if RegQueryStringValue(HKCU, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\BytwCode', 'UninstallString', Uninst)
     or RegQueryStringValue(HKCU, 'SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\bytwcode', 'UninstallString', Uninst) then
  begin
    Uninst := RemoveQuotes(Uninst);
    if FileExists(Uninst) then
      Exec(Uninst, '/S', '', SW_HIDE, ewWaitUntilTerminated, RC);
  end;
end;

function InitializeSetup(): Boolean;
begin
  CleanLegacyInstall();
  Result := True; // continue setup
end;

procedure CurStepChanged(CurStep: TSetupStep);
begin
  if (CurStep = ssPostInstall) and WizardIsTaskSelected('addtopath') then
    AddToUserPath(ExpandConstant('{app}'));
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveFromUserPath(ExpandConstant('{app}'));
end;
