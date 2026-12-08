; Zrzur Café, the app for the café's gaming PCs (Windows 10/11, 64-bit)
;
; makensis /DVERSION=0.1.0 /DSRC=<folder with zrzur-cafe.exe, LICENSE, NOTICE> /DOUT=<setup.exe> player.nsi
;
; For a whole café at once (run as administrator, nothing to click):
;   Zrzur-Cafe-<version>-windows-setup.exe /S [/BOX=192.168.1.10] [/NOAUTOSTART] [/NODESKTOP]
; /BOX writes player.conf so the app goes straight to that box (else it finds
; the box on the network by itself). Uninstall: "uninstall.exe /S".

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel admin

!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!include x64.nsh
!include WinVer.nsh

!define NAME "Zrzur Café"
!define EXE "zrzur-cafe.exe"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ZrzurCafePlayer"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"

Name "${NAME}"
OutFile "${OUT}"
InstallDir "$PROGRAMFILES64\Zrzur Cafe"
InstallDirRegKey HKLM "${KEY}" "InstallLocation"
BrandingText "Zrzur Café ${VERSION}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=0 "ProductName" "${NAME}"
VIAddVersionKey /LANG=0 "FileDescription" "${NAME} setup"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "CompanyName" "Zrzur"
VIAddVersionKey /LANG=0 "LegalCopyright" "AGPL-3.0-only"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_LANGDLL_ALLLANGUAGES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "$(OpenPlayer)"
!define MUI_FINISHPAGE_RUN_FUNCTION OpenApp

!insertmacro MUI_PAGE_LICENSE "${SRC}\LICENSE"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "Arabic"
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_RESERVEFILE_LANGDLL
!include "lang.nsh"

Var Box

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP "$(Need64)" /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  SetShellVarContext all
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/BOX=" $Box
  ${GetOptions} $R0 "/NOAUTOSTART" $R1
  ${IfNot} ${Errors}
    SectionSetFlags 2 0
  ${EndIf}
  ClearErrors
  ${GetOptions} $R0 "/NODESKTOP" $R1
  ${IfNot} ${Errors}
    SectionSetFlags 1 0
  ${EndIf}
  ${IfNot} ${Silent}
    !insertmacro MUI_LANGDLL_DISPLAY
  ${EndIf}
FunctionEnd

; the finish page starts the app as the person who installed, not as admin
Function OpenApp
  Exec '"$WINDIR\explorer.exe" "$INSTDIR\${EXE}"'
FunctionEnd

Section "!$(SecPlayer)" SecApp
  SectionIn RO
  ; an open copy holds the file: close it first (an update)
  nsExec::Exec 'taskkill /F /IM ${EXE}'
  Sleep 500
  SetOutPath "$INSTDIR"
  File "${SRC}\${EXE}"
  File "${SRC}\LICENSE"
  File "${SRC}\NOTICE"
  ${If} $Box != ""
    FileOpen $0 "$INSTDIR\player.conf" w
    FileWrite $0 "# written by the installer: the café's box$\r$\nbox=$Box$\r$\n"
    FileClose $0
  ${EndIf}
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${EXE}"
  ; the box answers players looking for it (UDP 47800): let its answer in,
  ; from the café's network only
  nsExec::Exec 'netsh advfirewall firewall delete rule name="Zrzur Café (player)"'
  nsExec::Exec 'netsh advfirewall firewall add rule name="Zrzur Café (player)" dir=in action=allow program="$INSTDIR\${EXE}" remoteip=localsubnet profile=any enable=yes'
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKLM "${KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKLM "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${KEY}" "Publisher" "Zrzur"
  WriteRegStr HKLM "${KEY}" "URLInfoAbout" "https://zrzur.com"
  WriteRegStr HKLM "${KEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKLM "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "${KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKLM "${KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKLM "${KEY}" "EstimatedSize" $0
SectionEnd

Section "$(SecDesktop)" SecDesk
  CreateShortcut "$DESKTOP\${NAME}.lnk" "$INSTDIR\${EXE}"
SectionEnd

Section "$(SecAutostart)" SecAuto
  WriteRegStr HKLM "${RUN}" "ZrzurCafe" '"$INSTDIR\${EXE}"'
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecApp} "$(DescPlayer)"
  !insertmacro MUI_DESCRIPTION_TEXT ${SecAuto} "$(DescAutostart)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function un.onInit
  SetRegView 64
  SetShellVarContext all
  ${IfNot} ${Silent}
    !insertmacro MUI_UNGETLANGUAGE
  ${EndIf}
FunctionEnd

Section "Uninstall"
  nsExec::Exec 'taskkill /F /IM ${EXE}'
  Sleep 500
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\NOTICE"
  Delete "$INSTDIR\player.conf"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$DESKTOP\${NAME}.lnk"
  DeleteRegValue HKLM "${RUN}" "ZrzurCafe"
  nsExec::Exec 'netsh advfirewall firewall delete rule name="Zrzur Café (player)"'
  DeleteRegKey HKLM "${KEY}"
SectionEnd
