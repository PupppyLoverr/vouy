; Installer for V-O-U-Y VIDEO. scripts/package-windows.sh passes VERSION, APP (a folder) and OUT.
; Installs for the current user only, so Windows does not ask for an administrator.
Unicode true
Target amd64-unicode
SetCompressor /SOLID lzma
SetCompressorDictSize 32
RequestExecutionLevel user
ManifestDPIAware true
ManifestSupportedOS Win10

!include MUI2.nsh
!include LogicLib.nsh
!include WinVer.nsh
!include FileFunc.nsh

!define NAME "V-O-U-Y VIDEO"
!define EXE "vouy-video.exe"
!define CLI "vouy-video-mcp.exe"
!define PROGID "Vouy.VideoProject"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\VouyVideo"
!define PATHS "Software\Microsoft\Windows\CurrentVersion\App Paths"

Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\V-O-U-Y VIDEO"
InstallDirRegKey HKCU "${UNINSTALL}" "InstallLocation"
BrandingText "${NAME} ${VERSION}"
ShowInstDetails nevershow
ShowUninstDetails nevershow

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "${NAME} installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "Woozlit, AGPL-3.0-or-later"

!define MUI_ICON "vouy-video.ico"
!define MUI_UNICON "vouy-video.ico"
!define MUI_ABORTWARNING
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "Open ${NAME}"
!define MUI_FINISHPAGE_NOREBOOTSUPPORT
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

!macro FILES_CHANGED
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
!macroend

; A running program cannot be opened for writing. Nothing is changed until both can be.
!macro CLOSE_FIRST un
Function ${un}CloseFirst
  again:
  StrCpy $1 0
  ${ForEach} $2 1 2 + 1
    StrCpy $3 "$INSTDIR\${EXE}"
    ${If} $2 == 2
      StrCpy $3 "$INSTDIR\${CLI}"
    ${EndIf}
    ${If} ${FileExists} $3
      ClearErrors
      FileOpen $0 $3 a
      ${If} ${Errors}
        StrCpy $1 1
      ${Else}
        FileClose $0
      ${EndIf}
    ${EndIf}
  ${Next}
  ${If} $1 == 1
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${NAME} is still open, or an agent is still using it. Close it, then try again." /SD IDCANCEL IDRETRY again
    SetErrorLevel 2
    Abort
  ${EndIf}
FunctionEnd
!macroend
!insertmacro CLOSE_FIRST ""
!insertmacro CLOSE_FIRST "un."

Function .onInit
  ${IfNot} ${AtLeastBuild} 15063
    MessageBox MB_OK|MB_ICONSTOP "${NAME} needs Windows 10 version 1703 or later." /SD IDOK
    SetErrorLevel 3
    Abort
  ${EndIf}
FunctionEnd

Section
  SetShellVarContext current
  Call CloseFirst
  SetOutPath "$INSTDIR"
  File "${APP}\${EXE}"
  File "${APP}\${CLI}"
  File /nonfatal "${APP}\MANUAL.md"
  RMDir /r "$INSTDIR\licenses"
  SetOutPath "$INSTDIR\licenses"
  File "${APP}\licenses\*"
  SetOutPath "$INSTDIR"
  ; Windows can keep programs packed on the disk and unpack them while it loads them. Where it cannot, nothing changes.
  nsExec::Exec '"$SYSDIR\compact.exe" /c /exe:lzx "$INSTDIR\${EXE}"'
  Pop $0
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortCut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${EXE}"

  WriteRegStr HKCU "Software\Classes\${PROGID}" "" "${NAME} project"
  WriteRegStr HKCU "Software\Classes\${PROGID}\DefaultIcon" "" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "Software\Classes\${PROGID}\shell\open\command" "" '"$INSTDIR\${EXE}" "%1"'
  WriteRegStr HKCU "Software\Classes\.vvproj" "" "${PROGID}"
  WriteRegNone HKCU "Software\Classes\.vvproj\OpenWithProgids" "${PROGID}"
  WriteRegStr HKCU "${PATHS}\${EXE}" "" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "${PATHS}\${CLI}" "" "$INSTDIR\${CLI}"

  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${UNINSTALL}" "Publisher" "Woozlit"
  WriteRegStr HKCU "${UNINSTALL}" "URLInfoAbout" "https://github.com/mohameodo/vouy"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0
  !insertmacro FILES_CHANGED
SectionEnd

; Projects, settings and saved keys are the user's own and stay.
Section "Uninstall"
  SetShellVarContext current
  Call un.CloseFirst
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\${CLI}"
  Delete "$INSTDIR\MANUAL.md"
  RMDir /r "$INSTDIR\licenses"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"

  ReadRegStr $0 HKCU "Software\Classes\.vvproj" ""
  ${If} $0 == "${PROGID}"
    DeleteRegValue HKCU "Software\Classes\.vvproj" ""
  ${EndIf}
  DeleteRegValue HKCU "Software\Classes\.vvproj\OpenWithProgids" "${PROGID}"
  DeleteRegKey /ifempty HKCU "Software\Classes\.vvproj\OpenWithProgids"
  DeleteRegKey /ifempty HKCU "Software\Classes\.vvproj"
  DeleteRegKey HKCU "Software\Classes\${PROGID}"
  DeleteRegKey HKCU "${PATHS}\${EXE}"
  DeleteRegKey HKCU "${PATHS}\${CLI}"
  DeleteRegKey HKCU "${UNINSTALL}"
  !insertmacro FILES_CHANGED
SectionEnd
