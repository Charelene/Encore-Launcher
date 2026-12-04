; Encore's Windows installer (Inno Setup 6). Build with packaging\windows\build.ps1, which builds the release exes (or takes signed ones)
; and passes:
;   /DAppVersion=<x.y.z>       the workspace version (Cargo.toml [workspace.package] version, = encore_core::VERSION)
;   /DAppExe=<path>            encore-launcher.exe, the app
;   /DStubExe=<path>           encore-stub.exe, the stub
;   /DGuideDll=<path>          FH2MPGuide.dll, the in-game Guide built from guide/ (installed beside the app; Encore puts it into the
;                              Azimuth folder's fh2-mods at Play: encore-fh2 shim.rs carried_guide)
;   /DAvatarDriverDll=<path>   AvatarDriver.dll, built from avatar-driver/ (beside the app; Save in the avatar editor puts it into the
;                              Azimuth folder's fh2-mods with the avatar's driver package: encore-fh2 avatar_driver.rs carried_dll)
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
; when Setup finishes (the second [Run] entry, as the original user). /RESTARTAPPLICATIONS does the same: the FH2MP Launcher's updater
; (FH2MP launcher/fh2mp_launcher/updater.py apply_launcher_update) starts Setup with /SILENT /SUPPRESSMSGBOXES /CLOSEAPPLICATIONS
; /RESTARTAPPLICATIONS and exits, and the player expects a launcher back; Encore itself never passes it. A silent run with neither starts
; nothing. An interactive run offers the usual "Launch Encore" checkbox on the last page instead.
;
; Uninstall removes what Setup installed (the stub, LICENSE.txt, licenses\, the notices, the shortcuts, the uninstall entry) and
; {app}\versions, which holds Setup's version and every update after it. %APPDATA%\Encore (settings, logs, chat), %LOCALAPPDATA%\Encore
; (the cache and the Azimuth folder with the player's saves), %APPDATA%\FH2MP and the account key in the Windows Credential Manager
; (fh2mp-launcher / identity-v1) all stay.
;
; The FH2MP Launcher (the Python launcher, FH2MP launcher/packaging/fh2mp.iss) is replaced: Encore 2.1.0 is the launcher FH2MP 1.5.0
; ships, and FH2MP's signed manifest names this Setup as the 1.4.x launcher's update (the user, 2026-11-20, in place of 2026-11-17's
; "FH2MP players keep their launcher"). See RemoveOldLauncher in [Code]. Only a build with /DKeepOldLauncher (build.ps1
; -KeepOldLauncher) leaves it installed.
#ifndef KeepOldLauncher
  #define ReplaceOldLauncher
#endif

#ifndef AppVersion
  #error Pass /DAppVersion=<version> (build.ps1 reads it from Cargo.toml)
#endif
#ifndef AppExe
  #error Pass /DAppExe=<path to encore-launcher.exe>
#endif
#ifndef StubExe
  #error Pass /DStubExe=<path to encore-stub.exe>
#endif
#ifndef GuideDll
  #error Pass /DGuideDll=<path to FH2MPGuide.dll> (build.ps1 builds it with guide/build.sh)
#endif
#ifndef AvatarDriverDll
  #error Pass /DAvatarDriverDll=<path to AvatarDriver.dll> (build.ps1 builds it with avatar-driver/build.sh)
#endif
; The FH2MP Launcher's AppId, display name, exe and start menu folder, from FH2MP launcher/packaging/fh2mp.iss. Overridable only so a
; test build can remove a fake install instead of a real one (build.ps1 -OldAppId).
#if defined(TestInstall) && !defined(OldAppId)
  ; a test Setup that looked for the real FH2MP Launcher ran its uninstaller on this PC once (2026-11-20; it did not get elevation)
  #error A test build (/DTestInstall) names a fake FH2MP Launcher with /DOldAppId (build.ps1 -OldAppId), so it never reaches a real one
#endif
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
#ifdef TestInstall
  ; a test build (build.ps1 -TestInstall), never shipped: an identity of its own (AppId, names, shortcuts, mutex), so a test install
  ; never touches a real Encore's, and the relaunch runs `--cli release-key` (no window) where the release starts the dash
  #define AppIdValue "{{0E6C2D7A-2B1F-4C55-9E0B-7A1D5C3B2E10}"
  #define AppTitle "Encore Test"
  #define Mutex "EncoreSetup-0E6C2D7A"
  #define RelaunchParams "--cli release-key"
#else
  #define AppIdValue "{{8406DA2B-79F2-4863-927B-4BB52E1CD840}"
  #define AppTitle "Encore"
  #define Mutex "EncoreSetup-8406DA2B"
  #define RelaunchParams ""
#endif

[Setup]
; Encore's AppId: fixed forever, upgrades and the uninstall entry are keyed on it.
AppId={#AppIdValue}
AppName={#AppTitle}
AppVersion={#AppVersion}
AppVerName={#AppTitle} {#AppVersion}
AppPublisher=FH2MP
AppPublisherURL=https://forza.scuffed.af
AppSupportURL=https://github.com/Charelene/Encore
AppUpdatesURL=https://github.com/Charelene/Encore/releases
VersionInfoVersion={#NumericVersion}
VersionInfoProductName=Encore
VersionInfoDescription=Encore Setup
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\{#AppTitle}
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
UninstallDisplayName={#AppTitle}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
SetupMutex={#Mutex}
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
; the in-game Guide, beside the app it belongs to: each version brings its own (an update's zip carries it too)
Source: "{#GuideDll}"; DestDir: "{app}\versions\{#AppVersion}"; DestName: "FH2MPGuide.dll"; Flags: ignoreversion
; the FH2 Mod Platform mod that poses the avatar as the player's driver, beside the app the same way
Source: "{#AvatarDriverDll}"; DestDir: "{app}\versions\{#AppVersion}"; DestName: "AvatarDriver.dll"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
; the licences of what Encore.exe carries from others: Dear ImGui (Omar Cornut, MIT), compiled in with the Guide over the dash
; (crates/encore-guide), and Material Icons (Google, Apache-2.0), the Guide's and the dash's icon font
Source: "..\..\guide\third_party\imgui\LICENSE.txt"; DestDir: "{app}\licenses"; DestName: "Dear ImGui.txt"; Flags: ignoreversion
Source: "..\..\guide\third_party\material-icons\LICENSE"; DestDir: "{app}\licenses"; DestName: "Material Icons.txt"; Flags: ignoreversion
; libopus (Xiph.Org and contributors, BSD-3-Clause), linked into FH2MPGuide.dll for the Guide's voice
Source: "..\..\guide\third_party\opus\COPYING"; DestDir: "{app}\licenses"; DestName: "libopus.txt"; Flags: ignoreversion
; the FH2 Mod Platform's API header (Trinculo54, MIT), compiled into FH2MPGuide.dll and AvatarDriver.dll
Source: "..\..\avatar-driver\third_party\fh2-mod-platform\LICENSE"; DestDir: "{app}\licenses"; DestName: "FH2 Mod Platform.txt"; Flags: ignoreversion
; Go's math package (The Go Authors, BSD-3-Clause), ported into Encore.exe for the avatar's driver build (encore-fh2-driver math.rs)
Source: "..\..\crates\encore-fh2-driver\third_party\go\LICENSE"; DestDir: "{app}\licenses"; DestName: "Go.txt"; Flags: ignoreversion
#ifdef Notice
Source: "{#Notice}"; DestDir: "{app}"; DestName: "THIRD-PARTY-NOTICES.txt"; Flags: ignoreversion
#endif

[UninstallDelete]
; every version, Setup's and the updates a running Encore added after it, with the stub's notes and log
Type: filesandordirs; Name: "{app}\versions"

[Icons]
Name: "{autoprograms}\{#AppTitle}"; Filename: "{app}\Encore.exe"
Name: "{autodesktop}\{#AppTitle}"; Filename: "{app}\Encore.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\Encore.exe"; Description: "{cm:LaunchProgram,Encore}"; Flags: nowait postinstall skipifsilent
; the relaunch: silent runs with /RELAUNCH (the self-update) or /RESTARTAPPLICATIONS (the FH2MP Launcher's updater) only
; (RelaunchRequested is false on interactive runs, so no second checkbox)
Filename: "{app}\Encore.exe"; Parameters: "{#RelaunchParams}"; Flags: nowait postinstall runasoriginaluser; Check: RelaunchRequested

[Code]
const
  OldUninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{#OldAppId}_is1';
  ErrorElevationRequired = 740;
  { how long a silent run the FH2MP Launcher started waits for it to exit before it replaces it, in quarter seconds }
  OldLauncherExitWait = 240;

function HasSwitch(const Name: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), Name) = 0 then
      Result := True;
end;

{ The FH2MP Launcher's updater started this Setup: it passes /RESTARTAPPLICATIONS, which Encore never does, and exits right after. }
function StartedByOldLauncher: Boolean;
begin
  Result := WizardSilent and HasSwitch('/RESTARTAPPLICATIONS');
end;

function RelaunchRequested: Boolean;
begin
  Result := WizardSilent and (HasSwitch('/RELAUNCH') or HasSwitch('/RESTARTAPPLICATIONS'));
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
  When the uninstaller is missing and the folder still holds the old exe, only the old launcher's own files go (RemoveOldLauncherFiles),
  then the per-user entry.
  A running FH2MP Launcher is never ended: an interactive run asks to close it; a silent run its updater started waits up to a minute
  for it to exit (it exits right after starting Setup); any other silent run leaves the old install for the next run. }
procedure WaitForOldLauncherExit;
var
  N: Integer;
begin
  N := 0;
  while OldLauncherRunning and (N < OldLauncherExitWait) do begin
    Sleep(250);
    N := N + 1;
  end;
  Log(Format('old launcher: waited %d ms for it to exit (its updater started this Setup)', [N * 250]));
end;

{ The FH2MP Launcher's own files in Location when its uninstaller is gone: what fh2mp.iss installed (PyInstaller's one-folder build:
  the exe and its _internal folder) and Inno Setup's uninstaller files, nothing else. The folder itself goes only when that leaves it
  empty: an uninstall entry can name a folder the player keeps other files in (a portable Encore, Downloads), which stay.
  -> the old exe is gone. }
function RemoveOldLauncherFiles(Location: String): Boolean;
var
  Dir, Name: String;
  I: Integer;
begin
  Dir := AddBackslash(Location);
  { a portable Encore there (the FH2MP Launcher's updater unpacks it over its folder): its fh2mp-launcher.exe is Encore's stub }
  if FileExists(Dir + 'Encore.exe') then begin
    Log(Format('old launcher: %s holds a portable Encore, left alone', [Location]));
    Result := False;
    Exit;
  end;
  DeleteFile(Dir + '{#OldExe}');
  if DirExists(Dir + '_internal') then
    DelTree(Dir + '_internal', True, True, True);
  { Inno Setup's own uninstaller files only (unins000.exe, .dat, .msg; unins001 and on after reinstalls into another AppId), never
    a player's file that starts the same }
  for I := 0 to 9 do begin
    Name := Format('unins%.3d', [I]);
    DeleteFile(Dir + Name + '.exe');
    DeleteFile(Dir + Name + '.dat');
    DeleteFile(Dir + Name + '.msg');
  end;
  if RemoveDir(Location) then
    Log(Format('old launcher: folder %s was left empty and removed', [Location]))
  else
    Log(Format('old launcher: folder %s keeps other files', [Location]));
  Result := not FileExists(Dir + '{#OldExe}');
end;

procedure RemoveOldLauncher;
var
  Roots: array[0..2] of Integer;
  I: Integer;
  Uninstaller, Location, Group: String;
  Removed: Boolean;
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
    if StartedByOldLauncher then
      WaitForOldLauncherExit;
    while OldLauncherRunning do begin
      if WizardSilent or
         (SuppressibleMsgBox('{#OldName} is open. Close it so Encore can replace it.', mbInformation, MB_RETRYCANCEL, IDCANCEL) <> IDRETRY) then begin
        Log('old launcher: running, left installed');
        Exit;
      end;
    end;
    Removed := False;
    if FileExists(Uninstaller) then
      Removed := RunOldUninstaller(Uninstaller)
    else if (Location <> '') and FileExists(AddBackslash(Location) + '{#OldExe}') then begin
      Removed := RemoveOldLauncherFiles(Location);
      Log(Format('old launcher: no uninstaller, its files in %s removed=%d', [Location, Ord(Removed)]));
      if Roots[I] = HKCU then
        RegDeleteKeyIncludingSubkeys(HKCU, OldUninstallKey);
    end;
    { the shortcuts of an install that is still there (its uninstaller refused, or its elevation was declined) stay with it }
    if Removed then
      DeleteOldShortcuts(Group)
    else
      Log('old launcher: not removed, its shortcuts stay');
  end;
end;

{ When Setup replaces the FH2MP Launcher: an interactive run (a player who runs Setup), or the FH2MP Launcher's own updater (a silent
  run with /RESTARTAPPLICATIONS). Never Encore's own silent update (/RELAUNCH): an FH2MP Launcher installed for all users would ask
  for elevation in the middle of it, and the player did not ask to remove anything then. }
function ReplaceOldLauncherNow: Boolean;
begin
  Result := (not WizardSilent) or StartedByOldLauncher;
  if not Result then
    Log('old launcher: not looked for (a silent update of Encore)');
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
#ifdef ReplaceOldLauncher
  if ReplaceOldLauncherNow then
    RemoveOldLauncher;
#endif
  Result := '';
end;
