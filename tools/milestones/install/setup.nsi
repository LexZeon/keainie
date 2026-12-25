; SPDX-License-Identifier: MIT
; 验收用的 NSIS 安装包：安装包平常做的事各来一样。照 NSIS 3.13 自己的文档写（nsis.sourceforge.io/Docs）。
; 在放着 payload\、demo32.exe、demo64.exe 的文件夹里编：makensis.exe setup.nsi，出 nsis-setup.exe
Unicode true
SetCompressor /SOLID lzma
SetDateSave on
RequestExecutionLevel admin
Name "捏捏演示"
OutFile "nsis-setup.exe"
InstallDir "$PROGRAMFILES\捏捏演示"
InstallDirRegKey HKLM "Software\NieNieDemo" "Where"
ShowInstDetails show
ShowUninstDetails show
BrandingText "捏捏演示 1.2.3"

!include MUI2.nsh
!include x64.nsh
!include FileFunc.nsh
!include LogicLib.nsh
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\NieNieDemo"
!define MUI_ABORTWARNING
; 装完停在写着过程的那一页，不自己往下翻
!define MUI_FINISHPAGE_NOAUTOCLOSE
!define MUI_UNFINISHPAGE_NOAUTOCLOSE
!define MUI_FINISHPAGE_RUN "$INSTDIR\demo64.exe"
!define MUI_FINISHPAGE_RUN_PARAMETERS "$\"$INSTDIR\例子.nienie$\""
!define MUI_FINISHPAGE_SHOWREADME "$INSTDIR\说明.txt"
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!define MUI_STARTMENUPAGE_REGISTRY_ROOT HKLM
!define MUI_STARTMENUPAGE_REGISTRY_KEY "Software\NieNieDemo"
!define MUI_STARTMENUPAGE_REGISTRY_VALUENAME "StartMenu"
; 挑的语言记下来，卸载程序就不再问
!define MUI_LANGDLL_REGISTRY_ROOT HKCU
!define MUI_LANGDLL_REGISTRY_KEY "Software\NieNieDemo"
!define MUI_LANGDLL_REGISTRY_VALUENAME "Language"
Var menu

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "words.txt"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_STARTMENU nienie $menu
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"

VIProductVersion 1.2.3.0
VIAddVersionKey /LANG=1033 ProductName "NieNie Demo"
VIAddVersionKey /LANG=1033 FileVersion "1.2.3"
VIAddVersionKey /LANG=1033 FileDescription "NieNie Demo Setup"
VIAddVersionKey /LANG=1033 LegalCopyright "MIT"

LangString about_main 1033 "The program itself"
LangString about_main 2052 "程序本身"
LangString about_desk 1033 "Shortcut on the desktop"
LangString about_desk 2052 "桌面上放一个快捷方式"

Function .onInit
  !insertmacro MUI_LANGDLL_DISPLAY
FunctionEnd

Section "!Main" main
  SectionIn RO
  SetShellVarContext all
  SetOutPath "$INSTDIR"
  File /r "payload\*.*"
  File demo32.exe
  File demo64.exe
  ; 位数、文件夹转向：32 位的安装包往 64 位的 System32 放东西就靠它
  ${If} ${RunningX64}
    WriteINIStr "$INSTDIR\setup.ini" machine bits 64
  ${EndIf}
  ${DisableX64FSRedirection}
  ${If} ${FileExists} "$SYSDIR\wow64.dll"
    WriteINIStr "$INSTDIR\setup.ini" machine system "sees 64"
  ${EndIf}
  ${EnableX64FSRedirection}
  ${IfNot} ${FileExists} "$SYSDIR\wow64.dll"
    WriteINIStr "$INSTDIR\setup.ini" machine redirected yes
  ${EndIf}
  ; 装以前先读回自己写的，改名、删、带属性
  SetFileAttributes "$INSTDIR\lib\readme.txt" READONLY|HIDDEN
  Rename "$INSTDIR\资料\小文件 09.dat" "$INSTDIR\资料\改过名.dat"
  Delete "$INSTDIR\资料\小文件 19.dat"
  CopyFiles /SILENT "$INSTDIR\资料\一层" "$INSTDIR\抄一份"
  FileOpen $0 "$INSTDIR\write.log" w
  FileWriteUTF16LE /BOM $0 "写的一行$\r$\n"
  FileSeek $0 0 END
  FileWriteByte $0 65
  FileClose $0
  ; 临时文件、插件
  GetTempFileName $1
  Delete $1
  nsExec::ExecToStack '"$INSTDIR\demo32.exe" /say'
  Pop $1
  Pop $2
  StrCpy $2 $2 15
  WriteINIStr "$INSTDIR\setup.ini" run code $1
  WriteINIStr "$INSTDIR\setup.ini" run said $2
  ExecWait '"$INSTDIR\demo64.exe" /report "$INSTDIR\report.txt" 几个 "带 空格"' $1
  WriteINIStr "$INSTDIR\setup.ini" run waited $1
  System::Call 'kernel32::GetCurrentProcessId() i .r1'
  ${If} $1 > 0
    WriteINIStr "$INSTDIR\setup.ini" run plugin yes
  ${EndIf}
  UserInfo::GetAccountType
  Pop $1
  WriteINIStr "$INSTDIR\setup.ini" run account $1
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; 登记项：默认是 32 位那边，SetRegView 64 换过去
  WriteRegStr HKLM "Software\NieNieDemo" "Where" "$INSTDIR"
  WriteRegStr HKLM "Software\NieNieDemo" "Side" "32"
  SetRegView 64
  WriteRegStr HKLM "Software\NieNieDemo" "Side" "64"
  WriteRegStr HKLM "Software\NieNieDemo\Capabilities\FileAssociations" ".nienie" "NieNieDemo.Document"
  WriteRegStr HKLM "Software\RegisteredApplications" "NieNieDemo" "Software\NieNieDemo\Capabilities"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\App Paths\nienie.exe" "" "$INSTDIR\demo64.exe"
  WriteRegStr HKLM "Software\Microsoft\Windows\CurrentVersion\App Paths\nienie.exe" "Path" "$INSTDIR"
  WriteRegStr HKLM "${UNINSTALL}" "DisplayName" "捏捏演示 1.2.3"
  WriteRegStr HKLM "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKLM "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegStr HKLM "${UNINSTALL}" "DisplayIcon" "$INSTDIR\demo64.exe,0"
  WriteRegStr HKLM "${UNINSTALL}" "DisplayVersion" "1.2.3"
  WriteRegStr HKLM "${UNINSTALL}" "Publisher" "NieNie"
  WriteRegStr HKLM "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegDWORD HKLM "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINSTALL}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKLM "${UNINSTALL}" "EstimatedSize" "$0"
  SetRegView 32
  ; 文件关联
  WriteRegStr HKCR ".nienie" "" "NieNieDemo.Document"
  WriteRegStr HKCR ".nienie\OpenWithProgids" "NieNieDemo.Document" ""
  WriteRegStr HKCR "NieNieDemo.Document" "" "捏捏的文件"
  WriteRegStr HKCR "NieNieDemo.Document\DefaultIcon" "" "$INSTDIR\demo64.exe,0"
  WriteRegStr HKCR "NieNieDemo.Document\shell\open\command" "" '"$INSTDIR\demo64.exe" "%1"'
  WriteRegStr HKCR "NieNieDemo.Document\shell\report\command" "" '"$INSTDIR\demo32.exe" /report "$INSTDIR\verb.txt" "%1"'
  ; 几种值
  WriteRegStr HKCU "Software\NieNieDemo" "Text" "捏"
  WriteRegExpandStr HKCU "Software\NieNieDemo" "Expand" "%TEMP%\捏"
  WriteRegBin HKCU "Software\NieNieDemo" "Binary" 00ff10a5
  WriteRegMultiStr /REGEDIT5 HKCU "Software\NieNieDemo" "Multi" 4f,00,6e,00,65,00,00,00,54,00,77,00,6f,00,00,00,00,00
  WriteRegDWORD HKCU "Software\NieNieDemo" "Number" 0xfedcba98
  ReadRegStr $0 HKLM "Software\Microsoft\Windows NT\CurrentVersion" "ProductName"
  ${If} $0 != ""
    WriteINIStr "$INSTDIR\setup.ini" run product yes
  ${EndIf}

  !insertmacro MUI_STARTMENU_WRITE_BEGIN nienie
    CreateDirectory "$SMPROGRAMS\$menu"
    SetOutPath "$INSTDIR"
    CreateShortcut "$SMPROGRAMS\$menu\捏捏演示.lnk" "$INSTDIR\demo64.exe" '"$INSTDIR\例子.nienie"' "$INSTDIR\demo64.exe" 0 SW_SHOWNORMAL "CONTROL|ALT|N" "开捏捏演示"
    SetOutPath "$INSTDIR\lib"
    CreateShortcut "$SMPROGRAMS\$menu\report.lnk" "$INSTDIR\demo32.exe" '/report "$INSTDIR\link.txt" from-link'
    CreateShortcut "$SMPROGRAMS\$menu\卸载.lnk" "$INSTDIR\uninstall.exe"
    WriteINIStr "$SMPROGRAMS\$menu\site.url" "InternetShortcut" "URL" "https://example.com/"
  !insertmacro MUI_STARTMENU_WRITE_END
  SetOutPath "$INSTDIR"
  System::Call 'shell32::SHChangeNotify(i 0x08000000, i 0, p 0, p 0)'
SectionEnd

Section "Desktop" desk
  SetShellVarContext current
  CreateShortcut "$DESKTOP\捏捏演示.lnk" "$INSTDIR\demo64.exe" "" "" 0 SW_SHOWMAXIMIZED
SectionEnd

Section /o "Extra" extra
  FileOpen $0 "$INSTDIR\extra.txt" w
  FileWrite $0 "extra"
  FileClose $0
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${main} $(about_main)
  !insertmacro MUI_DESCRIPTION_TEXT ${desk} $(about_desk)
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Function un.onInit
  !insertmacro MUI_UNGETLANGUAGE
FunctionEnd

Section "Uninstall"
  SetShellVarContext all
  !insertmacro MUI_STARTMENU_GETFOLDER nienie $menu
  Delete "$SMPROGRAMS\$menu\捏捏演示.lnk"
  Delete "$SMPROGRAMS\$menu\report.lnk"
  Delete "$SMPROGRAMS\$menu\卸载.lnk"
  Delete "$SMPROGRAMS\$menu\site.url"
  RMDir "$SMPROGRAMS\$menu"
  SetShellVarContext current
  Delete "$DESKTOP\捏捏演示.lnk"
  RMDir /r "$INSTDIR"
  DeleteRegKey HKCR ".nienie"
  DeleteRegKey HKCR "NieNieDemo.Document"
  DeleteRegKey HKCU "Software\NieNieDemo"
  DeleteRegKey HKLM "Software\NieNieDemo"
  SetRegView 64
  DeleteRegKey HKLM "Software\NieNieDemo"
  DeleteRegValue HKLM "Software\RegisteredApplications" "NieNieDemo"
  DeleteRegKey HKLM "Software\Microsoft\Windows\CurrentVersion\App Paths\nienie.exe"
  DeleteRegKey HKLM "${UNINSTALL}"
SectionEnd
