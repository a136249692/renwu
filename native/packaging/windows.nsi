Unicode true

!ifndef VERSION
  !error "VERSION must be provided"
!endif
!ifndef ROOT
  !error "ROOT must be provided"
!endif
!ifndef OUT_FILE
  !error "OUT_FILE must be provided"
!endif

Name "TaskManager"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\TaskManager"
InstallDirRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\TaskManager" "InstallLocation"
RequestExecutionLevel user
Icon "${ROOT}\native\packaging\icons\icon.ico"
ShowInstDetails show
ShowUninstDetails show

Page directory
Page instfiles
UninstPage uninstConfirm
UninstPage instfiles

Section "Install"
  SetOutPath "$INSTDIR"
  nsExec::ExecToLog 'taskkill /F /T /IM TaskManager.exe'
  Sleep 500
  File /oname=TaskManager.exe "${ROOT}\target\release\glass-canvas-native.exe"
  File /oname=TaskManager.ico "${ROOT}\native\packaging\icons\icon.ico"

  CreateDirectory "$SMPROGRAMS\TaskManager"
  CreateShortcut "$SMPROGRAMS\TaskManager\TaskManager.lnk" "$INSTDIR\TaskManager.exe" "" "$INSTDIR\TaskManager.ico"
  CreateShortcut "$DESKTOP\TaskManager.lnk" "$INSTDIR\TaskManager.exe" "" "$INSTDIR\TaskManager.ico"

  WriteUninstaller "$INSTDIR\Uninstall.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\TaskManager" "DisplayName" "TaskManager"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\TaskManager" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\TaskManager" "Publisher" "TaskManager"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\TaskManager" "DisplayIcon" "$INSTDIR\TaskManager.exe"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\TaskManager" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\TaskManager" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\TaskManager" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\TaskManager" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\TaskManager" "NoRepair" 1
  ExecShell "" "$INSTDIR\TaskManager.exe"
SectionEnd

Section "Uninstall"
  nsExec::ExecToLog 'taskkill /F /T /IM TaskManager.exe'
  Sleep 500
  Delete "$DESKTOP\TaskManager.lnk"
  Delete "$SMPROGRAMS\TaskManager\TaskManager.lnk"
  RMDir "$SMPROGRAMS\TaskManager"
  Delete "$INSTDIR\TaskManager.exe"
  Delete "$INSTDIR\TaskManager.ico"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\TaskManager"
SectionEnd
