; The Windows installer. Installs for one user, so it asks for no administrator. scripts/build-windows.sh runs it:
;   makensis -DVERSION=1.2.3 -DEXE=/path/acomusic.exe -DOUT=/path/setup.exe packaging/windows.nsi
; `setup.exe /S` installs without a window. With /UPDATE too, which the running app uses, the program is put next to the old
; one as acomusic.new.exe, and the app gives it its name. Albums and songs stay when acomusic is uninstalled.
Unicode true
SetCompressor /SOLID lzma
ManifestDPIAware true
RequestExecutionLevel user
!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\acomusic"

Name "acomusic"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\acomusic"
InstallDirRegKey HKCU "${KEY}" "InstallLocation"
!define MUI_ICON "..\app\icon.ico"
!define MUI_UNICON "..\app\icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\acomusic.exe"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "acomusic"
VIAddVersionKey "FileDescription" "acomusic setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT license"

; A running app can't be replaced. Windows doesn't let anyone write to its file.
!macro WaitUntilClosed
  again:
  IfFileExists "$INSTDIR\acomusic.exe" 0 closed
  ClearErrors
  FileOpen $0 "$INSTDIR\acomusic.exe" a
  IfErrors 0 free
  MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "acomusic is running. Right-click its icon in the taskbar, choose Quit acomusic, and try again." /SD IDCANCEL IDRETRY again
  SetErrorLevel 2
  Quit
  free:
  FileClose $0
  closed:
!macroend

Section
  SetOutPath "$INSTDIR"
  ${GetParameters} $1
  ClearErrors
  ${GetOptions} $1 "/UPDATE" $2
  ${If} ${Errors}
    !insertmacro WaitUntilClosed
    StrCpy $1 "acomusic.exe"
  ${Else}
    StrCpy $1 "acomusic.new.exe"
  ${EndIf}
  File "/oname=$1" "${EXE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\acomusic.lnk" "$INSTDIR\acomusic.exe"
  WriteRegStr HKCU "${KEY}" "DisplayName" "acomusic"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\acomusic.exe"
  WriteRegStr HKCU "${KEY}" "Publisher" "acomusic"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  SectionGetSize 0 $0
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0
SectionEnd

Section "Uninstall"
  !insertmacro WaitUntilClosed
  Delete "$INSTDIR\acomusic.exe"
  ; What an update left, which the next start would have removed.
  Delete "$INSTDIR\acomusic.old.exe"
  Delete "$INSTDIR\acomusic.new.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\acomusic.lnk"
  DeleteRegKey HKCU "${KEY}"
SectionEnd
