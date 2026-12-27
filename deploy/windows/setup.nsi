; Run from a folder with portripple.exe, PortRipple.ico and the documents:
;   makensis -DVERSION=0.5.3 setup.nsi
Unicode true
SetCompressor /SOLID /FINAL lzma
Name "PortRipple"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "PortRipple"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "PortRipple Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "PortRipple contributors"
Icon "PortRipple.ico"
OutFile "PortRipple-Windows-x64-Setup.exe"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\PortRipple"
Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles
Section
SetOutPath "$INSTDIR"
; Windows cannot replace a running program but can rename it. A window or a
; mounted share keeps its old copy until it closes.
Delete "$INSTDIR\*.portripple-old"
GetTempFileName $0 "$INSTDIR"
Delete "$0"
Rename "$INSTDIR\portripple.exe" "$0.portripple-old"
GetTempFileName $1 "$INSTDIR"
Delete "$1"
Rename "$INSTDIR\yubiswitch.exe" "$1.portripple-old"
ClearErrors
File "portripple.exe"
IfErrors 0 written
; Keep the old version when the new one cannot be written.
Delete "$INSTDIR\portripple.exe"
Rename "$0.portripple-old" "$INSTDIR\portripple.exe"
Rename "$1.portripple-old" "$INSTDIR\yubiswitch.exe"
SetErrorLevel 2
Abort
written:
File /oname=yubiswitch.exe "portripple.exe"
Delete "$INSTDIR\*.portripple-old"
File "LICENSE"
File "OFL.txt"
File "README.md"
File "README.zh-CN.md"
File "README.zh-TW.md"
File "README.ja.md"
File "README.ko.md"
File "PortRipple.ico"
File "SECURITY.md"
WriteUninstaller "$INSTDIR\Uninstall.exe"
CreateShortcut "$SMPROGRAMS\PortRipple.lnk" "$INSTDIR\portripple.exe" "gui" "$INSTDIR\PortRipple.ico"
WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PortRipple" "DisplayName" "PortRipple"
WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PortRipple" "DisplayVersion" "${VERSION}"
WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PortRipple" "UninstallString" '"$INSTDIR\Uninstall.exe"'
SectionEnd
Section "Uninstall"
; The icon in the notification area ends the program if nothing is in use.
FindWindow $0 "PortRippleTray"
IntCmp $0 0 closed
SendMessage $0 16 0 0 /TIMEOUT=2000
Sleep 1000
closed:
DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "PortRipple"
Delete "$SMPROGRAMS\PortRipple.lnk"
Delete "$INSTDIR\*.portripple-old"
Delete "$INSTDIR\portripple.exe"
Delete "$INSTDIR\yubiswitch.exe"
Delete "$INSTDIR\LICENSE"
Delete "$INSTDIR\OFL.txt"
Delete "$INSTDIR\README.md"
Delete "$INSTDIR\README.zh-CN.md"
Delete "$INSTDIR\README.zh-TW.md"
Delete "$INSTDIR\README.ja.md"
Delete "$INSTDIR\README.ko.md"
Delete "$INSTDIR\PortRipple.ico"
Delete "$INSTDIR\SECURITY.md"
Delete "$INSTDIR\Uninstall.exe"
RMDir "$INSTDIR"
DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\PortRipple"
SectionEnd
