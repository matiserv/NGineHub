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
!include "${__FILEDIR__}\moments.nsh"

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
!insertmacro Text MomentsBusy \
  "Nie można teraz zastąpić pliku momentsNgine. Poczekaj na zakończenie zapisu klipu lub eksportu i spróbuj ponownie." \
  "The momentsNgine file is still in use or unavailable. Wait for clips and exports to finish and try again." \
  "Die Datei von momentsNgine ist noch belegt oder nicht verfügbar. Warte, bis die Clips und Exporte gespeichert sind, und versuche es erneut." \
  "Le fichier momentsNgine est occupé ou indisponible. Attendez la fin de l’enregistrement ou de l’exportation et réessayez."
!insertmacro Text CloseError \
  "Nie udało się zakończyć $1. Zamknij aplikację i gry korzystające z jej dodatków, a następnie spróbuj ponownie." \
  "Could not stop $1. Close the app and any games using its plugins, then try again." \
  "$1 konnte nicht beendet werden. Schließe die App und Spiele, die ihre Plugins verwenden, und versuche es erneut." \
  "Impossible d’arrêter $1. Fermez l’application et les jeux qui utilisent ses extensions, puis réessayez."
!insertmacro Text NameInUse \
  "Plik $1 już istnieje. Zachowaj kopię i przenieś go przed pierwszą instalacją." \
  "The file $1 already exists. Back it up and move it before installing." \
  "Die Datei $1 ist bereits vorhanden. Sichere und verschiebe sie vor der Installation." \
  "Le fichier $1 existe déjà. Sauvegardez-le et déplacez-le avant l’installation."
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
  "Systemowy efekt AudioNGine jest włączony. Jeśli chcesz go usunąć, anuluj i wyłącz efekt w panelu AudioNGine. Kontynuować bez usuwania efektu?" \
  "A system-wide AudioNGine audio effect is active. To remove it, cancel and disable the effect in AudioNGine. Continue without removing it?" \
  "Ein systemweiter AudioNGine-Audioeffekt ist aktiv. Zum Entfernen abbrechen und den Effekt in AudioNGine deaktivieren. Ohne Entfernen fortfahren?" \
  "Un effet audio système de AudioNGine est actif. Pour le retirer, annulez et désactivez-le dans AudioNGine. Continuer sans le retirer ?"
!insertmacro Text un.Lightsync \
  "Wyłączyć obsługę LIGHTSYNC bez G HUB dla wszystkich użytkowników? Zapisane wpisy G HUB wrócą na miejsce aktywnych wpisów NGine. Zamknij gry i potwierdź zmianę jako administrator. Wybierz Nie, aby zachować moduł dla innych instalacji NGineHub." \
  "Turn off LIGHTSYNC without G HUB for all users? NGine will restore any saved G HUB entries where NGine is still registered. Close games and confirm as administrator. Choose No to keep the provider for other NGineHub installations." \
  "LIGHTSYNC ohne G HUB für alle Benutzer deaktivieren? NGine stellt gesicherte G HUB-Einträge wieder her, sofern NGine noch registriert ist. Schließe die Spiele und bestätige mit Administratorrechten. Wähle Nein, um das Modul für andere NGineHub-Installationen zu behalten." \
  "Désactiver LIGHTSYNC sans G HUB pour tous les utilisateurs ? NGine restaurera les entrées G HUB sauvegardées là où NGine est encore enregistré. Fermez les jeux et confirmez en tant qu’administrateur. Choisissez Non pour conserver le module pour les autres installations de NGineHub."
!insertmacro Text un.LightsyncFailed \
  "Nie udało się wyłączyć modułu LIGHTSYNC. Zamknij gry i sprawdź stan modułu w Studiu RGB przed ponowną próbą." \
  "Could not turn off LIGHTSYNC. Close games and check the provider status in RGB Studio before retrying." \
  "LIGHTSYNC konnte nicht deaktiviert werden. Schließe die Spiele und prüfe vor dem nächsten Versuch den Modulstatus im RGB-Studio." \
  "Impossible de désactiver LIGHTSYNC. Fermez les jeux et vérifiez l’état du module dans le Studio RGB avant de réessayer."
!insertmacro Text un.AudioRecovery \
  "Nie udało się potwierdzić przywrócenia wszystkich ustawień dźwięku. Głośność aplikacji, domyślne urządzenia lub wyciszenie mikrofonu mogą pozostać zmienione.$\r$\n$\r$\nTak — spróbuj ponownie po podłączeniu urządzeń i uruchomieniu aplikacji.$\r$\nNie — odinstaluj mimo to. Pliki odzyskiwania pozostaną na dysku.$\r$\nAnuluj — zachowaj NGineHub." \
  "Some audio settings could not be verified. App volumes, default devices or microphone mute may still be changed.$\r$\n$\r$\nYes — retry after reconnecting devices and opening your apps.$\r$\nNo — uninstall anyway and keep recovery files on disk.$\r$\nCancel — keep NGineHub installed." \
  "Die Wiederherstellung aller Audioeinstellungen konnte nicht bestätigt werden. App-Lautstärken, Standardgeräte oder die Mikrofonstummschaltung können noch geändert sein.$\r$\n$\r$\nJa — Geräte anschließen, Apps öffnen und erneut versuchen.$\r$\nNein — trotzdem deinstallieren und Wiederherstellungsdateien behalten.$\r$\nAbbrechen — NGineHub installiert lassen." \
  "La restauration de tous les réglages audio n’a pas pu être confirmée. Le volume des applications, les périphériques par défaut ou le mode muet du micro peuvent rester modifiés.$\r$\n$\r$\nOui — réessayer après avoir reconnecté les périphériques et ouvert les applications.$\r$\nNon — désinstaller quand même et conserver les fichiers de récupération.$\r$\nAnnuler — garder NGineHub installé."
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
  !insertmacro ${Action} "padngine.exe"
  !insertmacro ${Action} "ngine-chatmix.exe"
  !insertmacro ${Action} "steelngine-engine.exe"
  !insertmacro ${Action} "momentsngine.exe"
  !insertmacro ${Action} "logingine-engine.exe"
  !insertmacro ${Action} "steelngine_effect.dll"
  !insertmacro ${Action} "lifengine_ets2.dll"
  !insertmacro ${Action} "THIRD-PARTY-NOTICES.txt"
  !insertmacro ${Action} "OpenRGB.zip"
  !insertmacro ${Action} "OpenRGB-LICENSE.txt"
  !insertmacro ${Action} "OpenRGB-source.tar.gz"
  !insertmacro ${Action} "PresentMon.exe"
  !insertmacro ${Action} "PresentMon-LICENSE.txt"
  !insertmacro ${Action} "PresentMon-THIRD_PARTY.txt"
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
  !insertmacro ${Action} "pads" "padngine.exe"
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
  !insertmacro WaitForMoments 300
!macroend

!macro Extract FileName
  File "${BIN}\${FileName}"
  IfErrors failed
!macroend

!macro RequireFreeName FileName
  ${If} ${FileExists} "$INSTDIR\${FileName}"
    StrCpy $1 "$INSTDIR\${FileName}"
    SetErrorLevel 2
    Abort "$(NameInUse)"
  ${EndIf}
!macroend

!macro RecordOriginal FileName
  WriteINIStr "$Stage\pending.ini" "added" "${FileName}" "no"
  IfErrors failed
!macroend

!macro Replace FileName
  ${If} ${FileExists} "$INSTDIR\${FileName}"
    Rename "$INSTDIR\${FileName}" "$Stage\old\${FileName}"
    IfErrors rollback
  ${Else}
    WriteINIStr "$Stage\active.ini" "added" "${FileName}" "yes"
    IfErrors rollback
  ${EndIf}
  Rename "$Stage\new\${FileName}" "$INSTDIR\${FileName}"
  IfErrors rollback
!macroend

!macro Restore FileName
  ; Idempotent even if the previous rollback was interrupted.
  ${If} ${FileExists} "$Stage\old\${FileName}"
    Delete "$INSTDIR\${FileName}"
    Rename "$Stage\old\${FileName}" "$INSTDIR\${FileName}"
  ${Else}
    ReadINIStr $7 "$Stage\active.ini" "added" "${FileName}"
    ${If} $7 == "yes"
      Delete "$INSTDIR\${FileName}"
    ${EndIf}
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
  ; Retire the transaction before removing backup files.
  Delete "$Stage\active.ini"
  IfFileExists "$Stage\active.ini" 0 +2
    Abort "$(RestoreError)"
  Delete "$Stage\pending.ini"
  !insertmacro AllFiles CleanFile
  !insertmacro RenamedLaunchers CleanLegacy
  !insertmacro RenamedLogiApps CleanLegacy
  RMDir "$Stage\new"
  RMDir "$Stage\old"
  Delete "$Stage\owned.ini"
  RMDir "$Stage"
FunctionEnd

Function RecoverStage
  StrCpy $Stage "$INSTDIR\.nginehub-setup"
  ${If} ${FileExists} "$Stage\owned.ini"
    ReadINIStr $6 "$Stage\owned.ini" "setup" "version"
    ${If} $6 != "${VERSION}"
      Abort "$(RestoreError)"
    ${EndIf}
    ${If} ${FileExists} "$Stage\active.ini"
      ; Do not restore an interrupted setup over a running clip worker.
      !insertmacro WaitForMoments 300
      !insertmacro ReleaseMoments
      ClearErrors
      ReadINIStr $6 "$Stage\active.ini" "setup" "previous"
      IfErrors interrupted
      !insertmacro AllFiles Restore
      !insertmacro RenamedLaunchers RestoreLegacy
      !insertmacro RenamedLogiApps RestoreLegacy
      IfErrors interrupted
      ${If} $6 != "none"
        WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "$6"
      ${Else}
        DeleteRegKey HKCU "${UNINSTALL}"
      ${EndIf}
    ${EndIf}
    Call CleanStage
  ${EndIf}
  Return
  interrupted:
    SetErrorLevel 3
    Abort "$(RestoreError)"
FunctionEnd

; Only links previously created by this installer inside its Start menu folder.
!macro RemoveIntegrationLinks
  Delete "$SMPROGRAMS\${APP}\RazeNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\NubiNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\DarkNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\GeneNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\AsuNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\CorsNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\LumiNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\WootNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\QmkNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\RocNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\EndoNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\CoolNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\MystNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\AimNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\PadNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\SteelNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\AudioNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\LogiNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\LifeNgine.lnk"
  Delete "$SMPROGRAMS\${APP}\HyperNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\GigaNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\GainNGine.lnk"
  Delete "$SMPROGRAMS\${APP}\GainNgnie.lnk"
!macroend

; Klucze autostartu w Windows nie rozróżniają wielkości liter.
; Zmień pisownię tylko wpisu należącego do tej instalacji.
!macro StartupSpelling Name Command
  ReadRegStr $0 HKCU "${RUN}" "${Name}"
  ${If} $0 == '${Command}'
    ClearErrors
    DeleteRegValue HKCU "${RUN}" "${Name}"
    IfErrors registryFailed
    WriteRegStr HKCU "${RUN}" "${Name}" "$0"
    IfErrors registryFailed
  ${EndIf}
!macroend

Section "NGineHub" SecApp
  SectionIn RO
  Call RecoverStage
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
  IfFileExists "$Stage\*.*" abortInstall
  CreateDirectory "$Stage"
  IfErrors abortInstall
  WriteINIStr "$Stage\owned.ini" "setup" "version" "${VERSION}"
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
  !insertmacro AllFiles RecordOriginal
  StrCpy $6 "$PreviousVersion"
  ${If} $6 == ""
    StrCpy $6 "none"
  ${EndIf}
  WriteINIStr "$Stage\pending.ini" "setup" "previous" "$6"
  IfErrors failed
  Rename "$Stage\pending.ini" "$Stage\active.ini"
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
  !insertmacro ReleaseMoments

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
    ${VersionCompare} "$PreviousVersion" "0.3.9" $0
    ${If} $0 == 2
      !insertmacro StartupSpelling "SteelNGine" '"$INSTDIR\steelngine-engine.exe"'
      !insertmacro StartupSpelling "AudioNGine" '"$INSTDIR\audiongine-engine.exe" --startup'
      !insertmacro StartupSpelling "HyperNGine" '"$INSTDIR\hyperngine.exe" --tray'
    ${EndIf}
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
  ${If} ${Errors}
    MessageBox MB_ICONEXCLAMATION "$(LinkError)" /SD IDOK
  ${ElseIf} $PreviousVersion != ""
    !insertmacro RemoveIntegrationLinks
  ${EndIf}
  Goto done

  registryFailed:
    ${If} $PreviousVersion == ""
      DeleteRegKey HKCU "${UNINSTALL}"
    ${Else}
      WriteRegStr HKCU "${UNINSTALL}" "DisplayVersion" "$PreviousVersion"
    ${EndIf}
  rollback:
    !insertmacro ReleaseMoments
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
  ReadRegStr $0 HKLM "SOFTWARE\SteelNGine\Efekt" "Wyjscie"
  ReadRegStr $1 HKLM "SOFTWARE\SteelNGine\Glos" "Wyjscie"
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

; Separate from StopApps so an ordinary update can always replace the engine.
; No removal happens before the final choice. Silent mode leaves files intact.
Function un.CheckAudioRecovery
  retryAudio:
  ${If} ${FileExists} "$INSTDIR\audiongine-engine.exe"
    ClearErrors
    ExecWait '"$INSTDIR\audiongine-engine.exe" --audio-restore-before-uninstall' $0
    ${IfNot} ${Errors}
    ${AndIf} $0 == 0
      Return
    ${EndIf}
  ${Else}
    IfFileExists "$INSTDIR\glosnosci.json" warnAudio
    IfFileExists "$INSTDIR\audiongine-input.state" warnAudio
    IfFileExists "$INSTDIR\audiongine-output.state" warnAudio
    IfFileExists "$INSTDIR\audiongine-mute.state" warnAudio
    Return
  ${EndIf}
  warnAudio:
  MessageBox MB_YESNOCANCEL|MB_ICONEXCLAMATION|MB_DEFBUTTON3 "$(un.AudioRecovery)" /SD IDCANCEL IDYES retryAudio IDNO continueAudio
  SetErrorLevel 2
  Abort
  continueAudio:
FunctionEnd

Section "Uninstall"
  ${IfNot} ${Silent}
  ${AndIf} ${FileExists} "$PROGRAMFILES64\NGineHub LED\owner"
  ${AndIf} ${FileExists} "$INSTDIR\nginehub.exe"
    MessageBox MB_YESNOCANCEL|MB_ICONQUESTION "$(un.Lightsync)" IDYES disableLED IDNO keepLED
    SetErrorLevel 2
    Abort
    disableLED:
      ClearErrors
      ExecWait '"$INSTDIR\nginehub.exe" --remove-lightsync' $0
      ${If} ${Errors}
      ${OrIf} $0 != 0
        SetErrorLevel 2
        Abort "$(un.LightsyncFailed)"
      ${EndIf}
    keepLED:
  ${EndIf}
  ; --odinstaluj obejmuje zamknięcie oraz przywrócenie ustawień G HUB.
  !insertmacro StopApps "--zakoncz"
  Call un.CheckAudioRecovery
  ${If} ${FileExists} "$INSTDIR\logingine-engine.exe"
    !insertmacro Stop "logingine-engine.exe" "--odinstaluj"
  ${Else}
    !insertmacro Stop "lifengine-engine.exe" "--odinstaluj"
  ${EndIf}
  ${If} ${FileExists} "$INSTDIR\nginehub.exe"
    ExecWait '"$INSTDIR\nginehub.exe" --remove-bundled-lighting' $0
    ; Windows asks before it removes the trusted certificate, so not in silent mode.
    ${IfNot} ${Silent}
      ExecWait '"$INSTDIR\nginehub.exe" --remove-chroma-trust' $0
    ${EndIf}
  ${EndIf}
  ; Without its key the certificate is useless, even if it stays trusted.
  Delete "$LOCALAPPDATA\NGineHub\game-rgb\chromasdk.dpapi"
  Delete "$LOCALAPPDATA\NGineHub\game-rgb\chromasdk.cer"
  Delete "$INSTDIR\audiongine-owner.state"
  Delete "$LOCALAPPDATA\NGineHub\.openrgb.lock"
  ClearErrors
  !insertmacro Payload RemoveFile
  ${If} ${Errors}
    !insertmacro ReleaseMoments
    SetErrorLevel 2
    Abort "$(un.FileError)"
  ${EndIf}
  !insertmacro ReleaseMoments
  !insertmacro RemoveAutostart "SteelNGine" '"$INSTDIR\steelngine-engine.exe"'
  !insertmacro RemoveAutostart "AudioNGine" '"$INSTDIR\audiongine-engine.exe" --startup'
  !insertmacro RemoveAutostart "LogiNGine" '"$INSTDIR\logingine-engine.exe"'
  !insertmacro RemoveAutostart "LifeNgine" '"$INSTDIR\lifengine-engine.exe"'
  !insertmacro RemoveAutostart "HyperNGine" '"$INSTDIR\hyperngine.exe" --tray'
  !insertmacro RemoveAutostart "${APP}" '"$INSTDIR\nginehub.exe" --tray'
  !insertmacro RemoveAutostart "${APP}" '"$INSTDIR\nginehub.exe" --integrations'
  DeleteRegKey HKCU "Software\Classes\AppUserModelId\${APP}"
  !insertmacro RemoveAutostart "RazeNGine" '"$INSTDIR\razengine.exe" --tray'
  Delete "$SMPROGRAMS\${APP}\${APP}.lnk"
  !insertmacro RemoveIntegrationLinks
  RMDir "$SMPROGRAMS\${APP}"
  Delete "$DESKTOP\${APP}.lnk"
  DeleteRegKey HKCU "${UNINSTALL}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
