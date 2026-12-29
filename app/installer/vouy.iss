#ifndef VERSION
  #define VERSION "0.1.39"
#endif

[Setup]
AppName=Vouy
AppVersion={#VERSION}
AppPublisher=Woozlit
VersionInfoVersion={#VERSION}
VersionInfoCompany=Woozlit
VersionInfoDescription=Vouy Installer
DefaultDirName={autopf}\Vouy
DefaultGroupName=Vouy
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableReadyPage=yes
DisableWelcomePage=yes
WizardStyle=modern
WizardSizePercent=100
OutputDir=..\dist
OutputBaseFilename=VouySetup
Compression=lzma2
SolidCompression=yes
PrivilegesRequired=lowest
UninstallDisplayIcon={app}\Vouy.exe
CloseApplications=force

[Files]
Source: "..\..\LICENSE"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\..\LICENSES\*.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\assets\licenses\*.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "..\target\release\vouy-app.exe"; DestDir: "{app}"; DestName: "Vouy.exe"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Vouy"; Filename: "{app}\Vouy.exe"
Name: "{autodesktop}\Vouy"; Filename: "{app}\Vouy.exe"

[Run]
Filename: "{app}\Vouy.exe"; Description: "Open Vouy"; Flags: nowait postinstall

; The background Tides runner, when the person turned it on.
[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "Vouy Tides"; Flags: dontcreatekey uninsdeletevalue

[UninstallRun]
Filename: "{sys}\schtasks.exe"; Parameters: "/Delete /F /TN ""Vouy Tides"""; Flags: runhidden; RunOnceId: "VouyTides"

; Old copies that the updater renamed out of the way.
[UninstallDelete]
Type: files; Name: "{app}\Vouy.exe.old-*"

[Code]
// Windows does not remove a program that is running. Only the copy in this
// folder is closed: first asked to, and after a moment ended. A 32-bit PowerShell
// could not tell where Vouy.exe runs from, so this is the one of the system.
procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Exe, Find: String;
  Code: Integer;
begin
  if Step = usUninstall then
  begin
    Exe := ExpandConstant('{app}\Vouy.exe');
    StringChangeEx(Exe, '''', '''''', True);
    Find := '$p = @(Get-Process Vouy -ErrorAction SilentlyContinue | Where-Object { $_.Path -eq ''' + Exe + ''' }); ';
    Exec(ExpandConstant('{sysnative}\WindowsPowerShell\v1.0\powershell.exe'),
      '-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "' + Find +
      'if ($p) { $p | ForEach-Object { [void]$_.CloseMainWindow() }; $p | Wait-Process -Timeout 3 -ErrorAction SilentlyContinue; ' +
      '$p | Stop-Process -Force -ErrorAction SilentlyContinue; $p | Wait-Process -Timeout 10 -ErrorAction SilentlyContinue }"',
      '', SW_HIDE, ewWaitUntilTerminated, Code);
  end;
end;
