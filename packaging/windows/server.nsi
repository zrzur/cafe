; Zrzur Café Server: the café's box as a Windows service (Windows 10/11, 64-bit)
;
; makensis /DVERSION=0.1.0 /DSRC=<folder with zrzur-cafe-box.exe, livekit-server.exe,
;          LICENSE, NOTICE, LIVEKIT-LICENSE> /DICON=<icon.ico> /DOUT=<setup.exe> server.nsi
;
; Installs to Program Files, keeps the café's data in C:\ProgramData\ZrzurCafe,
; runs as the service "ZrzurCafeBox" (Local Service account, starts with
; Windows, started again by Windows if it stops), and opens the box's ports to
; the café's own network only. Without clicks (as administrator):
;   Zrzur-Cafe-Server-<version>-windows-setup.exe /S [/VOICEIP=192.168.1.10]
; Uninstall keeps the data unless asked: "uninstall.exe /S [/DELETEDATA]".

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel admin

!include MUI2.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!include x64.nsh
!include WinVer.nsh

!define NAME "Zrzur Café Server"
!define EXE "zrzur-cafe-box.exe"
!define SERVICE "ZrzurCafeBox"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ZrzurCafeServer"
!define PANEL "http://127.0.0.1:47802/"
!define RULE "Zrzur Café Server"
!define RULE_VOICE "Zrzur Café Server (voice)"

Name "${NAME}"
OutFile "${OUT}"
InstallDir "$PROGRAMFILES64\Zrzur Cafe Server"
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
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "$(OpenPanel)"
!define MUI_FINISHPAGE_RUN_FUNCTION OpenPanel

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

Var Data
Var VoiceIp

Function .onInit
  ${IfNot} ${RunningX64}
  ${OrIfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP "$(Need64)" /SD IDOK
    Abort
  ${EndIf}
  SetRegView 64
  SetShellVarContext all
  StrCpy $Data "$APPDATA\ZrzurCafe"
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/VOICEIP=" $VoiceIp
  ${IfNot} ${Silent}
    !insertmacro MUI_LANGDLL_DISPLAY
  ${EndIf}
FunctionEnd

Function OpenPanel
  ExecShell "open" "${PANEL}"
FunctionEnd

Section "!$(SecServer)" SecMain
  SectionIn RO
  ; an update: stop the running box first (it ends its voice server with it)
  nsExec::Exec 'sc.exe stop ${SERVICE}'
  Sleep 3000
  nsExec::Exec 'taskkill /F /IM ${EXE}'
  nsExec::Exec 'taskkill /F /IM livekit-server.exe'
  Sleep 500

  SetOutPath "$INSTDIR"
  File "${SRC}\${EXE}"
  File "${SRC}\livekit-server.exe"
  File "${SRC}\LICENSE"
  File "${SRC}\NOTICE"
  File "${SRC}\LIVEKIT-LICENSE"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; the café's data: kept across updates; the service (Local Service) may
  ; write there, nobody else but administrators
  CreateDirectory "$Data"
  nsExec::Exec 'icacls "$Data" /inheritance:r /grant:r *S-1-5-18:(OI)(CI)F *S-1-5-32-544:(OI)(CI)F *S-1-5-19:(OI)(CI)M'

  ; the service
  StrCpy $R1 '\"$INSTDIR\${EXE}\" --service --data \"$Data\"'
  ${If} $VoiceIp != ""
    StrCpy $R1 '$R1 --voice-ip $VoiceIp'
  ${EndIf}
  nsExec::Exec 'sc.exe query ${SERVICE}'
  Pop $0
  ${If} $0 == 0
    nsExec::Exec 'sc.exe config ${SERVICE} binPath= "$R1" start= auto obj= "NT AUTHORITY\LocalService"'
  ${Else}
    nsExec::Exec 'sc.exe create ${SERVICE} binPath= "$R1" start= auto obj= "NT AUTHORITY\LocalService" DisplayName= "${NAME}"'
  ${EndIf}
  nsExec::Exec 'sc.exe description ${SERVICE} "Accounts, rooms and voice for the PCs of the café (Zrzur Café)."'
  ; stopped by a failure: started again after 5 s, 10 s, then 30 s
  nsExec::Exec 'sc.exe failure ${SERVICE} reset= 86400 actions= restart/5000/restart/10000/restart/30000'
  nsExec::Exec 'sc.exe failureflag ${SERVICE} 1'

  ; the café's network may reach the box, and nothing else may
  nsExec::Exec 'netsh advfirewall firewall delete rule name="${RULE}"'
  nsExec::Exec 'netsh advfirewall firewall delete rule name="${RULE_VOICE}"'
  nsExec::Exec 'netsh advfirewall firewall add rule name="${RULE}" dir=in action=allow program="$INSTDIR\${EXE}" remoteip=localsubnet profile=any enable=yes'
  nsExec::Exec 'netsh advfirewall firewall add rule name="${RULE_VOICE}" dir=in action=allow program="$INSTDIR\livekit-server.exe" remoteip=localsubnet profile=any enable=yes'

  nsExec::Exec 'sc.exe start ${SERVICE}'
  Pop $0
  ${If} $0 != 0
    MessageBox MB_ICONEXCLAMATION "$(NoService)" /SD IDOK
  ${EndIf}

  ; the owner's way in, and the box's data and logs
  WriteINIStr "$INSTDIR\owner-panel.url" "InternetShortcut" "URL" "${PANEL}"
  WriteINIStr "$INSTDIR\owner-panel.url" "InternetShortcut" "IconFile" "$INSTDIR\${EXE}"
  WriteINIStr "$INSTDIR\owner-panel.url" "InternetShortcut" "IconIndex" "0"
  CreateDirectory "$SMPROGRAMS\${NAME}"
  CreateShortcut "$SMPROGRAMS\${NAME}\$(PanelName).lnk" "$INSTDIR\owner-panel.url" "" "$INSTDIR\${EXE}" 0
  CreateShortcut "$SMPROGRAMS\${NAME}\$(DataName).lnk" "$Data"

  WriteRegStr HKLM "${KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKLM "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${KEY}" "Publisher" "Zrzur"
  WriteRegStr HKLM "${KEY}" "URLInfoAbout" "https://zrzur.com"
  WriteRegStr HKLM "${KEY}" "DisplayIcon" "$INSTDIR\${EXE}"
  WriteRegStr HKLM "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKLM "${KEY}" "DataLocation" "$Data"
  WriteRegStr HKLM "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "${KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKLM "${KEY}" "NoModify" 1
  WriteRegDWORD HKLM "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKLM "${KEY}" "EstimatedSize" $0
SectionEnd

Section "$(SecPanelLink)" SecDesk
  CreateShortcut "$DESKTOP\$(PanelName).lnk" "$INSTDIR\owner-panel.url" "" "$INSTDIR\${EXE}" 0
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "$(DescServer)"
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function un.onInit
  SetRegView 64
  SetShellVarContext all
  ${IfNot} ${Silent}
    !insertmacro MUI_UNGETLANGUAGE
  ${EndIf}
FunctionEnd

Section "Uninstall"
  ReadRegStr $Data HKLM "${KEY}" "DataLocation"
  nsExec::Exec 'sc.exe stop ${SERVICE}'
  Sleep 3000
  nsExec::Exec 'taskkill /F /IM ${EXE}'
  nsExec::Exec 'taskkill /F /IM livekit-server.exe'
  nsExec::Exec 'sc.exe delete ${SERVICE}'
  nsExec::Exec 'netsh advfirewall firewall delete rule name="${RULE}"'
  nsExec::Exec 'netsh advfirewall firewall delete rule name="${RULE_VOICE}"'
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\livekit-server.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\NOTICE"
  Delete "$INSTDIR\LIVEKIT-LICENSE"
  Delete "$INSTDIR\owner-panel.url"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}\*.lnk"
  RMDir "$SMPROGRAMS\${NAME}"
  Delete "$DESKTOP\$(PanelName).lnk"
  ; the café's data stays unless the owner says so
  ${If} $Data != ""
    ${GetParameters} $R0
    ClearErrors
    ${GetOptions} $R0 "/DELETEDATA" $R1
    ${If} ${Errors}
      ${IfNot} ${Silent}
        MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "$(AskData)" IDNO keep
        RMDir /r "$Data"
      ${EndIf}
    ${Else}
      RMDir /r "$Data"
    ${EndIf}
  ${EndIf}
  keep:
  DeleteRegKey HKLM "${KEY}"
SectionEnd
