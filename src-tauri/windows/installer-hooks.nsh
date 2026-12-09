; FrameCulprit additions to Tauri's NSIS installer (bundle > windows > nsis > installerHooks).
; The installer is per-user and needs no admin. The one optional elevated step is PawnIO, offered once.

!define PAWNIO_KEY "SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO"
!define PAWNIO_WINGET "winget install --id namazso.PawnIO --exact --silent --accept-package-agreements --accept-source-agreements"

; Until 1.1.0 the app was called Hitchwise. Tauri's installer keeps its registry keys, install folder and shortcuts
; under the product name, so to it FrameCulprit is a different program and an installed Hitchwise would stay next
; to it. These hooks replace it: its own uninstaller removes its files, then its shortcuts go and FrameCulprit's
; take their place. Settings and history are untouched: they live under the identifier, which didn't change.
!define FORMER_NAME "Hitchwise"
!define FORMER_DIR_KEY "Software\${FORMER_NAME}\${FORMER_NAME}"
Var FormerReplaced
Var FormerDesktopShortcut

!macro NSIS_HOOK_PREINSTALL
  StrCpy $FormerReplaced 0
  StrCpy $FormerDesktopShortcut 0
  ; Where Hitchwise was installed. It was only ever a per-user install.
  ReadRegStr $R7 HKCU "${FORMER_DIR_KEY}" ""
  ${If} $R7 != ""
  ${AndIf} ${FileExists} "$R7\uninstall.exe"
    StrCpy $FormerReplaced 1
    DetailPrint "Replacing ${FORMER_NAME} with ${PRODUCTNAME}..."
    ; /UPDATE keeps the settings and history, whatever else is passed. /S also closes a copy that is running.
    ; _?= makes the uninstaller run in place, so this waits for it; it can't delete itself then, so that's done here.
    ExecWait '"$R7\uninstall.exe" /S /UPDATE _?=$R7'
    Delete "$R7\uninstall.exe"
    ; The sensor helper and PresentMon stop by themselves once the app is gone, a moment later. Until then their
    ; files are locked and the uninstaller couldn't delete them: try again for up to 10 seconds.
    StrCpy $R8 0
    former_leftovers:
      Delete "$R7\hitchwise-sensors.exe"
      Delete "$R7\presentmon.exe"
      Delete "$R7\hitchwise.exe"
      ${If} $R8 < 40
        ${If} ${FileExists} "$R7\hitchwise-sensors.exe"
        ${OrIf} ${FileExists} "$R7\presentmon.exe"
        ${OrIf} ${FileExists} "$R7\hitchwise.exe"
          IntOp $R8 $R8 + 1
          Sleep 250
          Goto former_leftovers
        ${EndIf}
      ${EndIf}
    Delete "$R7\THIRD-PARTY-LICENSES.txt"
    ; Only if it's empty now: anything else in there isn't the installer's to remove.
    RMDir "$R7"
    DeleteRegKey HKCU "${FORMER_DIR_KEY}"
    DeleteRegKey /ifempty HKCU "Software\${FORMER_NAME}"
    DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${FORMER_NAME}"

    ; An update leaves shortcuts alone, so the old ones are removed here. They pointed at a file that is gone.
    ${If} ${FileExists} "$DESKTOP\${FORMER_NAME}.lnk"
      StrCpy $FormerDesktopShortcut 1
      !insertmacro UnpinShortcut "$DESKTOP\${FORMER_NAME}.lnk"
      Delete "$DESKTOP\${FORMER_NAME}.lnk"
    ${EndIf}
    ${If} ${FileExists} "$SMPROGRAMS\${FORMER_NAME}\${FORMER_NAME}.lnk"
      !insertmacro UnpinShortcut "$SMPROGRAMS\${FORMER_NAME}\${FORMER_NAME}.lnk"
      Delete "$SMPROGRAMS\${FORMER_NAME}\${FORMER_NAME}.lnk"
      RMDir "$SMPROGRAMS\${FORMER_NAME}"
    ${EndIf}
    ${If} ${FileExists} "$SMPROGRAMS\${FORMER_NAME}.lnk"
      !insertmacro UnpinShortcut "$SMPROGRAMS\${FORMER_NAME}.lnk"
      Delete "$SMPROGRAMS\${FORMER_NAME}.lnk"
    ${EndIf}
    ; The start-up entry stays: FrameCulprit takes it over at its first start, with its Task Manager state.
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; FrameCulprit arriving as an update to Hitchwise: Tauri's installer makes no shortcuts during an update, and the
  ; old ones were just removed. Let it make them as it would for a first install.
  ${If} $FormerReplaced = 1
  ${AndIf} $UpdateMode = 1
    StrCpy $UpdateMode 0
    Call CreateOrUpdateStartMenuShortcut
    ${If} $FormerDesktopShortcut = 1
      Call CreateOrUpdateDesktopShortcut
    ${EndIf}
    StrCpy $UpdateMode 1
  ${EndIf}

  ; Offer PawnIO (CPU temperature and power) on a first, interactive install when it isn't there yet.
  ; Updates and silent or passive installs never ask; /SD IDNO answers "No" for silent ones.
  ${If} $UpdateMode <> 1
  ${AndIf} $PassiveMode <> 1
    SetRegView 64
    ReadRegStr $0 HKLM "${PAWNIO_KEY}" "DisplayVersion"
    SetRegView 32
    ${If} $0 == ""
      MessageBox MB_YESNO|MB_ICONQUESTION "Install the PawnIO driver too? (optional)$\r$\n$\r$\nFrameCulprit needs it to read CPU temperature and power. PawnIO is a signed, open-source driver that LibreHardwareMonitor uses instead of the old WinRing0 driver.$\r$\n$\r$\nWindows will ask for admin rights. Everything else in FrameCulprit works without it, and you can install it later with:$\r$\n${PAWNIO_WINGET}" /SD IDNO IDNO pawnio_done
        DetailPrint "Installing PawnIO with winget..."
        nsExec::ExecToLog '${PAWNIO_WINGET}'
        Pop $1
        ${If} $1 != 0
          MessageBox MB_OK|MB_ICONINFORMATION "PawnIO wasn't installed ($1). FrameCulprit works without it; CPU temperature and power will show as unavailable.$\r$\n$\r$\nTo try again later, run this in a terminal:$\r$\n${PAWNIO_WINGET}" /SD IDOK
        ${EndIf}
      pawnio_done:
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  ; Tauri's uninstaller removes the Run value; also remove what Task Manager's Startup tab stored for it.
  ${If} $UpdateMode <> 1
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" "${PRODUCTNAME}"
  ${EndIf}
!macroend
