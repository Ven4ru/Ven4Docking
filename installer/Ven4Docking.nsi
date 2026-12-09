; Ven4Docking — установщик (NSIS 3, Unicode).
; Ставится на пользователя без прав администратора в %LOCALAPPDATA%\Programs\Ven4Docking.
; Права администратора просит только отдельный шаг — правило брандмауэра «Ven4Docking»
; (TCP 8765 + UDP 8766, только локальная подсеть). Отказ — установка всё равно успешна.
;
; Сборка: build.ps1 (локально) или .github/workflows/build.yml:
;   makensis /DVERSION=1.0.0 /DSTAGE=<папка с файлами> /DOUTFILE=<путь к Setup.exe> installer\Ven4Docking.nsi
; Обновление из редактора: Setup.exe /S /RELAUNCH=1 — без вопросов, потом снова запускаются агент и редактор.
; STAGE: ven4docking-agent.exe, Ven4Docking.exe + файлы редактора, panel\, apk\ven4docking.apk + latest.json.
; Модуль «Камера» установщик не ставит — его ставит редактор в modules\camera\; при удалении Ven4Docking
; модуль уходит вместе с папкой, а регистрацию виртуальной камеры снимает агент с правами администратора.
; Модуль «Монитор» (1.4) — так же: modules\monitor\ ставит редактор, драйвер снимает «--monitor remove».

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma

!ifndef VERSION
  !define VERSION "1.0.0"
!endif
!ifndef STAGE
  !define STAGE "..\dist\stage"
!endif
!ifndef OUTFILE
  !define OUTFILE "..\dist\Ven4Docking-Setup-${VERSION}.exe"
!endif

!define APP "Ven4Docking"
!define AGENT_EXE "ven4docking-agent.exe"
!define EDITOR_EXE "Ven4Docking.exe"
!define FW_RULE "Ven4Docking"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Ven4Docking"
!define ICON "..\assets\icon\ven4docking.ico"

Name "${APP}"
Caption "${APP} ${VERSION} — установка"
UninstallCaption "${APP} — удаление"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
RequestExecutionLevel user
BrandingText "${APP} ${VERSION} · Ven4verse"
ShowInstDetails show
ShowUninstDetails show

VIProductVersion "${VERSION}.0"
VIFileVersion "${VERSION}.0"
VIAddVersionKey /LANG=1049 "ProductName" "${APP}"
VIAddVersionKey /LANG=1049 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=1049 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=1049 "FileDescription" "Установщик ${APP}"
VIAddVersionKey /LANG=1049 "CompanyName" "Ven4ru"
VIAddVersionKey /LANG=1049 "LegalCopyright" "MIT, Ven4ru"

!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING

!define MUI_WELCOMEPAGE_TITLE "Ven4Docking ${VERSION}"
!define MUI_WELCOMEPAGE_TEXT "Ven4Docking превращает старый Android-телефон в тач-панель вашего ПК: часы, погода, нагрузка, серверы, лимиты нейросетей, запуск приложений.$\r$\n$\r$\nПрограмма ставится только для вас, права администратора не нужны. Их попросят один раз — для правила брандмауэра, чтобы телефон в домашней сети достучался до ПК.$\r$\n$\r$\nНажмите «Далее»."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_LICENSE "..\LICENSE"
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "Ven4Docking установлен"
!define MUI_FINISHPAGE_TEXT "Агент будет запускаться при входе в Windows (значок в трее).$\r$\n$\r$\nВ редакторе откройте «Телефоны» → «Подключить телефон». По кабелю надёжнее."
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Запустить агент и редактор"
!define MUI_FINISHPAGE_RUN_FUNCTION LaunchApp
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_CONFIRM
!define MUI_COMPONENTSPAGE_TEXT_TOP "Программа будет удалена. Настройки, раскладки экранов и привязки телефонов хранятся отдельно и по умолчанию остаются — отметьте пункт ниже, чтобы удалить и их."
!define MUI_COMPONENTSPAGE_TEXT_COMPLIST "Что ещё удалить:"
!insertmacro MUI_UNPAGE_COMPONENTS
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "Russian"

; ---------------------------------------------------------------------------
; Общие функции установщика и деинсталлятора

; Закрыть запущенные агент и редактор (только процессы этого пользователя).
!macro CLOSE_RUNNING UN
Function ${UN}CloseRunning
  DetailPrint "Закрываю запущенный Ven4Docking…"
  nsExec::Exec '"$SYSDIR\taskkill.exe" /IM "${EDITOR_EXE}"'
  Pop $0
  nsExec::Exec '"$SYSDIR\taskkill.exe" /F /IM "${AGENT_EXE}"'
  Pop $0
  Sleep 1500
  nsExec::Exec '"$SYSDIR\taskkill.exe" /F /IM "${EDITOR_EXE}"'
  Pop $0
FunctionEnd
!macroend
!insertmacro CLOSE_RUNNING ""
!insertmacro CLOSE_RUNNING "un."

; Сервер adb, который запустил агент (модуль «Монитор»), живёт дольше агента и держит файлы platform-tools —
; папка кэша не удаляется. Закрываем только наш adb.exe (по полному пути): «adb kill-server» погасил бы и чужой
; сервер на 127.0.0.1:5037 (Android Studio и т. п.). Путь — через переменную окружения (в нём может быть апостроф).
Function un.CloseAdb
  System::Call 'kernel32::SetEnvironmentVariable(t "V4D_ADB", t "$LOCALAPPDATA\${APP}\platform-tools\adb.exe")i'
  nsExec::Exec `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$$p=$$env:V4D_ADB; Get-Process adb -ErrorAction SilentlyContinue | Where-Object { $$_.Path -and $$_.Path -ieq $$p } | Stop-Process -Force -ErrorAction SilentlyContinue; exit 0"`
  Pop $0
  Sleep 500
FunctionEnd

; Правила брандмауэра привязаны к программе агента (program=...), а не только к портам: без правила
; на саму программу Windows при первом запуске агента показывает окно «Разрешить доступ?» и до ответа
; (или при «Отмена») создаёт свои запрещающие правила для ven4docking-agent.exe — запрет сильнее
; разрешения по порту, и телефон не достучится. Путь к агенту передаётся через переменную окружения
; V4D_AGENT (в пути может быть апостроф). Правила читаются через COM HNetCfg.FwPolicy2 — без прав
; администратора (Get-NetFirewallRule без них отвечает «Отказано в доступе»).
; Меняет правила сам агент: «ven4docking-agent.exe --firewall add|remove» с запросом прав — так окно UAC
; называет программу «Ven4Docking agent», а не «Обработчик команд Windows».
!macro AGENT_ENV UN
Function ${UN}SetAgentEnv
  System::Call 'kernel32::SetEnvironmentVariable(t "V4D_AGENT", t "$INSTDIR\${AGENT_EXE}")i'
FunctionEnd
!macroend
!insertmacro AGENT_ENV ""
!insertmacro AGENT_ENV "un."

; $0 = 1, если есть разрешающие правила «Ven4Docking» для программы агента (TCP и UDP)
; и нет запрещающих правил для неё (их создаёт Windows после окна «Разрешить доступ?»).
Function FirewallRuleOk
  Call SetAgentEnv
  nsExec::Exec `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$$p=$$env:V4D_AGENT; $$m=@((New-Object -ComObject HNetCfg.FwPolicy2).Rules | Where-Object { $$_.ApplicationName -and $$_.ApplicationName -ieq $$p }); if (@($$m | Where-Object { $$_.Name -eq '${FW_RULE}' -and $$_.Action -eq 1 -and $$_.Direction -eq 1 -and $$_.Enabled }).Count -ge 2 -and @($$m | Where-Object { $$_.Action -eq 0 }).Count -eq 0) { exit 0 }; exit 1"`
  Pop $0
  ${If} $0 == 0
    StrCpy $0 1
  ${Else}
    StrCpy $0 0
  ${EndIf}
FunctionEnd

; $0 = 1, если есть хоть одно правило «Ven4Docking» или любое правило для программы агента.
; Если проверка не удалась, считаем, что правила есть (лучше лишний запрос прав, чем забытое правило).
Function un.FirewallAnyRule
  Call un.SetAgentEnv
  nsExec::Exec `"$SYSDIR\WindowsPowerShell\v1.0\powershell.exe" -NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$$p=$$env:V4D_AGENT; if (@((New-Object -ComObject HNetCfg.FwPolicy2).Rules | Where-Object { $$_.Name -eq '${FW_RULE}' -or ($$_.ApplicationName -and $$_.ApplicationName -ieq $$p) }).Count -eq 0) { exit 0 }; exit 1"`
  Pop $0
  ${If} $0 == 0
    StrCpy $0 0
  ${Else}
    StrCpy $0 1
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------------------
; Установка

Section "Ven4Docking" SecMain
  SectionIn RO
  Call CloseRunning

  SetOutPath "$INSTDIR"
  File /r "${STAGE}\*.*"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  ; автозапуск агента (то же значение, что ставит редактор: «Настройки» → «Автозапуск»)
  WriteRegStr HKCU "${RUN_KEY}" "${APP}" '"$INSTDIR\${AGENT_EXE}"'

  ; меню «Пуск» (на пользователя)
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EDITOR_EXE}" "" "$INSTDIR\${EDITOR_EXE}" 0 SW_SHOWNORMAL "" "Ven4Docking — редактор панели телефона"

  ; «Приложения и возможности»
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Ven4ru"
  WriteRegStr HKCU "${UNINST_KEY}" "URLInfoAbout" "https://ven4tools.ru"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" '"$INSTDIR\${EDITOR_EXE}",0'
  WriteRegStr HKCU "${UNINST_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" "$0"
SectionEnd

; Отдельный шаг с правами администратора: только правило брандмауэра.
Section "-Firewall" SecFirewall
  Call FirewallRuleOk
  ${If} $0 == 1
    DetailPrint "Правило брандмауэра «${FW_RULE}» уже есть."
    Return
  ${EndIf}

  DetailPrint "Запрашиваю права администратора для правила брандмауэра «${FW_RULE}»…"
  ClearErrors
  ; агент удаляет старые правила по имени и все правила для своей программы (в т. ч. запреты,
  ; созданные Windows) и добавляет два разрешающих: TCP 8765 и UDP 8766, локальная подсеть
  ExecShellWait "runas" "$INSTDIR\${AGENT_EXE}" "--firewall add" SW_HIDE

  Call FirewallRuleOk
  ${If} $0 == 1
    DetailPrint "Правило брандмауэра «${FW_RULE}» добавлено: TCP 8765, UDP 8766, локальная подсеть."
  ${Else}
    DetailPrint "Правило брандмауэра не добавлено (нет прав администратора)."
    MessageBox MB_OK|MB_ICONEXCLAMATION "Правило брандмауэра не добавлено — права администратора не получены.$\r$\n$\r$\nVen4Docking установлен и работает, но телефон в домашней сети, скорее всего, не достучится до ПК (брандмауэр Windows закроет порты 8765 и 8766).$\r$\n$\r$\nЧтобы добавить правило позже, запустите установщик ещё раз и согласитесь на запрос прав." /SD IDOK
  ${EndIf}
SectionEnd

Function LaunchApp
  Exec '"$INSTDIR\${AGENT_EXE}"'
  Exec '"$INSTDIR\${EDITOR_EXE}"'
FunctionEnd

; Тихая установка (/S) — это обновление из редактора: агент, закрытый перед заменой файлов,
; запускается снова; с /RELAUNCH=1 открывается и редактор (его закрыли ради обновления).
Function .onInstSuccess
  ${IfNot} ${Silent}
    Return
  ${EndIf}
  Exec '"$INSTDIR\${AGENT_EXE}"'
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/RELAUNCH=" $1
  ${IfNot} ${Errors}
  ${AndIf} $1 == "1"
    Exec '"$INSTDIR\${EDITOR_EXE}"'
  ${EndIf}
FunctionEnd

; ---------------------------------------------------------------------------
; Удаление

Function un.onInit
  ; рекурсивное удаление — только своей папки
  ${IfNot} ${FileExists} "$INSTDIR\${AGENT_EXE}"
  ${OrIfNot} ${FileExists} "$INSTDIR\uninstall.exe"
    MessageBox MB_OK|MB_ICONSTOP "Не похоже на папку Ven4Docking: $INSTDIR" /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

Section "-un.Main"
  Call un.CloseRunning

  ; автозапуск — только если он наш
  ReadRegStr $0 HKCU "${RUN_KEY}" "${APP}"
  ${If} $0 == '"$INSTDIR\${AGENT_EXE}"'
  ${OrIf} $0 == "$INSTDIR\${AGENT_EXE}"
    DeleteRegValue HKCU "${RUN_KEY}" "${APP}"
  ${EndIf}

  Delete "$SMPROGRAMS\${APP}.lnk"

  ; правило брандмауэра — с правами администратора; до удаления папки: правила снимает сам агент
  Call un.FirewallAnyRule
  ${If} $0 == 1
    DetailPrint "Удаляю правило брандмауэра «${FW_RULE}» (нужны права администратора)…"
    ExecShellWait "runas" "$INSTDIR\${AGENT_EXE}" "--firewall remove" SW_HIDE
    Call un.FirewallAnyRule
    ${If} $0 == 1
      MessageBox MB_OK|MB_ICONEXCLAMATION "Правило брандмауэра «${FW_RULE}» не удалено — права администратора не получены.$\r$\nЕго можно удалить вручную: «Брандмауэр Защитника Windows» → «Дополнительные параметры» → «Правила для входящих подключений»." /SD IDOK
    ${EndIf}
  ${EndIf}

  ; модуль «Камера»: DLL в %ProgramData%\Ven4Docking\vcam и CLSID в HKLM снимает сам агент с правами
  ; администратора («--camera remove», как правило брандмауэра) — до удаления папки. На Windows 10 регистрации нет.
  ReadEnvStr $1 "PROGRAMDATA"
  ReadRegStr $2 HKLM "SOFTWARE\Microsoft\Windows NT\CurrentVersion" "CurrentBuildNumber"
  StrCpy $0 0
  ${If} ${FileExists} "$1\Ven4Docking\vcam\*.*"
    StrCpy $0 1
  ${ElseIf} ${FileExists} "$INSTDIR\modules\camera\module.json"
  ${AndIf} $2 >= 22000
    StrCpy $0 1
  ${EndIf}
  ${If} $0 == 1
    DetailPrint "Удаляю камеру «Ven4Docking» (нужны права администратора)…"
    ExecShellWait "runas" "$INSTDIR\${AGENT_EXE}" "--camera remove" SW_HIDE
    ${If} ${FileExists} "$1\Ven4Docking\vcam\*.*"
      MessageBox MB_OK|MB_ICONEXCLAMATION "Камера «Ven4Docking» не удалена — права администратора не получены.$\r$\nОна перестанет работать без Ven4Docking; чтобы убрать её полностью, установите Ven4Docking и удалите модуль в редакторе («Модули» → «Камера» → «Удалить»)." /SD IDOK
    ${EndIf}
  ${EndIf}

  ; модуль «Монитор»: драйвер виртуального монитора, его копию в %ProgramData%\Ven4Docking\vdd, сертификат издателя,
  ; запись реестра и правило брандмауэра для adb снимает сам агент с правами администратора («--monitor remove») —
  ; до удаления папки.
  ${If} ${FileExists} "$1\Ven4Docking\vdd\*.*"
  ${OrIf} ${FileExists} "$INSTDIR\modules\monitor\module.json"
    DetailPrint "Удаляю драйвер монитора «Ven4Docking» (нужны права администратора)…"
    ExecShellWait "runas" "$INSTDIR\${AGENT_EXE}" "--monitor remove" SW_HIDE
    ; с правами агент сразу снимает VDDPATH (он указывает на нашу папку); занятые файлы папки могут дожидаться
    ; перезагрузки, поэтому сама папка — не признак отказа в правах. Реестр 64-битный: агент пишет туда.
    SetRegView 64
    ReadRegStr $3 HKLM "SOFTWARE\MikeTheTech\VirtualDisplayDriver" "VDDPATH"
    SetRegView default
    ${If} $3 == "$1\Ven4Docking\vdd"
      MessageBox MB_OK|MB_ICONEXCLAMATION "Драйвер монитора «Ven4Docking» не удалён — права администратора не получены.$\r$\nЧтобы убрать его полностью, установите Ven4Docking и удалите модуль в редакторе («Модули» → «Монитор» → «Удалить»)." /SD IDOK
    ${EndIf}
  ${EndIf}

  ; программа и её кэш (platform-tools, данные WebView2); настройки — отдельным пунктом
  Call un.CloseAdb
  RMDir /r "$INSTDIR"
  RMDir /r "$LOCALAPPDATA\${APP}"
  DeleteRegKey HKCU "${UNINST_KEY}"
SectionEnd

Section /o "un.Удалить настройки (раскладки, телефоны, серверы — папка %APPDATA%\Ven4Docking)" UnSecSettings
  RMDir /r "$APPDATA\${APP}"
SectionEnd
