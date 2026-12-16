; The Windows setup's own steps (brief ALG-10 rules B3, D1 and C10), added to the Tauri installer through
; bundle.windows.nsis.installerHooks in src-tauri/tauri.release.conf.json.
;
; Before installing or uninstalling: refuse while the app runs, so the setup never closes a trading app (Tauri's own
; check, which follows, would offer to end it). Then stop this app's own database if a crash left it running, with
; this copy's pg_ctl and data folder only; it never touches another PostgreSQL. Before installing, also make sure
; Microsoft's Visual C++ runtime that PostgreSQL needs is there: if not, download Microsoft's own installer from
; Microsoft and run it (Windows asks for permission). The data folder is never deleted (rule C10).

!include LogicLib.nsh

; The data folder's name from brand/brand.json ("dataFolder"); build.rs checks that the two agree (decision 0022).
!define APP_DATA_FOLDER "AlgoTrade"
!define APP_VC_RUNTIME_URL "https://aka.ms/vs/17/release/vc_redist.x64.exe"

!macro APP_REFUSE_WHILE_RUNNING
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    ${Do}
      ; A running program's file cannot be opened for writing; opening it changes nothing.
      ClearErrors
      FileOpen $R0 "$INSTDIR\${MAINBINARYNAME}.exe" a
      ${IfNot} ${Errors}
        FileClose $R0
        ${Break}
      ${EndIf}
      ; A silent setup (/S) takes Cancel.
      ${IfNot} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${PRODUCTNAME} is running. Quit ${PRODUCTNAME} from its tray icon first (Quit asks about runs that hold positions), then press Retry." /SD IDCANCEL IDRETRY`
        Abort "${PRODUCTNAME} is running: quit it from its tray icon first, then run this again."
      ${EndIf}
    ${Loop}
  ${EndIf}
!macroend

!macro APP_STOP_OWN_DATABASE
  ${If} ${FileExists} "$INSTDIR\postgresql\bin\pg_ctl.exe"
  ${AndIf} ${FileExists} "$APPDATA\${APP_DATA_FOLDER}\database\postmaster.pid"
    DetailPrint "Stopping ${PRODUCTNAME}'s own database, left running"
    nsExec::ExecToLog '"$INSTDIR\postgresql\bin\pg_ctl.exe" stop -w -t 60 -m fast -D "$APPDATA\${APP_DATA_FOLDER}\database"'
    Pop $R0
  ${EndIf}
!macroend

!macro APP_READ_VC_RUNTIME
  ClearErrors
  ReadRegDWORD $R0 HKLM "SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64" "Installed"
!macroend

!macro APP_VC_RUNTIME
  SetRegView 64
  !insertmacro APP_READ_VC_RUNTIME
  ${If} $R0 <> 1
    SetRegView 32
    !insertmacro APP_READ_VC_RUNTIME
  ${EndIf}
  SetRegView default
  ${If} $R0 <> 1
    DetailPrint "Downloading Microsoft's Visual C++ runtime, which PostgreSQL needs"
    NSISdl::download "${APP_VC_RUNTIME_URL}" "$TEMP\vc_redist.x64.exe"
    Pop $R1
    ${If} $R1 == "success"
      ExecWait '"$TEMP\vc_redist.x64.exe" /install /passive /norestart' $R2
      DetailPrint "Microsoft's Visual C++ runtime installer ended with code $R2"
      Delete "$TEMP\vc_redist.x64.exe"
    ${Else}
      MessageBox MB_OK|MB_ICONEXCLAMATION "Microsoft's Visual C++ runtime, which PostgreSQL needs, could not be downloaded ($R1). Install it from ${APP_VC_RUNTIME_URL}, then start ${PRODUCTNAME}." /SD IDOK
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro APP_REFUSE_WHILE_RUNNING
  !insertmacro APP_STOP_OWN_DATABASE
  !insertmacro APP_VC_RUNTIME
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro APP_REFUSE_WHILE_RUNNING
  !insertmacro APP_STOP_OWN_DATABASE
!macroend
