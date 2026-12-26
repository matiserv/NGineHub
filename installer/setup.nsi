; Uruchamiaj przez package.ps1. Wszystkie operacje dotyczą bieżącego użytkownika.
Unicode true
RequestExecutionLevel user
ManifestDPIAware true
SetCompressor /SOLID lzma
!include MUI2.nsh
!include LogicLib.nsh
!include Sections.nsh
!include x64.nsh
!include FileFunc.nsh
!include WordFunc.nsh

Var Stage
Var PreviousVersion

!define APP "NGineHub"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP}"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"

Name "${APP}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\${APP}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "FileDescription" "${APP} Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" ""

!define MUI_ICON "${__FILEDIR__}\nginehub.ico"
!define MUI_UNICON "${__FILEDIR__}\nginehub.ico"
!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "${UNINSTALL}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "InstallerLanguage"
!define MUI_LANGDLL_ALWAYSSHOW
!define MUI_LANGDLL_WINDOWTITLE "${APP}"
!define MUI_LANGDLL_INFO "Language / Język / Sprache / Langue"
!define MUI_COMPONENTSPAGE_NODESC
!define MUI_FINISHPAGE_RUN "$INSTDIR\nginehub.exe"
!define MUI_UNCONFIRMPAGE_TEXT_TOP "$(un.Confirm)"
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Polish"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_RESERVEFILE_LANGDLL

!macro Text Key PL EN DE FR
  LangString ${Key} ${LANG_POLISH} "${PL}"
  LangString ${Key} ${LANG_ENGLISH} "${EN}"
  LangString ${Key} ${LANG_GERMAN} "${DE}"
  LangString ${Key} ${LANG_FRENCH} "${FR}"
!macroend

!insertmacro Text DesktopLink "Skrót na pulpicie" "Desktop shortcut" "Desktopverknüpfung" "Raccourci sur le bureau"
!insertmacro Text WrongSystem \
  "NGineHub wymaga 64-bitowego systemu Windows." \
  "NGineHub requires 64-bit Windows." \
  "NGineHub benötigt ein 64-Bit-Windows." \
  "NGineHub nécessite Windows 64 bits."
!insertmacro Text Busy \
  "Inna instalacja NGineHub jest w toku." \
  "Another NGineHub setup is running." \
  "Eine weitere NGineHub-Installation läuft bereits." \
  "Une autre installation de NGineHub est en cours."
!insertmacro Text CloseError \
  "Nie udało się zakończyć $1. Zamknij aplikację i gry korzystające z jej dodatków, a następnie spróbuj ponownie." \
  "Could not stop $1. Close the app and any games using its plugins, then try again." \
  "$1 konnte nicht beendet werden. Schließe die App und Spiele, die ihre Plugins verwenden, und versuche es erneut." \
  "Impossible d’arrêter $1. Fermez l’application et les jeux qui utilisent ses extensions, puis réessayez."
!insertmacro Text FileError \
  "Nie udało się zainstalować plików. Sprawdź wolne miejsce i dostęp do $INSTDIR." \
  "Could not install files. Check free space and access to $INSTDIR." \
  "Installation fehlgeschlagen. Prüfe den freien Speicherplatz und den Zugriff auf $INSTDIR." \
  "Installation impossible. Vérifiez l’espace disponible et les droits d’accès à $INSTDIR."
!insertmacro Text RestoreError \
  "Nie udało się przywrócić wszystkich plików. Poprzednie wersje znajdziesz w $Stage\old." \
  "Some files could not be restored. Previous versions are in $Stage\old." \
  "Einige Dateien konnten nicht wiederhergestellt werden. Vorherige Versionen liegen in $Stage\old." \
  "Certains fichiers n’ont pas pu être restaurés. Les versions précédentes se trouvent dans $Stage\old."
!insertmacro Text LinkError \
  "Instalacja zakończona. Nie udało się utworzyć wszystkich skrótów. Aplikację znajdziesz w $INSTDIR." \
  "Installed. Some shortcuts could not be created. Find the app in $INSTDIR." \
  "Installiert. Einige Verknüpfungen konnten nicht erstellt werden. Die App liegt in $INSTDIR." \
  "Installation terminée. Certains raccourcis n’ont pas pu être créés. L’application se trouve dans $INSTDIR."
!insertmacro Text un.Confirm \
  "Usunąć NGineHub wraz z integracjami? Twoje profile i ustawienia pozostaną na dysku." \
  "Remove NGineHub and its integrations? Your profiles and settings will be kept." \
  "NGineHub und die Integrationen entfernen? Deine Profile und Einstellungen bleiben erhalten." \
  "Supprimer NGineHub et ses intégrations ? Vos profils et paramètres seront conservés."
!insertmacro Text un.Audio \
  "Systemowy efekt AudioNgine jest włączony. Jeśli chcesz go usunąć, anuluj i wyłącz efekt w panelu AudioNgine. Kontynuować bez usuwania efektu?" \
  "A system-wide AudioNgine audio effect is active. To remove it, cancel and disable the effect in AudioNgine. Continue without removing it?" \
  "Ein systemweiter AudioNgine-Audioeffekt ist aktiv. Zum Entfernen abbrechen und den Effekt in AudioNgine deaktivieren. Ohne Entfernen fortfahren?" \
  "Un effet audio système de AudioNgine est actif. Pour le retirer, annulez et désactivez-le dans AudioNgine. Continuer sans le retirer ?"
!insertmacro Text un.FileError \
  "Nie udało się usunąć wszystkich plików. Zamknij aplikacje korzystające z NGineHub i ponów odinstalowanie." \
  "Could not remove all files. Close applications using NGineHub and run the uninstaller again." \
  "Einige Dateien konnten nicht entfernt werden. Schließe alle Apps, die NGineHub verwenden, und starte die Deinstallation erneut." \
  "Impossible de supprimer tous les fichiers. Fermez les applications utilisant NGineHub puis relancez la désinstallation."

; Każde wydanie podmienia tylko poniższe pliki. Nigdy nie usuwamy katalogu
; użytkownika rekurencyjnie, bo są w nim też profile, kopie i dane urządzeń.
!macro Payload Action
  !insertmacro ${Action} "nginehub.exe"
  !insertmacro ${Action} "audiongine.exe"
  !insertmacro ${Action} "audiongine-engine.exe"
  !insertmacro ${Action} "steelngine.exe"
  !insertmacro ${Action} "logingine.exe"
  !insertmacro ${Action} "hyperngine.exe"
  !insertmacro ${Action} "gigangine.exe"
  !insertmacro ${Action} "gainngine.exe"
  !insertmacro ${Action} "razengine.exe"
  !insertmacro ${Action} "nubingine.exe"
  !insertmacro ${Action} "darkngine.exe"
  !insertmacro ${Action} "genengine.exe"
  !insertmacro ${Action} "asungine.exe"
  !insertmacro ${Action} "corsngine.exe"
  !insertmacro ${Action} "lumingine.exe"
  !insertmacro ${Action} "wootngine.exe"
  !insertmacro ${Action} "qmkngine.exe"
  !insertmacro ${Action} "rocngine.exe"
  !insertmacro ${Action} "endongine.exe"
  !insertmacro ${Action} "coolngine.exe"
  !insertmacro ${Action} "mystngine.exe"
  !insertmacro ${Action} "aimngine.exe"
  !insertmacro ${Action} "ngine-chatmix.exe"
  !insertmacro ${Action} "steelngine-engine.exe"
  !insertmacro ${Action} "logingine-engine.exe"
  !insertmacro ${Action} "steelngine_effect.dll"
  !insertmacro ${Action} "lifengine_ets2.dll"
  !insertmacro ${Action} "THIRD-PARTY-NOTICES.txt"
  !insertmacro ${Action} "OpenRGB.zip"
  !insertmacro ${Action} "OpenRGB-LICENSE.txt"
  !insertmacro ${Action} "OpenRGB-source.tar.gz"
!macroend

!macro AllFiles Action
  !insertmacro Payload ${Action}
  !insertmacro ${Action} "uninstall.exe"
!macroend

!macro Init
  SetShellVarContext current
  SetRegView 64
  StrCpy $INSTDIR "$LOCALAPPDATA\${APP}"
  System::Call 'kernel32::CreateMutexW(p0,i0,w "Local\NGineHub.Setup") p.r0 ?e'
  Pop $1
  ${If} $0 == 0
  ${OrIf} $1 == 183
    MessageBox MB_ICONSTOP "$(Busy)" /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
!macroend

!macro Stop File Arg
  ${If} ${FileExists} "$INSTDIR\${File}"
    StrCpy $1 "${File}"
    ${Do}
      ClearErrors
      ExecWait '"$INSTDIR\${File}" ${Arg}' $0
      ${IfNot} ${Errors}
      ${AndIf} $0 == 0
        ${ExitDo}
      ${EndIf}
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(CloseError)" /SD IDCANCEL IDRETRY +3
      SetErrorLevel 2
      Abort
    ${Loop}
  ${EndIf}
!macroend

; Stabilne identyfikatory paneli są też nazwami plików z wersji do 0.3.1.
!macro RenamedLaunchers Action
  !insertmacro ${Action} "gigabyte" "gigangine.exe"
  !insertmacro ${Action} "gainward" "gainngine.exe"
  !insertmacro ${Action} "razer" "razengine.exe"
  !insertmacro ${Action} "nubi" "nubingine.exe"
  !insertmacro ${Action} "dark" "darkngine.exe"
  !insertmacro ${Action} "genesis" "genengine.exe"
  !insertmacro ${Action} "asus" "asungine.exe"
  !insertmacro ${Action} "corsair" "corsngine.exe"
  !insertmacro ${Action} "network" "lumingine.exe"
  !insertmacro ${Action} "wooting" "wootngine.exe"
  !insertmacro ${Action} "via" "qmkngine.exe"
  !insertmacro ${Action} "roccat" "rocngine.exe"
  !insertmacro ${Action} "endorfy" "endongine.exe"
  !insertmacro ${Action} "coolermaster" "coolngine.exe"
  !insertmacro ${Action} "msi" "mystngine.exe"
  !insertmacro ${Action} "aim" "aimngine.exe"
!macroend

; LogiNGine zachowuje identyfikator integracji i pliki profili.
!macro RenamedLogiApps Action
  !insertmacro ${Action} "lifengine" "logingine.exe"
  !insertmacro ${Action} "lifengine-engine" "logingine-engine.exe"
!macroend

!macro StopPanel Id File
  ; Zamykamy panel przez właściwy hub także przy aktualizacji starej instalacji.
  ${If} ${FileExists} "$INSTDIR\${File}"
  ${OrIf} ${FileExists} "$INSTDIR\${Id}.exe"
    !insertmacro Stop "nginehub.exe" "--only ${Id} --quit"
  ${EndIf}
!macroend

!macro StopApps LifeCommand
  ; Najpierw panele, żeby po zamknięciu silnika nie uruchomiły go ponownie.
  !insertmacro Stop "nginehub.exe" "--quit"
  !insertmacro Stop "audiongine.exe" "--quit"
  !insertmacro Stop "steelngine.exe" "--quit"
  !insertmacro StopPanel "lifengine" "logingine.exe"
  !insertmacro Stop "hyperngine.exe" "--quit"
  !insertmacro RenamedLaunchers StopPanel
  !insertmacro Stop "audiongine-engine.exe" "--quit"
  !insertmacro Stop "steelngine-engine.exe" "--quit"
  ${If} ${FileExists} "$INSTDIR\logingine-engine.exe"
    !insertmacro Stop "logingine-engine.exe" "${LifeCommand}"
  ${Else}
    !insertmacro Stop "lifengine-engine.exe" "${LifeCommand}"
  ${EndIf}
!macroend

!macro Extract FileName
  File "${BIN}\${FileName}"
  IfErrors failed
!macroend

!macro RequireFreeName FileName
  IfFileExists "$INSTDIR\${FileName}" abortInstall
!macroend

!macro Replace FileName
  ${If} ${FileExists} "$INSTDIR\${FileName}"
    Rename "$INSTDIR\${FileName}" "$Stage\old\${FileName}"
    IfErrors rollback
  ${EndIf}
  Rename "$Stage\new\${FileName}" "$INSTDIR\${FileName}"
  IfErrors rollback
!macroend

!macro Restore FileName
  ; Brak nowego pliku w katalogu roboczym oznacza udaną podmianę.
  ${IfNot} ${FileExists} "$Stage\new\${FileName}"
    Delete "$INSTDIR\${FileName}"
  ${EndIf}
  ${If} ${FileExists} "$Stage\old\${FileName}"
    Rename "$Stage\old\${FileName}" "$INSTDIR\${FileName}"
  ${EndIf}
!macroend

; Przenoś wyłącznie stare programy z wersją zgodną z poprzednim hubem.
; Inne pliki użytkownika o podobnych nazwach zostają na miejscu.
!macro StageLegacy Id File
  ${If} ${FileExists} "$INSTDIR\${Id}.exe"
    ClearErrors
    GetDLLVersion "$INSTDIR\${Id}.exe" $4 $5
    ${IfNot} ${Errors}
    ${AndIf} $4 == $2
    ${AndIf} $5 == $3
      Rename "$INSTDIR\${Id}.exe" "$Stage\old\${Id}.exe"
      IfErrors rollback
    ${EndIf}
    ClearErrors
  ${EndIf}
!macroend

!macro RestoreLegacy Id File
  ${If} ${FileExists} "$Stage\old\${Id}.exe"
    Rename "$Stage\old\${Id}.exe" "$INSTDIR\${Id}.exe"
  ${EndIf}
!macroend

!macro CleanLegacy Id File
  Delete "$Stage\old\${Id}.exe"
!macroend

!macro CleanFile FileName
  Delete "$Stage\new\${FileName}"
  Delete "$Stage\old\${FileName}"
!macroend

Function CleanStage
  SetOutPath "$INSTDIR"
  !insertmacro AllFiles CleanFile
  !insertmacro RenamedLaunchers CleanLegacy
  !insertmacro RenamedLogiApps CleanLegacy
  RMDir "$Stage\new"
  RMDir "$Stage\old"
  RMDir "$Stage"
FunctionEnd

Section "NGineHub" SecApp
  SectionIn RO
  ReadRegStr $PreviousVersion HKCU "${UNINSTALL}" "DisplayVersion"
  ${If} $PreviousVersion != ""
    !insertmacro StopApps "--zakoncz"
  ${Else}
    ; Nie zastępuj nieznanych plików w miejscu pierwszej instalacji.
    !insertmacro AllFiles RequireFreeName
  ${EndIf}

  ; Rozpakowanie i kopia poprzedniej wersji na tym samym woluminie.
  ClearErrors
  SetOutPath "$INSTDIR"
  IfErrors abortInstall
  GetTempFileName $Stage "$INSTDIR"
  IfErrors abortInstall
  Delete "$Stage"
  IfErrors abortInstall
  CreateDirectory "$Stage\old"
  IfErrors abortInstall
  SetOutPath "$Stage\new"
  IfErrors failed
  SetOverwrite try
  !insertmacro Payload Extract
  WriteUninstaller "$Stage\new\uninstall.exe"
  IfErrors failed
  SetOutPath "$INSTDIR"
  IfErrors failed
  ${If} $PreviousVersion != ""
    ReadRegStr $0 HKCU "${UNINSTALL}" "InstallLocation"
    ${If} $0 == "$INSTDIR"
      ClearErrors
      GetDLLVersion "$INSTDIR\nginehub.exe" $2 $3
      ${IfNot} ${Errors}
        ${VersionCompare} "$PreviousVersion" "0.3.2" $0
        ${If} $0 == 2
          !insertmacro RenamedLaunchers StageLegacy
        ${EndIf}
        ${VersionCompare} "$PreviousVersion" "0.3.8" $0
        ${If} $0 == 2
          !insertmacro RenamedLogiApps StageLegacy
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${EndIf}
  ClearErrors
  !insertmacro AllFiles Replace

  ClearErrors
  WriteRegStr HKCU "${UNINSTALL}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINSTALL}" "DisplayIcon" "$INSTDIR\nginehub.exe"
  WriteRegStr HKCU "${UNINSTALL}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL}" "NoRepair" 1
  WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "${VERSION}"
  IfErrors registryFailed
  ; Ostatni zapis rejestru. Nie włączaj autostartu, jeśli nie był włączony,
  ; i nie zmieniaj wpisu innej instalacji ani wersji przenośnej.
  ${If} $PreviousVersion != ""
    ReadRegStr $0 HKCU "${RUN}" "RazeNGine"
    ${If} $0 == '"$INSTDIR\razer.exe" --tray'
      ClearErrors
      WriteRegStr HKCU "${RUN}" "RazeNGine" '"$INSTDIR\razengine.exe" --tray'
      IfErrors registryFailed
    ${EndIf}
    ReadRegStr $0 HKCU "${RUN}" "LifeNgine"
    ${If} $0 == '"$INSTDIR\lifengine-engine.exe"'
      ReadRegStr $1 HKCU "${RUN}" "LogiNGine"
      ${If} $1 == ""
        ClearErrors
        WriteRegStr HKCU "${RUN}" "LogiNGine" '"$INSTDIR\logingine-engine.exe"'
        IfErrors registryFailed
      ${EndIf}
      DeleteRegValue HKCU "${RUN}" "LifeNgine"
    ${EndIf}
  ${EndIf}
  Call CleanStage
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL}" "EstimatedSize" $0

  ClearErrors
  CreateDirectory "$SMPROGRAMS\${APP}"
  CreateShortcut "$SMPROGRAMS\${APP}\${APP}.lnk" "$INSTDIR\nginehub.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\SteelNgine.lnk" "$INSTDIR\steelngine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\AudioNgine.lnk" "$INSTDIR\audiongine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\HyperNgine.lnk" "$INSTDIR\hyperngine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\LogiNGine.lnk" "$INSTDIR\logingine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\GigaNgine.lnk" "$INSTDIR\gigangine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\GainNgine.lnk" "$INSTDIR\gainngine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\RazeNGine.lnk" "$INSTDIR\razengine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\NubiNgine.lnk" "$INSTDIR\nubingine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\DarkNgine.lnk" "$INSTDIR\darkngine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\GeneNgine.lnk" "$INSTDIR\genengine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\AsuNgine.lnk" "$INSTDIR\asungine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\CorsNgine.lnk" "$INSTDIR\corsngine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\LumiNgine.lnk" "$INSTDIR\lumingine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\WootNgine.lnk" "$INSTDIR\wootngine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\QmkNgine.lnk" "$INSTDIR\qmkngine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\RocNgine.lnk" "$INSTDIR\rocngine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\EndoNgine.lnk" "$INSTDIR\endongine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\CoolNgine.lnk" "$INSTDIR\coolngine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\MystNgine.lnk" "$INSTDIR\mystngine.exe"
  CreateShortcut "$SMPROGRAMS\${APP}\AimNgine.lnk" "$INSTDIR\aimngine.exe"
  ${If} ${Errors}
    MessageBox MB_ICONEXCLAMATION "$(LinkError)" /SD IDOK
  ${Else}
    ; Remove the old display name only after the new shortcuts were created.
    Delete "$SMPROGRAMS\${APP}\GainNgnie.lnk"
    Delete "$SMPROGRAMS\${APP}\LifeNgine.lnk"
  ${EndIf}
  Goto done

  registryFailed:
    ${If} $PreviousVersion == ""
      DeleteRegKey HKCU "${UNINSTALL}"
    ${Else}
      WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "$PreviousVersion"
    ${EndIf}
  rollback:
    ClearErrors
    !insertmacro AllFiles Restore
    !insertmacro RenamedLaunchers RestoreLegacy
    !insertmacro RenamedLogiApps RestoreLegacy
    ${If} ${Errors}
      SetErrorLevel 3
      Abort "$(RestoreError)"
    ${EndIf}
  failed:
    Call CleanStage
  abortInstall:
    SetErrorLevel 2
    Abort "$(FileError)"
  done:
SectionEnd

Section /o "$(DesktopLink)" SecDesktop
  ClearErrors
  CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\nginehub.exe"
  ${If} ${Errors}
    MessageBox MB_ICONEXCLAMATION "$(LinkError)" /SD IDOK
  ${EndIf}
SectionEnd

Section "-shortcuts"
  ${IfNot} ${SectionIsSelected} ${SecDesktop}
    Delete "$DESKTOP\${APP}.lnk"
  ${EndIf}
SectionEnd

Function .onInit
  SetRegView 64
  !insertmacro MUI_LANGDLL_DISPLAY
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "$(WrongSystem)" /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  !insertmacro Init
  ${If} ${FileExists} "$DESKTOP\${APP}.lnk"
    !insertmacro SelectSection ${SecDesktop}
  ${EndIf}
FunctionEnd

Function un.onInit
  SetRegView 64
  !insertmacro MUI_UNGETLANGUAGE
  !insertmacro Init
  ; Efekty systemowe instaluje użytkownik oddzielnie. Nie modyfikujemy HKLM.
  ReadRegStr $0 HKLM "SOFTWARE\SteelNgine\Efekt" "Wyjscie"
  ReadRegStr $1 HKLM "SOFTWARE\SteelNgine\Glos" "Wyjscie"
  ${If} $0 != ""
  ${OrIf} $1 != ""
    MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "$(un.Audio)" /SD IDNO IDYES +3
    SetErrorLevel 2
    Abort
  ${EndIf}
FunctionEnd

!macro RemoveFile FileName
  Delete "$INSTDIR\${FileName}"
!macroend

!macro RemoveAutostart App Command
  ReadRegStr $0 HKCU "${RUN}" "${App}"
  ${If} $0 == '${Command}'
    DeleteRegValue HKCU "${RUN}" "${App}"
  ${EndIf}
!macroend

Section "Uninstall"
  ; --odinstaluj obejmuje zamknięcie oraz przywrócenie ustawień G HUB.
  !insertmacro StopApps "--odinstaluj"
  ClearErrors
  !insertmacro Payload RemoveFile
  ${If} ${Errors}
    SetErrorLevel 2
    Abort "$(un.FileError)"
  ${EndIf}
  !insertmacro RemoveAutostart "SteelNgine" '"$INSTDIR\steelngine-engine.exe"'
  !insertmacro RemoveAutostart "AudioNgine" '"$INSTDIR\audiongine-engine.exe" --startup'
  !insertmacro RemoveAutostart "LogiNGine" '"$INSTDIR\logingine-engine.exe"'
  !insertmacro RemoveAutostart "LifeNgine" '"$INSTDIR\lifengine-engine.exe"'
  !insertmacro RemoveAutostart "HyperNgine" '"$INSTDIR\hyperngine.exe" --tray'
  !insertmacro RemoveAutostart "${APP}" '"$INSTDIR\nginehub.exe" --tray'
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\${APP}"
  !insertmacro RemoveAutostart "RazeNGine" '"$INSTDIR\razengine.exe" --tray'
  Delete "$SMPROGRAMS\${APP}\RazeNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\NubiNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\DarkNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\GeneNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\AsuNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\CorsNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\LumiNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\WootNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\QmkNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\RocNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\EndoNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\CoolNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\MystNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\AimNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\${APP}.lnk"
  Delete "$SMPROGRAMS\${APP}\SteelNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\AudioNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\LogiNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\LifeNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\HyperNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\GigaNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\GainNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\GainNgnie.lnk"
  RMDir "$SMPROGRAMS\${APP}"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegKey HKCU "${UNINSTALL}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
