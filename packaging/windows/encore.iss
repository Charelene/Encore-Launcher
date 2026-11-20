; Encore's Windows installer (Inno Setup 6). Build with packaging\windows\build.ps1, which builds the release exes (or takes signed ones)
; and passes:
;   /DAppVersion=<x.y.z>       the workspace version (Cargo.toml [workspace.package] version, = encore_core::VERSION)
;   /DAppExe=<path>            encore-launcher.exe, the app
;   /DStubExe=<path>           encore-stub.exe, the stub
;   /DNotice=<path>            (optional) THIRD-PARTY-NOTICES.txt
; Output: EncoreSetup-<AppVersion>.exe
;
; Per user, no admin: {localappdata}\Programs\Encore, uninstall entry under HKCU.
;
; Layout (encore-stub): {app}\Encore.exe is the stub, which the shortcuts start; it starts the newest healthy {app}\versions\<v>\Encore.exe.
; Setup installs its own version there; a running Encore adds newer ones itself (selfupdate.rs prepare) and restarts into them, so after
; the first install Setup only runs again for a new stub. An install of 2.0.x (the app itself as {app}\Encore.exe) becomes this layout in
; place: the same shortcuts now start the stub.
;
; Command line (Inno Setup's own switches): /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /CLOSEAPPLICATIONS for an update by Setup (an Encore
; outside this layout, or 2.0.x reading FH3MP's releases). /CLOSEAPPLICATIONS lets the Restart Manager close a running Encore that holds
; the old files; RestartApplications is off, so it is not started again by the Restart Manager.
; Relaunch: /RELAUNCH (this script's own switch, read in [Code] RelaunchRequested). On a silent run with /RELAUNCH, Encore.exe is started
; when Setup finishes (the second [Run] entry, as the original user). A silent run without it starts nothing. An interactive run offers
; the usual "Launch Encore" checkbox on the last page instead.
;
; Uninstall removes what Setup installed (the stub, LICENSE.txt, licenses\, the notices, the shortcuts, the uninstall entry) and
; {app}\versions, which holds Setup's version and every update after it. %APPDATA%\Encore (settings, logs, chat), %LOCALAPPDATA%\Encore
; (the cache and the Azimuth folder with the player's saves), %APPDATA%\FH2MP and the account key in the Windows Credential Manager
; (fh2mp-launcher / identity-v1) all stay.
;
; The FH2MP Launcher (the Python launcher, FH2MP launcher/packaging/fh2mp.iss) is replaced only by a build with /DReplaceOldLauncher
; (build.ps1 -ReplaceOldLauncher): see RemoveOldLauncher in [Code]. Off for now: Encore ships with FH3MP and runs Forza Horizon 3 only,
; FH2MP players keep their launcher (the user, 2026-11-17).

#ifndef AppVersion
  #error Pass /DAppVersion=<version> (build.ps1 reads it from Cargo.toml)
#endif
#ifndef AppExe
  #error Pass /DAppExe=<path to encore-launcher.exe>
#endif
#ifndef StubExe
  #error Pass /DStubExe=<path to encore-stub.exe>
#endif
; The FH2MP Launcher's AppId, display name, exe and start menu folder, from FH2MP launcher/packaging/fh2mp.iss. Overridable only so a
; test build can remove a fake install instead of a real one (build.ps1 -OldAppId).
#ifndef OldAppId
  #define OldAppId "{6F0A2C1E-5B61-4E0B-9A55-0F42D0001000}"
#endif
#ifndef OldName
  #define OldName "FH2MP Launcher"
#endif
#ifndef OldExe
  #define OldExe "fh2mp-launcher.exe"
#endif
#ifndef NumericVersion
  #define NumericVersion "0.0.0.0"
#endif

[Setup]
; Encore's AppId: fixed forever, upgrades and the uninstall entry are keyed on it.
AppId={{8406DA2B-79F2-4863-927B-4BB52E1CD840}
AppName=Encore
AppVersion={#AppVersion}
AppVerName=Encore {#AppVersion}
AppPublisher=FH2MP
AppPublisherURL=https://forza.scuffed.af
AppSupportURL=https://github.com/Charelene/Encore
AppUpdatesURL=https://github.com/Charelene/Encore/releases
VersionInfoVersion={#NumericVersion}
VersionInfoProductName=Encore
VersionInfoDescription=Encore Setup
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\Encore
DisableDirPage=auto
DisableProgramGroupPage=yes
DisableReadyPage=yes
UsedUserAreasWarning=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir=..\..\dist
OutputBaseFilename=EncoreSetup-{#AppVersion}
SetupIconFile=..\..\assets\encore.ico
UninstallDisplayIcon={app}\Encore.exe
UninstallDisplayName=Encore
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
SetupMutex=EncoreSetup-8406DA2B
; the log goes to %TEMP%\Setup Log <date> #<n>.txt: a silent self-update that went wrong leaves its trace there
SetupLogging=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[InstallDelete]
; Setup's own version starts fresh: what the stub noted about an earlier copy of it (encore-stub .tried, .bad) goes
Type: files; Name: "{app}\versions\{#AppVersion}\.tried"
Type: files; Name: "{app}\versions\{#AppVersion}\.bad"

[Files]
Source: "{#StubExe}"; DestDir: "{app}"; DestName: "Encore.exe"; Flags: ignoreversion
Source: "{#AppExe}"; DestDir: "{app}\versions\{#AppVersion}"; DestName: "Encore.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
; the licences of what Encore.exe carries from others: Dear ImGui (Omar Cornut, MIT), compiled in with the Guide over the dash
; (crates/encore-guide), and Material Icons (Google, Apache-2.0), the Guide's and the dash's icon font
Source: "..\..\guide\third_party\imgui\LICENSE.txt"; DestDir: "{app}\licenses"; DestName: "Dear ImGui.txt"; Flags: ignoreversion
Source: "..\..\guide\third_party\material-icons\LICENSE"; DestDir: "{app}\licenses"; DestName: "Material Icons.txt"; Flags: ignoreversion
#ifdef Notice
Source: "{#Notice}"; DestDir: "{app}"; DestName: "THIRD-PARTY-NOTICES.txt"; Flags: ignoreversion
#endif

[UninstallDelete]
; every version, Setup's and the updates a running Encore added after it, with the stub's notes and log
Type: filesandordirs; Name: "{app}\versions"

[Icons]
Name: "{autoprograms}\Encore"; Filename: "{app}\Encore.exe"
Name: "{autodesktop}\Encore"; Filename: "{app}\Encore.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Encore.exe"; Description: "{cm:LaunchProgram,Encore}"; Flags: nowait postinstall skipifsilent
; the self-update's relaunch: silent runs with /RELAUNCH only (RelaunchRequested is false on interactive runs, so no second checkbox)
Filename: "{app}\Encore.exe"; Flags: nowait postinstall runasoriginaluser; Check: RelaunchRequested

[Code]
const
  OldUninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#OldAppId}_is1';
  ErrorElevationRequired = 740;

function RelaunchRequested: Boolean;
var
  I: Integer;
begin
  Result := False;
  if not WizardSilent then
    Exit;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), '/RELAUNCH') = 0 then
      Result := True;
end;

{ Whether the FH2MP Launcher's exe is running (WMI Win32_Process by name). False when WMI cannot be asked. }
function OldLauncherRunning: Boolean;
var
  Locator, Service, Procs: Variant;
begin
  Result := False;
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Service := Locator.ConnectServer('.', 'root\CIMV2');
    Procs := Service.ExecQuery('SELECT ProcessId FROM Win32_Process WHERE Name = ''{#OldExe}''');
    Result := Procs.Count > 0;
  except
    Log('old launcher: process check failed: ' + GetExceptionMessage);
  end;
end;

{ Runs the old uninstaller silently and waits for it. An install made in admin mode (HKLM, Program Files) needs elevation: its
  uninstaller asks for it itself (a UAC prompt even on a silent run); if Windows refuses to start it unelevated (error 740), it is
  started with the runas verb instead. }
function RunOldUninstaller(const Exe: String): Boolean;
var
  Code: Integer;
  Params: String;
begin
  Params := '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART';
  Result := Exec(Exe, Params, '', SW_HIDE, ewWaitUntilTerminated, Code);
  if (not Result) and (Code = ErrorElevationRequired) then
    Result := ShellExec('runas', Exe, Params, '', SW_HIDE, ewWaitUntilTerminated, Code);
  Log(Format('old launcher: uninstaller %s started=%d exit=%d', [Exe, Ord(Result), Code]));
  Result := Result and (Code = 0);
end;

procedure DeleteShortcut(const Path: String);
begin
  if FileExists(Path) then
    Log(Format('old launcher: shortcut %s deleted=%d', [Path, Ord(DeleteFile(Path))]));
end;

{ The shortcuts the old install made ([Icons] of fh2mp.iss: <group>\FH2MP Launcher.lnk and the desktop one), in the user's and the
  common folders; normally the old uninstaller has already removed them. The group folder goes only when empty (RemoveDir). Deleting
  in the common folders fails without admin rights and is then left. }
procedure DeleteOldShortcuts(const Group: String);
var
  Base: String;
  I: Integer;
begin
  for I := 0 to 1 do begin
    if I = 0 then Base := 'user' else Base := 'common';
    if Group <> '' then begin
      DeleteShortcut(ExpandConstant('{' + Base + 'programs}\') + Group + '\{#OldName}.lnk');
      RemoveDir(ExpandConstant('{' + Base + 'programs}\') + Group);
    end;
    DeleteShortcut(ExpandConstant('{' + Base + 'desktop}\{#OldName}.lnk'));
  end;
end;

{ Replaces the FH2MP Launcher: finds its uninstall entry (HKCU for a per-user install, HKLM for an admin one) and runs its uninstaller
  silently. Its uninstaller removes only the files its Setup installed, the shortcuts and the entry (fh2mp.iss has no [UninstallDelete]
  and no [Code]), so %APPDATA%\FH2MP, %LOCALAPPDATA%\FH2MP and the account key in the Credential Manager stay, and Encore imports them.
  When the uninstaller is missing, the program folder goes only if it still holds the old exe, then the per-user entry.
  A running FH2MP Launcher is never ended: an interactive run asks to close it, a silent run leaves the old install for the next run. }
procedure RemoveOldLauncher;
var
  Roots: array[0..2] of Integer;
  I: Integer;
  Uninstaller, Location, Group: String;
begin
  Roots[0] := HKCU;
  Roots[1] := HKLM64;
  Roots[2] := HKLM32;
  for I := 0 to 2 do begin
    if not RegQueryStringValue(Roots[I], OldUninstallKey, 'UninstallString', Uninstaller) then
      continue;
    Uninstaller := RemoveQuotes(Uninstaller);
    if not RegQueryStringValue(Roots[I], OldUninstallKey, 'InstallLocation', Location) then
      Location := '';
    if not RegQueryStringValue(Roots[I], OldUninstallKey, 'Inno Setup: Icon Group', Group) then
      Group := '';
    Log(Format('old launcher: found root=%d uninstaller=%s location=%s group=%s', [I, Uninstaller, Location, Group]));
    while OldLauncherRunning do begin
      if WizardSilent or
         (SuppressibleMsgBox('{#OldName} is open. Close it so Encore can replace it.', mbInformation, MB_RETRYCANCEL, IDCANCEL) <> IDRETRY) then begin
        Log('old launcher: running, left installed');
        Exit;
      end;
    end;
    if FileExists(Uninstaller) then
      RunOldUninstaller(Uninstaller)
    else if (Location <> '') and FileExists(AddBackslash(Location) + '{#OldExe}') then begin
      Log(Format('old launcher: no uninstaller, folder %s deleted=%d', [Location, Ord(DelTree(Location, True, True, True))]));
      if Roots[I] = HKCU then
        RegDeleteKeyIncludingSubkeys(HKCU, OldUninstallKey);
    end;
    DeleteOldShortcuts(Group);
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
#ifdef ReplaceOldLauncher
  RemoveOldLauncher;
#endif
  Result := '';
end;
