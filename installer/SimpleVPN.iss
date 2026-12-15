; simpleVPN Installer Script (Inno Setup 6)
; Compiles the 100% Rust client into a standalone Windows Setup executable

#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\dist\app"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist\releases"
#endif

#define AppName       "simpleVPN"
#define AppPublisher  "simpleVPN"
#define AppExe        "simplevpn-app.exe"
#define ServiceExe    "simplevpn-service.exe"

[Setup]
AppId={{D68F23A1-7C4E-462B-9831-29E1B855D211}
AppName={#AppName}
AppVersion={#AppVersion}
VersionInfoVersion={#AppVersion}
VersionInfoProductVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
UninstallDisplayIcon={app}\app.ico
SetupIconFile={#SourceDir}\app.ico
OutputDir={#OutputDir}
OutputBaseFilename=simpleVPN-Setup-v{#AppVersion}-win-x64
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"
Name: "addtopath"; Description: "Add 'vpn' and 'simplevpn-app' commands to System PATH"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "{#SourceDir}\{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\{#ServiceExe}"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\wintun.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\app.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#SourceDir}\VERSION"; DestDir: "{app}"; Flags: ignoreversion skipifsourcedoesntexist
Source: "{#SourceDir}\config.default.json"; DestDir: "{commonappdata}\{#AppName}"; DestName: "config.json"; Flags: onlyifdoesntexist uninsneveruninstall

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\app.ico"
Name: "{group}\{cm:UninstallProgram,{#AppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\app.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "taskkill.exe"; Parameters: "/F /IM {#AppExe}"; Flags: runhidden waituntilterminated; RunOnceId: "StopSimpleVpnApp"
Filename: "taskkill.exe"; Parameters: "/F /IM vpn.exe"; Flags: runhidden waituntilterminated; RunOnceId: "StopSimpleVpnAlias"
Filename: "taskkill.exe"; Parameters: "/F /IM {#ServiceExe}"; Flags: runhidden waituntilterminated; RunOnceId: "StopSimpleVpnService"

[UninstallDelete]
Type: files; Name: "{app}\vpn.exe"
Type: filesandordirs; Name: "{app}\logs"

[Code]
const
  EnvKey = 'SYSTEM\CurrentControlSet\Control\Session Manager\Environment';

procedure AddToSystemPath(Dir: string);
var
  Paths: string;
begin
  if not RegQueryStringValue(HKEY_LOCAL_MACHINE, EnvKey, 'Path', Paths) then
    Paths := '';
  if Pos(';' + Uppercase(Dir) + ';', ';' + Uppercase(Paths) + ';') = 0 then
  begin
    if (Length(Paths) > 0) and (Paths[Length(Paths)] <> ';') then
      Paths := Paths + ';';
    Paths := Paths + Dir;
    RegWriteStringValue(HKEY_LOCAL_MACHINE, EnvKey, 'Path', Paths);
  end;
end;

procedure RemoveFromSystemPath(Dir: string);
var
  Paths, UpperPaths, Target: string;
  P: Integer;
begin
  if not RegQueryStringValue(HKEY_LOCAL_MACHINE, EnvKey, 'Path', Paths) then
    Exit;
  UpperPaths := ';' + Uppercase(Paths) + ';';
  Target := ';' + Uppercase(Dir) + ';';
  P := Pos(Target, UpperPaths);
  if P > 0 then
  begin
    Delete(Paths, P, Length(Dir) + 1);
    if (Length(Paths) > 0) and (Paths[1] = ';') then Delete(Paths, 1, 1);
    if (Length(Paths) > 0) and (Paths[Length(Paths)] = ';') then Delete(Paths, Length(Paths), 1);
    RegWriteStringValue(HKEY_LOCAL_MACHINE, EnvKey, 'Path', Paths);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Exec('taskkill.exe', '/F /IM {#AppExe}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('taskkill.exe', '/F /IM vpn.exe', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Exec('taskkill.exe', '/F /IM {#ServiceExe}', '', SW_HIDE, ewWaitUntilTerminated, ResultCode);
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  ResultCode: Integer;
  AppPath, VpnAlias: string;
begin
  if CurStep = ssPostInstall then
  begin
    AppPath := ExpandConstant('{app}\{#AppExe}');
    VpnAlias := ExpandConstant('{app}\vpn.exe');
    DeleteFile(VpnAlias);
    if not Exec('cmd.exe', '/c mklink /H "' + VpnAlias + '" "' + AppPath + '"', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) or not FileExists(VpnAlias) then
      CopyFile(AppPath, VpnAlias, False);
    if WizardIsTaskSelected('addtopath') then
      AddToSystemPath(ExpandConstant('{app}'));
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usPostUninstall then
    RemoveFromSystemPath(ExpandConstant('{app}'));
end;
