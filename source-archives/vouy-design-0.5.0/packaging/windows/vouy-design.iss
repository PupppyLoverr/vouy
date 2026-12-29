#ifndef VERSION
  #error Run packaging\windows\build.ps1, it passes the version
#endif

[Setup]
AppId={{5B1F0C5E-6C3B-4B0C-9C55-3C0E7A1D9A42}
AppName=vo.uy Design
AppVersion={#VERSION}
AppPublisher=Woozlit
AppPublisherURL=https://vo.uy
DefaultDirName={localappdata}\Programs\vouy-design
PrivilegesRequired=lowest
DisableDirPage=yes
DisableProgramGroupPage=yes
OutputDir=..\..\dist
OutputBaseFilename=vouy-design-{#VERSION}-setup
SetupIconFile=..\..\app\assets\icon\vouy-design.ico
UninstallDisplayIcon={app}\vouy-design.exe
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
Compression=lzma2
SolidCompression=yes
ChangesAssociations=yes

[Files]
Source: "..\..\target\release\vouy-design.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}\licenses"
Source: "..\..\NOTICE"; DestDir: "{app}\licenses"
Source: "..\..\LICENSES\*.txt"; DestDir: "{app}\licenses"
Source: "..\..\app\assets\licenses\*.txt"; DestDir: "{app}\licenses"
Source: "..\..\vendor\desigma\LICENSE-MIT"; DestDir: "{app}\licenses"; DestName: "desigma-MIT.txt"
Source: "..\..\vendor\desigma\LICENSE-APACHE"; DestDir: "{app}\licenses"; DestName: "desigma-Apache-2.0.txt"
Source: "..\..\vendor\desigma\fonts\assets\inter\OFL.txt"; DestDir: "{app}\licenses"; DestName: "inter-OFL.txt"

[Icons]
Name: "{userprograms}\vo.uy Design"; Filename: "{app}\vouy-design.exe"; AppUserModelID: "uy.vo.design"

[Registry]
Root: HKCU; Subkey: "Software\Classes\.vouydesign\OpenWithProgids"; ValueType: string; ValueName: "uy.vo.design.document"; Flags: uninsdeletevalue
Root: HKCU; Subkey: "Software\Classes\uy.vo.design.document"; ValueType: string; ValueData: "vo.uy Design document"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\uy.vo.design.document\DefaultIcon"; ValueType: string; ValueData: "{app}\vouy-design.exe,0"
Root: HKCU; Subkey: "Software\Classes\uy.vo.design.document\shell\open\command"; ValueType: string; ValueData: """{app}\vouy-design.exe"" ""%1"""

[Run]
Filename: "{app}\vouy-design.exe"; Description: "Start vo.uy Design"; Flags: nowait postinstall skipifsilent
