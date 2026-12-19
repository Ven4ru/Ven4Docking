<p align="center"><img src="assets/icon/ven4docking-256.png" width="160" alt="Ven4Docking — Венчик с телефоном"></p>

<h1 align="center">Ven4Docking</h1>

<p align="center">Старый Android-телефон → настенная тач-панель вашего ПК.<br>
<a href="#english">English below</a></p>

---

## Что это

Ven4Docking превращает старый телефон на Android в постоянно включённую панель рядом с компьютером:
часы и погода, загрузка процессора и видеокарты, память, диски, сеть, что сейчас играет, состояние ваших серверов,
лимиты нейросетей, кнопки запуска приложений и медиакнопки, тревоги, звонки, календарь и талисман Венчик. Экраны листаются свайпом,
ночью панель приглушается.

<p align="center"><img src="docs/screenshots/panel-main.png" width="800" alt="Главный экран панели: часы и погода, процессор, видеокарта, память, сеть, диски, нейросети, медиа и приложения"></p>
<p align="center"><img src="docs/screenshots/panel-servers.png" width="800" alt="Экран серверов: пинг, процессор, память и диск каждого сервера"></p>
<p align="center"><img src="docs/screenshots/panel-day.png" width="800" alt="Экран «Рабочий день»: календарь, звонок, Венчик, помодоро, сборки GitHub и QR-ссылка"></p>
<p align="center"><img src="docs/screenshots/panel-themes.png" width="800" alt="Темы панели «Неон», «Терминал», «Бумага» и заставка"></p>
<p align="center"><img src="docs/screenshots/editor.png" width="800" alt="Редактор: экраны и блоки на сетке с живым предпросмотром"></p>

Состоит из трёх частей:

- **Агент** (`ven4docking-agent.exe`) — работает в фоне со значком в трее, собирает данные и раздаёт панель телефону. Почти не нагружает ПК: опрашивает только то, что есть на экранах телефона.
- **Редактор** (`Ven4Docking.exe`) — настройка экранов, блоков, приложений, серверов и мастер подключения телефона. Нужен редко, закрывается полностью.
- **Лаунчер** на телефоне (`ru.ven4tools.docking`) — показывает панель на весь экран; обновляется с ПК кнопкой в редакторе (раздел «Телефоны»).

## Требования

- Windows 10 или 11 (64 бит).
- Телефон на Android 7.0 или новее.
- ПК и телефон в одной домашней сети: телефон по Wi-Fi, ПК — по Wi-Fi или кабелем к тому же роутеру.
- Для мастера настройки — USB-кабель (рекомендуется) или Wi-Fi-отладка (Android 11+).

Если панель пустая или текст пропадает, пять раз коснитесь левого верхнего угла и выберите «Включить программную отрисовку». Настройка сохраняется на телефоне. Она может увеличить нагрузку на процессор. Чтобы отменить её, выберите «Вернуть аппаратную отрисовку» в том же меню.

## Установка

1. Скачайте `Ven4Docking-Setup-X.Y.Z.exe` со страницы [Releases](https://github.com/Ven4ru/Ven4Docking/releases) и запустите.
2. Программа ставится только для вашей учётной записи в `%LOCALAPPDATA%\Programs\Ven4Docking`, права администратора не нужны.
3. Один раз Windows спросит права администратора — для правила брандмауэра «Ven4Docking» (входящие TCP 8765 и UDP 8766, только из локальной подсети). Если отказать, программа установится и будет работать, но телефон не сможет достучаться до ПК; правило можно добавить позже, запустив установщик ещё раз.
4. Агент добавляется в автозапуск (его можно выключить в редакторе: «Настройки»), редактор — в меню «Пуск».

Удаление — через «Параметры» → «Приложения». Настройки (`%APPDATA%\Ven4Docking`) остаются, если не отметить «Удалить настройки».

## Первый запуск

1. Откройте редактор → «Телефоны» → «Подключить телефон». Запустится мастер.
2. **По кабелю надёжнее.** Через USB ПК всегда может обновить лаунчер и вернуть настройки телефона. Wi-Fi-отладка выключается после перезагрузки телефона или смены сети. Без отладки всё, что делает мастер, придётся настроить на телефоне вручную.
3. Мастер подскажет, как включить отладку именно на вашей марке телефона, скачает Android platform-tools (`adb`) с `dl.google.com` — только с вашего согласия, — установит лаунчер, настроит экран и фон и привяжет телефон к ПК.
4. Без кабеля: установите лаунчер, на телефоне выберите найденный ПК (или введите адрес) — на экране появится код из 4 цифр; подтвердите его в редакторе в «Телефонах».

## Экраны, блоки и приложения

- **Экраны** — у каждого телефона до 10 экранов, сетка 8×4. Перетащите блок из палитры, двигайте и растягивайте его, справа — настройки блока. «Сохранить» — и панель на телефоне перестроится без перезагрузки. Блоки не могут пересекаться — редактор подсветит ошибку.
- **Блоки:** часы, погода, процессор, видеокарта, память, диски, сеть, нейросети, приложения, медиа, серверы, телефон (заряд и температура), питание, кнопки, микшер, OBS, уведомления, состояние, перезагрузка, тревоги, звонок, Венчик, таймер, гость, календарь, GitHub, YouTube, игра, ссылка (QR). Любой блок можно поставить несколько раз или не ставить совсем.
- **Приложения** — добавляются из меню «Пуск», как exe-файл, ссылка или команда с параметрами; значки извлекаются сами, порядок меняется перетаскиванием. Телефон может запускать только то, что есть в этом списке.
- **Кнопки** — сочетания клавиш, заготовленный текст, цепочки шагов (клавиши, текст, паузы, запуск приложения), выключение микрофона и переключение вывода звука (наушники ↔ колонки). Есть готовый шаблон для Discord. Нажатия не доходят до окон, запущенных от имени администратора, и часть игр с античитом их не принимает.
- **Питание** — блокировка, сон, перезагрузка и выключение; кнопку нужно удерживать 2 секунды, у перезагрузки и выключения есть 10 секунд на отмену. Если ПК выключен, на телефоне есть кнопка «Включить ПК» (Wake-on-LAN: надёжнее по кабелю, включение по сети должно быть разрешено в BIOS/UEFI).
- **Экраны программ** — экран можно привязать к программе (например, `obs64.exe`): пока она запущена, на панели появляется плашка «открыть». Для OBS есть свой блок: стрим и запись, сцены, звук источников, потерянные кадры (через встроенный в OBS 28+ WebSocket; пароль хранится зашифрованным средствами Windows).
- **Уведомления** — уведомления Windows на панели только от выбранных приложений; для каждого — счётчик, заголовок или текст целиком, общий режим «на стене только счётчики».
- **Серверы** — по SSH с вашим ключом из `%USERPROFILE%\.ssh` и проверкой `known_hosts`; «Проверить подключение» объясняет ошибку понятными словами.
- **Тревоги** — сервер не отвечает, перегрев, заканчивается место, проблема в файле состояния: полоса поверх экрана, вспышка и (по желанию) звук, кнопка «Понял». Пороги, задержка и тихие часы — в разделе «Тревоги».
- **Автоматика** — «когда → показать экран»: запущена программа или игра, идёт звонок, есть тревога, настало время. Ничего, кроме переключения экрана, автоматика не делает.
- **Звонок** — какая программа занимает микрофон и сколько, выключатель микрофона и выбор вывода звука. Сам звук и окна программ не читаются.
- **Файлы состояния** — любая программа может положить файл в `%APPDATA%\Ven4Docking\status.d` и появиться на панели: [описание](docs/status-d.md).
- **Календарь** — по вашей ссылке ICS (https); ссылка хранится зашифрованной средствами Windows, есть режим «только занятость». **GitHub** — сборки и выпуски публичных хранилищ без входа. **YouTube** — последний ролик канала по RSS.
- **Гость** — одно касание прячет личные блоки, вернуть — удержание 2 секунды. **Заставка** — большие часы, погода и Венчик. **Темы панели** — тёмная, бирюзовая, зелёная, светлая, «Терминал», «Неон», «Бумага», акцент по обложке трека.
- **Галерея и обмен** — готовые раскладки, экспорт и импорт файлом `.v4dock`. Пароли, ключи, серверы и ссылки в файл не попадают; при импорте видно, что именно будет запускаться, и без вашего согласия не добавится ни одна программа или кнопка.
- **Настройки** — тема (как у Ven4Tools), язык (русский/английский), город для погоды, автозапуск агента, порт, OBS, включение по сети.
- **Обновления** — агент раз в сутки проверяет выпуски на GitHub и сообщает о новой версии; редактор ставит её по кнопке (с проверкой контрольной суммы). Новый лаунчер на телефон ставит редактор — кнопка «Обновить лаунчер» в разделе «Телефоны», по кабелю или через отладку по Wi-Fi; сам лаунчер ничего не скачивает и не устанавливает.

## Камера телефона как веб-камера (модуль, 1.3)

Необязательный модуль «Камера»: камера телефона на стене становится камерой «Ven4Docking» в Zoom, Teams, Discord, Telegram и браузере. Только видео (720p 30 кадров/с или 480p 15), без звука и без записи.

- **Ставится из редактора**: «Модули» → «Камера» → «Установить» — на ПК (Windows 11 один раз попросит права администратора, чтобы зарегистрировать камеру) и на телефон по adb. Своих ярлыков и значка в списке приложений у модуля нет; удаляется там же. Без модуля Ven4Docking работает как раньше, а у лаунчера нет разрешения на камеру.
- **Включается только человеком**: «Включить» в редакторе — и «Да» на телефоне, или удержание кнопки блока «Камера» на панели. Пока камера работает, на панели красная рамка и полоса «Идёт съёмка», на телефоне — уведомление. Камера сама выключается, если программа на ПК минуту не берёт кадры, пропала связь, погас экран, телефон перегрелся или прошло 4 часа.
- **Сеть**: в частной сети камера работает сразу. Если Windows отметила сеть как общедоступную, редактор один раз спросит «Это ваша сеть?» и запомнит её по роутеру — другая сеть с тем же именем останется закрытой.
- **Windows 10**: виртуальной камеры нет — редактор покажет, как взять поток в OBS по локальному адресу.
- Видео декодирует видеокарта ПК (без неё — процессор). Кадры не пишутся ни на диск, ни в журнал и уходят только на этот ПК.

## Телефон по USB как второй монитор (модуль, 1.4)

Необязательный модуль «Монитор»: телефон, подключённый к ПК кабелем, по кнопке «Стать монитором» на панели становится вторым экраном Windows с сенсорным вводом — на него можно вынести любое окно, касания приходят в Windows как настоящий мультитач. Обратно — кнопка «← Панель» на телефоне или просто выдернуть кабель.

- **Ставится из редактора**: «Модули» → «Монитор» → «Установить». Модуль ставит драйвер виртуального монитора ([Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver), лицензия MIT, подписан SignPath Foundation) — Windows один раз попросит права администратора; удаляется там же, тоже с одним запросом прав. На телефон ничего ставить не нужно: экран монитора входит в лаунчер.
- **Только по USB и только Windows 11.** Кнопка на панели появляется, когда телефон подключён кабелем, на нём включена отладка по USB и он разрешил её этому ПК. Лишнего экрана в Windows нет, пока режим выключен: включили — экран появился, выключили или выдернули кабель — исчез, окна Windows сама переносит на основной монитор. Только альбомная ориентация, один телефон-монитор на ПК.
- **В редакторе, «Телефоны»**: «USB-монитор разрешён» (по умолчанию да) — снятый флажок убирает кнопку с панели этого телефона; состояние (кабель, отладка, включён: кадры в секунду, кодер, задержка), «Выключить» и «Отладочная строка на телефоне».
- **Ограничения**: касания не доходят до окон, запущенных от имени администратора (так устроена Windows); защищённое видео (DRM) на мониторе-телефоне будет чёрным; пока Windows заблокирован, картинки нет — телефон показывает «ПК заблокирован». Без аппаратного кодера H.264 ПК сжимает картинку процессором (30 кадров/с). Движение одной мыши по монитору-телефону картинку не обновляет — курсор сдвинется вместе со следующим изменением на экране (монитор рассчитан на касания; исправим в 1.4.x).
- **Безопасность**: картинка идёт только по кабелю (adb), порты телефона слушают лишь сам телефон, шифрования внутри кабеля нет — данные его не покидают. Включить режим может только привязанный телефон своим токеном или редактор. Канал управления драйвером открыт всем программам этого ПК — свойство драйвера; через него можно лишь включить или выключить виртуальный экран.

## Один телефон — несколько ПК (1.4)

Лаунчер можно привязать к нескольким ПК (до 8): в списке ПК — «+ Добавить ПК» и обычная привязка кодом. Панель показывает один выбранный ПК; переключение — свайпом двумя пальцами влево/вправо или из списка (язычок по центру верхнего края). Например: телефон по кабелю работает монитором мини-ПК, «← Панель» — и свайпом вы на панели домашнего ПК, а кабель остаётся в мини-ПК. На ПК ничего настраивать не нужно: каждый агент видит телефон как обычный привязанный, отозвать его можно в редакторе того ПК. «Забыть этот ПК» на телефоне стирает только токен в телефоне.

## Приватность

- Никакой телеметрии и аналитики.
- Сеть наружу — только: [open-meteo.com](https://open-meteo.com) (погода и поиск города), GitHub Releases (проверка обновлений), `dl.google.com` (platform-tools, только с согласия), SSH к вашим собственным серверам, а если вы поставили такие блоки — ваша ссылка календаря, `api.github.com` (без входа) и RSS `www.youtube.com`.
- Агент отвечает только устройствам из локальной сети; телефон входит по своему токену (на ПК хранится только хеш). API редактора доступен только с самого ПК (`127.0.0.1`) по ключу из `%APPDATA%\Ven4Docking\admin.key`.
- Уведомления Windows агент читает, только если вы включили это в редакторе (по умолчанию выключено), и отдаёт только привязанным телефонам и только от выбранных приложений; текст — лишь там, где вы это разрешили.
- Все настройки и журналы — в `%APPDATA%\Ven4Docking` на вашем ПК.

### Модуль нейросетей

Блок «Нейросети» читает **только локальные файлы, которые официальные программы сами пишут на диск**, и локальные API без входа в аккаунт: строку состояния Claude Code (только если вы сами разрешите это в редакторе), историю использования Claude Desktop, журналы сессий Codex, загруженные модели Ollama и LM Studio. Ven4Docking не читает токены, cookie и файлы входа и не обращается к закрытым адресам сервисов — такого кода в программе нет, и это проверяет автоматический тест. Поэтому способ не может привести к блокировке вашего аккаунта. Для остальных программ показывается только «установлено, лимиты недоступны».

## Сборка из исходников

Нужны: Rust (stable), Node.js 20+, .NET 10 SDK, JDK 17+ и Android SDK (`ANDROID_HOME`), NSIS 3.

```powershell
./build.ps1          # агент, панель, редактор, APK, установщик и zip -> dist\
./build.ps1 -Test    # то же + cargo test, npm run lint и npm test, dotnet test, тесты лаунчера (JVM)
```

Результат: `dist\Ven4Docking-Setup-X.Y.Z.exe`, `dist\Ven4Docking-X.Y.Z.zip` (копия установленной папки), `dist\ven4docking-launcher-X.Y.Z.apk`, пакеты модулей `dist\Ven4Docking-Camera-X.Y.Z.zip` и `dist\Ven4Docking-Monitor-X.Y.Z.zip`, `dist\SHA256SUMS`.
Локальный APK подписан отладочным ключом. Выпуски для пользователей собираются только в GitHub Actions (`.github/workflows/build.yml`).

Структура: `agent/` — агент (Rust), `editor/` — редактор (WPF, .NET 10), `panel/` — страница панели (JS, цель — WebView Android 7), `android/` — лаунчер (Java), `installer/` — установщик NSIS, `monitor/vdd/` — подписанный драйвер виртуального монитора (модуль «Монитор»), `assets/icon/` — иконка (исходник 1024 px, `tools/make_icons.py` делает из него `.ico` и значки Android).

Для разработки рядом с уже работающим агентом: `VEN4DOCKING_HOME` — отдельная папка данных, `VEN4DOCKING_PORT` — другой порт (отладочная сборка лаунчера ищет агент на 18765/18766).

## Частые вопросы

**Телефон не загружается / нужна прошивка. Есть прошивка под Ven4Docking?**
Нет. Ven4Docking — приложение, а не прошивка: ему нужен телефон с работающим Android 7.0 или новее. Если Android не загружается,
телефон сначала нужно восстановить — заводской прошивкой производителя или, например, LineageOS для вашей модели. Это делается
на ваш страх и риск, с прошивкой мы не помогаем. Когда телефон загрузится — подключайте его мастером.

**На телефоне Android 6 или старше.**
Не поддерживается: встроенный браузер страниц (WebView) там слишком старый.

**Что будет, когда ПК выключен?**
Панель пишет «ПК не отвечает», приглушает экран и сама оживает, когда ПК снова в сети и вы вошли в Windows.
Если роутер выдал ПК новый адрес, телефон сам найдёт его в домашней сети.

**Google Play Защита ругается на лаунчер.**
Лаунчер ставится не из магазина, поэтому Play Защита может предложить проверить его. Лаунчер 1.1.0 после такой проверки блокировался как «вредоносный» — из-за самообновления (он сам скачивал свой APK с ПК). С 1.1.1 этой функции нет: лаунчер обновляет редактор на ПК по кабелю или через отладку по Wi-Fi. Если предупреждение всё же появится — сверьте отпечаток подписи APK с SHA256SUMS и выпуском на GitHub.

**Почему экран ночью тусклый?**
Это ночной режим панели (по умолчанию 23:00–07:00). Часы и яркость меняются в редакторе: «Телефоны» → «Ночь и яркость».

## Лицензия

[MIT](LICENSE) © Ven4ru

## Семейство Ven4verse

Ven4Docking — часть семейства [Ven4verse](https://ven4tools.ru/ven4verse.html).

---

<a id="english"></a>

## English

**Ven4Docking turns an old Android phone into a wall-mounted touch panel for your PC:** clock and weather, CPU/GPU load,
memory, disks, network, now playing, the state of your servers, AI usage limits, app launch buttons, media keys, alerts,
calls, calendar and Venchik the mascot.
Screens are swiped, the panel dims at night.

Three parts:

- **Agent** (`ven4docking-agent.exe`) — runs in the background with a tray icon, collects data and serves the panel to the phone. Very light: it polls only what the phone's screens show.
- **Editor** (`Ven4Docking.exe`) — screens, blocks, apps, servers and the phone setup wizard. Needed rarely, closes completely.
- **Launcher** on the phone (`ru.ven4tools.docking`) — shows the panel full screen; updated from the PC with a button in the editor (Phones).

### Requirements

- Windows 10 or 11 (64-bit).
- A phone with Android 7.0 or newer.
- PC and phone on the same home network: the phone on Wi-Fi, the PC on Wi-Fi or wired to the same router.
- For the setup wizard: a USB cable (recommended) or Wireless debugging (Android 11+).

If the panel is blank or text disappears, tap the top left corner five times and choose “Включить программную отрисовку” (software rendering). This device setting may increase CPU use. Choose “Вернуть аппаратную отрисовку” in the same menu to switch back.

### Install

1. Download `Ven4Docking-Setup-X.Y.Z.exe` from [Releases](https://github.com/Ven4ru/Ven4Docking/releases) and run it.
2. It installs for your user only into `%LOCALAPPDATA%\Programs\Ven4Docking`; no administrator rights needed.
3. Windows asks for administrator rights once — for the firewall rule "Ven4Docking" (inbound TCP 8765 and UDP 8766, local subnet only). If you decline, the program still installs and runs, but the phone cannot reach the PC; run the installer again later to add the rule.
4. The agent starts with Windows (switch it off in the editor: Settings); the editor is in the Start menu.

Uninstall via Settings → Apps. Your settings (`%APPDATA%\Ven4Docking`) are kept unless you tick "Remove settings".

### First run

1. Open the editor → Phones → Connect a phone. The wizard starts.
2. **A cable is more reliable.** Over USB the PC can always update the launcher and restore the phone settings. Wireless debugging turns off after a phone reboot or a network change. Without debugging, everything the wizard does has to be set up on the phone by hand.
3. The wizard explains how to enable debugging on your phone brand, downloads Android platform-tools (`adb`) from `dl.google.com` — only with your consent — installs the launcher, sets up the screen and background behaviour and pairs the phone.
4. Without a cable: install the launcher, pick the PC it finds (or type its address) — the phone shows a 4-digit code; confirm it in the editor under Phones.

### Screens, blocks and apps

- **Screens** — up to 10 per phone, an 8×4 grid. Drag a block from the palette, move and resize it, block settings are on the right. Save — the phone panel rebuilds without reloading. Blocks may not overlap; the editor highlights the problem.
- **Blocks:** clock, weather, CPU, GPU, memory, disks, network, AI limits, apps, media, servers, phone (battery and temperature), power, buttons, mixer, OBS, notifications, status, restart, alerts, call, Venchik, timer, guest, calendar, GitHub, YouTube, game, link (QR). Any block can be used several times or not at all.
- **Apps** — from the Start menu, an exe, a link or a command with arguments; icons are extracted automatically, reorder by dragging. The phone can launch only what is in this list.
- **Buttons** — key combinations, canned text, step chains (keys, text, pauses, app launch), microphone mute and audio output switching (headphones ↔ speakers). A ready-made Discord template is included. Key presses do not reach windows running as administrator, and some games with anti-cheat ignore them.
- **Power** — lock, sleep, restart and shut down; hold a button for 2 seconds, restart and shutdown can be cancelled within 10 seconds. When the PC is off, the phone shows "Turn on PC" (Wake-on-LAN: more reliable over a cable, wake on LAN must be enabled in BIOS/UEFI).
- **Program screens** — a screen can be bound to a program (e.g. `obs64.exe`): while it runs, the panel shows an "open" plate. OBS has its own block: stream and recording, scenes, source audio, dropped frames (through the WebSocket built into OBS 28+; the password is stored encrypted by Windows).
- **Notifications** — Windows notifications on the panel only from the apps you pick; per app — a counter, the title or the full text, plus a "counters only on the wall" mode.
- **Servers** — over SSH with your key from `%USERPROFILE%\.ssh` and a `known_hosts` check; "Test connection" explains failures in plain words.
- **Alerts** — a server is down, overheating, low disk space, a problem in a status file: a bar over the screen, a flash and (optionally) a sound, "Got it" button. Limits, delays and quiet hours are in the Alerts section.
- **Automation** — "when → show a screen": a program or a game runs, a call is on, there is an alert, it is time. Switching the screen is all it can do.
- **Call** — which program uses the microphone and for how long, a mic switch and the output device. No audio or windows are read.
- **Status files** — any program can drop a file into `%APPDATA%\Ven4Docking\status.d` and appear on the panel: [format](docs/status-d.md).
- **Calendar** — by your ICS link (https), stored encrypted by Windows, with a "busy only" mode. **GitHub** — builds and releases of public repositories, no sign-in. **YouTube** — the newest video of a channel by RSS.
- **Guest** — one tap hides private blocks, hold for 2 seconds to bring them back. **Screen saver** — a big clock, weather and Venchik. **Panel themes** — dark, teal, green, light, Terminal, Neon, Paper, accent from the album cover.
- **Gallery and sharing** — ready layouts, export and import as a `.v4dock` file. Passwords, keys, servers and links never get into it; on import you see exactly what would be launched, and nothing is added without your consent.
- **Settings** — theme (as in Ven4Tools), language (Russian/English), weather city, agent autostart, port, OBS, wake on LAN.
- **Updates** — the agent checks GitHub releases once a day and tells you about a new version; the editor installs it with one button (checksum verified). The editor also installs the new launcher on the phone — "Update launcher" under Phones, over a cable or wireless debugging; the launcher itself never downloads or installs anything.

### Phone camera as a webcam (module, 1.3)

The optional "Camera" module turns the phone on the wall into the "Ven4Docking" camera for Zoom, Teams, Discord, Telegram and browsers. Video only (720p 30 fps or 480p 15), no sound, no recording.

- **Installed from the editor**: Modules → Camera → Install — on the PC (Windows 11 asks for administrator rights once to register the camera) and on the phone over adb. No shortcuts and no icon in the app list; removed in the same place. Without the module Ven4Docking works as before, and the launcher has no camera permission.
- **Turned on only by a person**: "Turn on" in the editor and "Yes" on the phone, or holding the Camera block button on the panel. While it runs, the panel shows a red frame and a "Camera is on" bar, the phone shows a notification. It turns itself off if no PC program takes frames for a minute, the connection drops, the screen goes off, the phone overheats or after 4 hours.
- **Network**: on a private network the camera works at once. If Windows marks the network as public, the editor asks once "Is this your network?" and remembers it by the router — another network with the same name stays closed.
- **Windows 10**: there is no virtual camera — the editor shows how to take the stream into OBS by a local address.
- The PC's video card decodes the video (the processor without one). Frames are never written to disk or to logs and go only to this PC.

### Phone over USB as a second monitor (module, 1.4)

The optional "Monitor" module: a phone connected to the PC with a cable becomes a second Windows screen with touch input when you press "Become a monitor" on the panel — move any window onto it, touches reach Windows as real multi-touch. Back — the "← Panel" button on the phone, or just pull the cable.

- **Installed from the editor**: Modules → Monitor → Install. The module installs a virtual display driver ([Virtual Display Driver](https://github.com/VirtualDrivers/Virtual-Display-Driver), MIT licence, signed by SignPath Foundation) — Windows asks for administrator rights once; removed in the same place, also with one prompt. Nothing to install on the phone: the monitor screen is part of the launcher.
- **USB only, Windows 11 only.** The panel button appears when the phone is connected with a cable, USB debugging is on and the phone allowed it for this PC. There is no extra screen in Windows while the mode is off: on — the screen appears, off or cable pulled — it disappears and Windows moves the windows to the main monitor. Landscape only, one phone monitor per PC.
- **In the editor, Phones**: "USB monitor allowed" (yes by default) — unchecked, the button disappears from that phone's panel; the state (cable, debugging, on: frames per second, encoder, delay), "Turn off" and "Debug line on the phone".
- **Limitations**: touches don't reach windows running as administrator (that's how Windows works); protected video (DRM) is black on the phone monitor; while Windows is locked there is no picture — the phone shows "PC is locked". Without a hardware H.264 encoder the PC compresses the picture on the processor (30 fps). Moving only the mouse over the phone monitor does not refresh the picture — the cursor catches up with the next change on screen (the monitor is made for touch; to be fixed in 1.4.x).
- **Security**: the picture goes only over the cable (adb), the phone's ports listen only on the phone itself, there is no encryption inside the cable — the data never leaves it. Only a paired phone with its token or the editor can turn the mode on. The driver's control channel is open to every program on this PC — a property of the driver; it can only turn the virtual screen on or off.

### One phone — several PCs (1.4)

The launcher can be paired with several PCs (up to 8): "+ Add PC" in the PC list and the usual code pairing. The panel shows one selected PC; switch with a two-finger swipe left/right or from the list (the tab at the top centre). For example: the phone works as the mini PC's monitor over the cable, "← Panel" — and a swipe takes you to the home PC's panel while the cable stays in the mini PC. Nothing to set up on the PCs: each agent sees the phone as an ordinary paired one, and you can revoke it in that PC's editor. "Forget this PC" on the phone erases only the token on the phone.

### Privacy

- No telemetry or analytics.
- Outgoing network: [open-meteo.com](https://open-meteo.com) (weather, city search), GitHub Releases (update check), `dl.google.com` (platform-tools, only with consent), SSH to your own servers, and, if you add such blocks, your calendar link, `api.github.com` (no sign-in) and `www.youtube.com` RSS. Nothing else.
- The agent answers only devices on the local network; a phone signs in with its own token (the PC keeps only a hash). The editor API is reachable only from the PC itself (`127.0.0.1`) with the key in `%APPDATA%\Ven4Docking\admin.key`.
- The agent reads Windows notifications only if you turn this on in the editor (off by default), and serves them only to paired phones and only from the apps you pick; the text — only where you allowed it.
- All settings and logs stay in `%APPDATA%\Ven4Docking` on your PC.

**AI module.** The AI block reads **only local files that the official tools write to disk themselves**, plus local account-free APIs: the Claude Code status line (only if you allow it in the editor), Claude Desktop usage history, Codex session logs, models loaded in Ollama and LM Studio. Ven4Docking never reads tokens, cookies or login files and never calls private service endpoints — there is no such code, and an automated test checks it. So it cannot get your account banned. Other tools are shown as "installed, limits unavailable".

### Build from source

Needs Rust (stable), Node.js 20+, .NET 10 SDK, JDK 17+ with the Android SDK (`ANDROID_HOME`), NSIS 3.

```powershell
./build.ps1          # agent, panel, editor, APK, installer and zip -> dist\
./build.ps1 -Test    # the same + cargo test, npm run lint and npm test, dotnet test, launcher JVM tests
```

Output: `dist\Ven4Docking-Setup-X.Y.Z.exe`, `dist\Ven4Docking-X.Y.Z.zip` (a copy of the installed folder), `dist\ven4docking-launcher-X.Y.Z.apk`, the module packages `dist\Ven4Docking-Camera-X.Y.Z.zip` and `dist\Ven4Docking-Monitor-X.Y.Z.zip`, `dist\SHA256SUMS`.
A local APK is signed with the debug key. User releases are built only by GitHub Actions (`.github/workflows/build.yml`).

Layout: `agent/` (Rust), `editor/` (WPF, .NET 10), `panel/` (JS page, targets the Android 7 WebView), `android/` (launcher, Java), `installer/` (NSIS), `monitor/vdd/` (the signed virtual display driver of the Monitor module), `assets/icon/` (1024 px source; `tools/make_icons.py` makes the `.ico` and Android icons).

### FAQ

**My phone doesn't boot / needs flashing. Is there a Ven4Docking firmware?**
No. Ven4Docking is an app, not a firmware: it needs a phone with a working Android 7.0 or newer. If Android doesn't boot,
restore the phone first — with the vendor's stock firmware or, say, LineageOS for your model. That is at your own risk,
and we can't help with flashing. Once the phone boots, connect it with the wizard.

**My phone has Android 6 or older.**
Not supported: its built-in web view (WebView) is too old.

**What happens when the PC is off?**
The panel says the PC is not responding, dims the screen and comes back by itself once the PC is on the network and you've signed in to Windows.
If the router gave the PC a new address, the phone finds it on the home network by itself.

**Google Play Protect warns about the launcher.**
The launcher is not installed from a store, so Play Protect may offer to scan it. Launcher 1.1.0 was blocked as "harmful" after such a scan — because of its self-update (it downloaded its own APK from the PC). Since 1.1.1 that feature is gone: the editor on the PC updates the launcher over a cable or wireless debugging. If a warning still appears, compare the APK with SHA256SUMS and the GitHub release.

**Why is the screen dim at night?**
That's the panel's night mode (23:00–07:00 by default). Hours and brightness are set in the editor: Phones → Night and brightness.

### License

[MIT](LICENSE) © Ven4ru

### The Ven4verse family

Ven4Docking is part of the [Ven4verse](https://ven4tools.ru/ven4verse.html) family.
