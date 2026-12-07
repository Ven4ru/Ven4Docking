# Драйвер виртуального монитора (модуль «Монитор»)

Virtual Display Driver (VirtualDrivers, лицензия MIT — `LICENSE`), драйвер пользовательского режима UMDF IddCx.
Используется модулем «Монитор» Ven4Docking 1.4 (спецификация `docs/specs/2026-12-08-ven4docking-1.4-usb-monitor-design.md`):
`build.ps1` кладёт эти файлы в папку `driver\` пакета `Ven4Docking-Monitor-X.Y.Z.zip`, ставит драйвер
`ven4docking-agent.exe --monitor install` (с правами администратора, из редактора).

- Источник: https://github.com/VirtualDrivers/Virtual-Display-Driver, выпуск **25.7.23**, архив
  `VDD.Control.25.7.23.zip` (SHA-256 `a701f2272e9fcf382849b24f913c6dd07597b3b1116525f2e90182f019609154`),
  папка `SignedDrivers\x86\VDD\` (несмотря на имя, это драйвер x64 — раздел `NTamd64` в INF).
- `MttVDD.dll` и `mttvdd.cat` подписаны **SignPath Foundation** (подпись проверена `Get-AuthenticodeSignature`:
  `Valid`); `MttVDD.inf` подписан каталогом `mttvdd.cat`. Файлы драйвера не менять ни на байт
  (в `.gitattributes` они помечены как двоичные, иначе Git переведёт строки INF и подпись каталога сломается).
- `vdd_settings.xml` — наш шаблон на основе файла из того же архива: 1 монитор, разрешения 800×600, 1280×720,
  1600×720 — 60 Гц; остальное как в исходном файле. Агент дописывает в копию
  `%ProgramData%\Ven4Docking\vdd\vdd_settings.xml` разрешение телефона.

| Файл | Размер | SHA-256 |
|---|---:|---|
| `MttVDD.inf` | 4132 | `550d211fe481e74dfe3f9d724ed78be48b3a9113405965d683d9373e8d672f5d` |
| `MttVDD.dll` | 251640 | `c9ca837f57a98fbd43bc416a7f535a95843626e7759eaf85cf0cd7ce334dbb05` |
| `mttvdd.cat` | 13017 | `08a0093fc9b2e32b287a6f8a77ca4de0a31830d29fc33d2b13a918dc859468f6` |
| `vdd_settings.xml` | — | `605d9321d6b85aa207b4f2bfc591305db538b561f9ee01419499d5ead1c02989` |
| `LICENSE` | 1072 | `c2285c867ddc9b88f43b4f8fa2c77a9eec66207166c1217b37353a2ccd62ac03` |

`devcon.exe` из того же архива не распространяем (лицензия WDK этого не разрешает): устройство `Root\MttVDD`
агент создаёт сам через SetupAPI.
