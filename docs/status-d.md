# status.d — как показать состояние своей программы на панели

Положите файл с расширением `.json` в папку `%APPDATA%\Ven4Docking\status.d\`. Агент Ven4Docking прочитает его, и на панели,
где стоит блок «Состояние», появится строка. Ничего подключать и регистрировать не нужно; агент в эту папку никогда не пишет.

```json
{
  "id": "router",
  "title": "Роутер",
  "state": "ok",
  "value": "12 мс",
  "text": "Wi-Fi и интернет в норме",
  "ts": 1780000000,
  "ttl": 600
}
```

| Поле | Обязательно | Что это |
|---|---|---|
| `id` | да | латиница, цифры, `-`, `_`, до 64 знаков; у каждого файла свой |
| `state` | да | `ok` — в порядке, `warn` — обратить внимание, `bad` — проблема (при включённых тревогах панель мигнёт) |
| `title` | нет | название, до 64 знаков; без него показывается `id` |
| `value` | нет | короткое значение крупно, до 32 знаков |
| `text` | нет | пояснение мелко, до 200 знаков |
| `ts` | нет | время измерения: Unix в секундах или RFC 3339 (`2026-12-02T10:00:00Z`); без него — время изменения файла |
| `ttl` | нет | сколько секунд данным можно верить, от 10 до 604800; по умолчанию 3600. Срок вышел — блок становится серым: «нет данных» |

Правила:

- файл — до 8 КБ, UTF-8; читаются первые 32 файла по имени; ссылки и точки соединения не читаются;
- текст показывается как текст: разметка и ссылки не действуют, управляющие символы вырезаются;
- записывайте файл целиком: сначала во временный (`router.tmp`), затем переименуйте в `router.json`;
- не кладите туда пароли, адреса и чужие данные — их увидит каждый, кто смотрит на панель;
- проверить файл можно в редакторе: «Интеграции» → «Файлы состояния» (там же видно, что не так).

Пример на PowerShell (свободное место на диске D:, раз в час из Планировщика заданий):

```powershell
$dir = "$env:APPDATA\Ven4Docking\status.d"
$free = [math]::Round((Get-PSDrive D).Free / 1GB)
$state = if ($free -lt 20) { 'bad' } elseif ($free -lt 50) { 'warn' } else { 'ok' }
$json = @{ id = 'disk-d'; title = 'Диск D:'; state = $state; value = "$free ГБ"; ttl = 7200 } | ConvertTo-Json
[IO.File]::WriteAllText("$dir\disk-d.tmp", $json)
Move-Item "$dir\disk-d.tmp" "$dir\disk-d.json" -Force
```

---

## English

Put a `.json` file into `%APPDATA%\Ven4Docking\status.d\`: the agent reads it (and never writes there), and a panel with the
Status block shows a line. Fields: `id` (required, `[A-Za-z0-9_-]`, up to 64), `state` (required: `ok`, `warn`, `bad`),
`title` (64), `value` (32), `text` (200), `ts` (Unix seconds or RFC 3339; default — the file time), `ttl` (10–604800 s,
default 3600; after it the line turns grey: "no data"). Up to 8 KB, UTF-8, the first 32 files by name; links are not
followed, texts are shown as plain text. Write to a temporary file and rename it. No passwords or addresses, please: everyone
who sees the panel sees them.
