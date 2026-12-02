// Fake layout and state in the contract format. Used by the page in ?demo=1 mode
// (editor preview without an agent) and by dev-server.mjs. No browser or Node APIs here.

export function demoLayout() {
  return {
    version: 1,
    orientation: 'landscape',
    grid: { cols: 8, rows: 4 },
    screens: [
      {
        id: 's1', name: 'Главный', blocks: [
          { id: 'b1', type: 'clock', x: 0, y: 0, w: 3, h: 2, opts: { weather: true } },
          { id: 'b2', type: 'cpu', x: 3, y: 0, w: 2, h: 1, opts: {} },
          { id: 'b3', type: 'gpu', x: 5, y: 0, w: 2, h: 1, opts: {} },
          { id: 'b4', type: 'phone', x: 7, y: 0, w: 1, h: 1, opts: {} },
          { id: 'b5', type: 'ram', x: 3, y: 1, w: 2, h: 1, opts: {} },
          { id: 'b6', type: 'net', x: 5, y: 1, w: 2, h: 1, opts: {} },
          { id: 'b7', type: 'disks', x: 7, y: 1, w: 1, h: 1, opts: {} },
          { id: 'b8', type: 'ai', x: 0, y: 2, w: 3, h: 1, opts: {} },
          { id: 'b9', type: 'media', x: 3, y: 2, w: 5, h: 1, opts: {} },
          { id: 'b10', type: 'apps', x: 0, y: 3, w: 8, h: 1, opts: { apps: ['telegram', 'chrome', 'steam', 'discord', 'obs', 'vscode', 'explorer'] } },
        ],
      },
      {
        id: 's2', name: 'Серверы', blocks: [
          { id: 'b11', type: 'servers', x: 0, y: 0, w: 8, h: 4, opts: {} },
        ],
      },
      {
        id: 's3', name: 'Приложения', blocks: [
          { id: 'b12', type: 'weather', x: 0, y: 0, w: 3, h: 1, opts: {} },
          { id: 'b13', type: 'disks', x: 3, y: 0, w: 5, h: 1, opts: {} },
          { id: 'b14', type: 'apps', x: 0, y: 1, w: 6, h: 3, opts: {} },
          { id: 'b48', type: 'camera', x: 6, y: 1, w: 2, h: 3, opts: {} },
        ],
      },
      {
        id: 's4', name: 'Управление', blocks: [
          { id: 'b15', type: 'power', x: 0, y: 0, w: 4, h: 1, opts: { buttons: ['lock', 'sleep', 'restart', 'shutdown'] } },
          { id: 'b16', type: 'keys', x: 4, y: 0, w: 4, h: 1, opts: { actions: ['mute-discord', 'deafen-discord', 'mic', 'out'] } },
          { id: 'b17', type: 'mixer', x: 0, y: 1, w: 4, h: 3, opts: { output: true, mic: true, apps: true } },
          { id: 'b18', type: 'notify', x: 4, y: 1, w: 4, h: 3, opts: { max: 5 } },
        ],
      },
      {
        // program screen: out of the swipe, opened by the plate while OBS is running
        id: 's5', name: 'OBS', forApp: 'obs64.exe', blocks: [
          { id: 'b19', type: 'obs', x: 0, y: 0, w: 5, h: 3, opts: { stream: true, record: true, scenes: true, audio: true, stats: true } },
          { id: 'b20', type: 'mixer', x: 5, y: 0, w: 3, h: 3, opts: { output: false, mic: true, apps: true } },
          { id: 'b21', type: 'keys', x: 0, y: 3, w: 8, h: 1, opts: { actions: ['stream-start', 'sign', 'mic', 'mute-discord'] } },
        ],
      },
      {
        id: 's6', name: 'Рабочий день', blocks: [
          { id: 'b30', type: 'calendar', x: 0, y: 0, w: 3, h: 2, opts: { days: 2, max: 5 } },
          { id: 'b31', type: 'call', x: 3, y: 0, w: 3, h: 2, opts: { mic: true, output: true } },
          { id: 'b32', type: 'venchik', x: 6, y: 0, w: 2, h: 2, opts: { caption: true } },
          { id: 'b33', type: 'timer', x: 0, y: 2, w: 2, h: 2, opts: { mode: 'pomodoro', minutes: 25, break: 5 } },
          { id: 'b34', type: 'github', x: 2, y: 2, w: 3, h: 2, opts: { repos: ['Ven4ru/Ven4Docking', 'Ven4ru/Ven4Tools'] } },
          { id: 'b35', type: 'qr', x: 5, y: 2, w: 2, h: 2, opts: { text: '' } },
          { id: 'b36', type: 'guest', x: 7, y: 2, w: 1, h: 1, opts: {} },
          { id: 'b37', type: 'phone', x: 7, y: 3, w: 1, h: 1, opts: {} },
        ],
      },
      {
        id: 's7', name: 'Состояние', blocks: [
          { id: 'b40', type: 'alerts', x: 0, y: 0, w: 3, h: 2, opts: { max: 5 } },
          { id: 'b41', type: 'status', x: 3, y: 0, w: 3, h: 2, opts: { ids: [] } },
          { id: 'b42', type: 'system', x: 6, y: 0, w: 2, h: 2, opts: {} },
          { id: 'b43', type: 'game', x: 0, y: 2, w: 2, h: 2, opts: {} },
          { id: 'b44', type: 'cpu', x: 2, y: 2, w: 1, h: 2, opts: { style: 'ring', cores: false } },
          { id: 'b45', type: 'ram', x: 3, y: 2, w: 2, h: 2, opts: { style: 'ring', top: true } },
          { id: 'b46', type: 'media', x: 5, y: 2, w: 3, h: 1, opts: { cover: true } },
          { id: 'b47', type: 'youtube', x: 5, y: 3, w: 3, h: 1, opts: { channel: 'UCdemodemodemodemodemo01' } },
        ],
      },
    ],
    auto: [
      { id: 'a1', enabled: false, screen: 's6', when: { kind: 'call' } },
    ],
    alerts: { enabled: true, flash: true, sound: false },
    guestHide: ['notify', 'media', 'servers', 'calendar', 'ai', 'status'],
    night: { from: '23:00', to: '07:00', brightness: 0.02 },
    dimWhenPcOffline: true,
    burnInShift: true,
    weather: { name: 'Москва', lat: 55.75, lon: 37.62 },
    apps: [
      { id: 'telegram', title: 'Telegram', icon: '/icons/telegram.png' },
      { id: 'chrome', title: 'Chrome', icon: '/icons/chrome.png' },
      { id: 'steam', title: 'Steam', icon: '/icons/steam.png' },
      { id: 'discord', title: 'Discord', icon: '/icons/discord.png' },
      { id: 'obs', title: 'OBS Studio', icon: '/icons/obs.png' },
      { id: 'vscode', title: 'VS Code', icon: '/icons/vscode.png' },
      { id: 'explorer', title: 'Проводник', icon: '/icons/explorer.png' },
    ],
    actions: [
      { id: 'mute-discord', title: 'Discord: микрофон', icon: null, kind: 'keys' },
      { id: 'deafen-discord', title: 'Discord: звук', icon: null, kind: 'keys' },
      { id: 'sign', title: 'Подпись', icon: null, kind: 'text' },
      { id: 'stream-start', title: 'Начать день', icon: null, kind: 'macro' },
      { id: 'mic', title: 'Микрофон', icon: null, kind: 'mic' },
      { id: 'out', title: 'Наушники / колонки', icon: null, kind: 'audioOut' },
    ],
    wol: { mac: '00:11:22:33:44:55', broadcast: '192.168.1.255' },
    // 1.3: the camera is allowed for this phone
    camera: { quality: '720p30', camera: 'front' },
  };
}

/** Cover of the demo track: a small picture without files. */
function demoCover(a, b, plain) {
  const svg = (body) => 'data:image/svg+xml,' + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="' + a + '"/><stop offset="1" stop-color="' + b + '"/></linearGradient></defs><rect width="100" height="100" fill="url(#g)"/>' + body + '</svg>');
  return svg(plain ? '' : '<circle cx="50" cy="50" r="30" fill="none" stroke="#fff" stroke-opacity=".7" stroke-width="3"/><circle cx="50" cy="50" r="8" fill="#fff"/>');
}

/** Exe names of the layout's program screens: in the demo every one of them "is running". */
function forApps(layout) {
  return ((layout && layout.screens) || []).filter((sc) => sc && sc.forApp).map((sc) => sc.forApp);
}

const GB = 1073741824;

function wave(t, period, lo, hi, phase) {
  return lo + (hi - lo) * (0.5 + 0.5 * Math.sin((t / period) * 2 * Math.PI + (phase || 0)));
}
function r1(v) { return Math.round(v * 10) / 10; }

/** State for the requested block keys (contract names), at Unix time t; layout gives state.running. */
export function demoState(blocks, t, layout, scene) {
  const want = {};
  (blocks || []).forEach((b) => { want[b] = true; });
  const s = { time: t, host: 'DEMO-PC', uptime: 822000 + Math.round(t % 100000) };
  if (want.cpu) {
    const cores = [];
    for (let i = 0; i < 12; i++) cores.push(Math.round(wave(t + i * 7, 9 + i, 2, i % 5 === 0 ? 85 : 35)));
    s.cpu = { load: r1(wave(t, 30, 4, 38)), cores, freqMhz: Math.round(wave(t, 17, 3400, 4700)), temp: r1(wave(t, 40, 41, 63)), boardTemp: 27.9 };
  }
  if (want.gpu) {
    s.gpus = [{ id: '0x00000000_0x0000D1C2', name: 'NVIDIA GeForce RTX 5070', load: r1(wave(t, 25, 1, 64)), temp: r1(wave(t, 50, 38, 66)), vramUsed: Math.round(wave(t, 60, 1.1, 5.4) * GB), fanRpm: Math.round(wave(t, 50, 0, 1400)) || null }];
  }
  if (want.ram) {
    const used = Math.round(wave(t, 80, 16.2, 19.8) * GB);
    s.ram = { total: 32 * GB, used, pct: r1((used / (32 * GB)) * 100) };
  }
  if (want.disks) {
    s.disks = [
      { mount: 'C:', total: 1000000000000, used: 570000000000, pct: 57.0 },
      { mount: 'D:', total: 2000000000000, used: 1830000000000, pct: 91.5 },
      { mount: 'E:', total: 500000000000, used: 120000000000, pct: 24.0 },
    ];
  }
  if (want.net) {
    s.net = { down: Math.round(wave(t, 11, 200, 2400000)), up: Math.round(wave(t, 7, 900, 160000)), topProcess: { name: 'chrome', cpu: r1(wave(t, 13, 2, 14)) } };
  }
  if (want.media) {
    // every 20 s: a full-featured player, then a browser player without next/prev (VK Music)
    s.media = scene === 'happy' || (scene !== 'calm' && Math.floor(t / 20) % 2 === 0)
      ? { title: 'Lofi beats to code to', artist: 'Chillhop Music', app: 'Spotify', playing: true, canNext: true, canPrev: true, canPlayPause: true,
        cover: { k: 'demo1', accent: '#e0487a', src: demoCover('#e0487a', '#5b2a86'), blurSrc: demoCover('#e0487a', '#5b2a86', true) } }
      : { title: 'Кино — Группа крови', artist: 'VK Музыка', app: 'Chrome', playing: false, canNext: false, canPrev: false, canPlayPause: true };
  }
  if (want.servers) {
    s.servers = [
      { id: 'site', name: 'Сайт', host: '203.0.113.10', status: 'ok', ping: 49, pingKind: 'icmp',
        m: { cpu: r1(wave(t, 20, 2, 18)), cores: 1, load: [0.13, 0.1, 0.05], uptime: 604800, ramTotal: 2040000000, ramUsed: 490000000, ramPct: 24.0, diskTotal: 31000000000, diskUsed: 25400000000, diskPct: 82.0 }, age: 3, err: null },
      { id: 'cdn', name: 'CDN', host: '203.0.113.20', status: 'ok', ping: 172, pingKind: 'tcp',
        m: { cpu: r1(wave(t, 15, 30, 96)), cores: 2, load: [1.42, 1.1, 0.95], uptime: 2592000, ramTotal: 4080000000, ramUsed: 3600000000, ramPct: 88.2, diskTotal: 62000000000, diskUsed: 21000000000, diskPct: 33.9 }, age: 2, err: null },
      { id: 'mon', name: 'Мониторинг', host: '203.0.113.30', status: 'noagent', ping: 61, pingKind: 'icmp', m: null, age: 840, err: 'нет данных от сервера' },
      { id: 'old', name: 'Старый', host: '203.0.113.40', status: 'down', ping: null, pingKind: null, m: null, age: 7200, err: 'таймаут подключения' },
    ];
  }
  if (want.ai) {
    s.ai = [
      { id: 'claude-code', name: 'Claude Code', t: t - 95, windows: [
        { id: 'fiveHour', label: '5 часов', pct: r1(wave(t, 300, 10, 78)), resetsAt: t + 7900, stale: false },
        { id: 'sevenDay', label: 'Неделя', pct: 41.0, resetsAt: t + 280000, stale: false },
      ], model: null },
      { id: 'codex', name: 'Codex', t: t - 5400, windows: [
        { id: 'primary', label: '5 часов', pct: 8.0, resetsAt: t + 3000, stale: true },
      ], model: null },
      { id: 'ollama', name: 'Ollama', t: t - 2, windows: [], model: 'qwen3:8b' },
    ];
  }
  if (want.audio) {
    const outputs = [
      { id: '{0.0.0.00000000}.{demo-speakers}', name: 'Динамики (Realtek Audio)' },
      { id: '{0.0.0.00000000}.{demo-headset}', name: 'Наушники (HyperX Cloud II)' },
    ];
    s.audio = {
      output: outputs[Math.floor(t / 30) % 2],
      outputs,
      mic: { name: 'Микрофон (HyperX Cloud II)', muted: Math.floor(t / 15) % 4 === 3 },
      apps: [
        { pid: 4120, name: 'Spotify.exe', title: 'Spotify', volume: 0.62, muted: false },
        { pid: 7788, name: 'chrome.exe', title: 'Google Chrome', volume: 0.35, muted: false },
        { pid: 9012, name: 'Discord.exe', title: 'Discord', volume: 0.8, muted: false },
        { pid: 3344, name: 'obs64.exe', title: 'OBS Studio', volume: 1, muted: true },
      ],
    };
  }
  if (want.obs) {
    const live = 4321 + Math.round(t % 100000);
    s.obs = {
      connected: true, streaming: true, recording: Math.floor(t / 40) % 2 === 0,
      streamTime: live, recordTime: Math.round(t % 40),
      droppedFrames: 12, totalFrames: live * 60, kbps: Math.round(wave(t, 9, 5600, 6200)),
      scenes: ['Начало', 'Игра', 'Камера', 'Перерыв', 'Конец'], scene: 'Игра',
      inputs: [
        { name: 'Микрофон', muted: false, level: r1(wave(t, 1.3, 0.05, 0.8)) },
        { name: 'Звук рабочего стола', muted: false, level: r1(wave(t, 2.1, 0.2, 0.6)) },
        { name: 'Discord', muted: true, level: 0 },
      ],
    };
  }
  if (want.notify) {
    // a new message every 45 s (at night the panel lifts the brightness for a moment)
    const k = Math.floor(t / 45);
    s.notify = {
      access: 'allowed',
      items: [
        { id: 'n' + k, app: 'TelegramDesktop', appName: 'Telegram', icon: '/icons/telegram.png', time: k * 45,
          title: 'Алексей', text: 'Созвон в 19:00 в силе?', count: 1 },
        { id: 'discord-1', app: 'Discord', appName: 'Discord', icon: '/icons/discord.png', time: t - 720,
          title: '#общий', text: 'Мария: выложила запись вчерашнего стрима', count: 3 },
        { id: 'outlook-1', app: 'Microsoft.Office.OUTLOOK.EXE.15', appName: 'Outlook', time: t - 3900, count: 2 },
        { id: 'store-1', app: 'Microsoft.WindowsStore', appName: 'Microsoft Store', time: t - 86400,
          title: 'Обновления установлены', text: 'Обновлено приложений: 4', count: 1 },
      ],
    };
  }
  if (want.alerts) {
    const items = [];
    if (scene === 'alarm') items.push({ id: 'server:old', kind: 'server', target: 'old', name: 'Старый', level: 'bad', since: t - 180, acked: false });
    if (scene === 'hot') items.push({ id: 'gpu:gpu', kind: 'temp', target: 'gpu', name: 'RTX', level: 'warn', value: 91, limit: 88, since: t - 40, acked: false });
    if (scene === 'alarm') items.push({ id: 'disk:D:', kind: 'disk', target: 'D:', name: 'D:', level: 'warn', value: 96.4, limit: 95, since: t - 3000, acked: true });
    s.alerts = { items, quiet: scene === 'sleep' };
  }
  if (want.status) {
    s.status = [
      { id: 'router', title: 'Роутер', state: 'ok', value: '12 мс', text: 'Wi-Fi и интернет в норме', ts: t - 40, ttl: 600 },
      { id: 'backup', title: 'Копия дисков', state: 'warn', value: '3 дня', text: 'Последняя копия в воскресенье', ts: t - 900, ttl: 86400 },
      { id: 'nas', title: 'Хранилище', state: 'bad', value: '41 °C', text: 'Диск 2: ошибки чтения', ts: t - 60, ttl: 3600 },
      { id: 'printer', title: 'Принтер', state: 'stale', ts: t - 90000, ttl: 3600 },
    ];
  }
  if (want.ramTop) s.ramTop = [{ name: 'chrome', bytes: 4.1 * GB }, { name: 'game', bytes: 3.2 * GB }, { name: 'devenv', bytes: 1.6 * GB }];
  if (want.system) s.system = { boot: t - 268000, reason: { kind: 'planned', process: 'TrustedInstaller.exe', time: t - 268060 }, pending: true };
  if (want.call) {
    const on = scene ? scene === 'call' : Math.floor(t / 60) % 2 === 0;
    s.call = on ? { active: true, apps: [{ name: 'Zoom', since: Math.floor(t / 60) * 60 - 754 }] } : { active: false, apps: [] };
  }
  if (want.game) s.game = { active: true, name: 'Half Moon', exe: 'halfmoon.exe', since: t - 4521 };
  if (want.calendar) {
    const day = Math.floor(t / 86400) * 86400;
    s.calendar = {
      items: [
        { title: 'Созвон с командой', start: t - 900, end: t + 1800, allDay: false, source: 'Личный' },
        { title: 'Забрать посылку', start: t + 9000, end: t + 10800, allDay: false, source: 'Личный', location: 'Пункт выдачи' },
        { title: 'День рождения мамы', start: day + 86400, end: day + 172800, allDay: true, source: 'Семья' },
        { title: '', start: t + 90000, end: t + 93600, allDay: false, source: 'Личный' },
      ],
    };
  }
  if (want.github) {
    s.github = [
      { repo: 'Ven4ru/Ven4Docking', ci: { status: 'completed', conclusion: 'success', name: 'build', branch: 'main', time: t - 5400 }, release: { tag: 'v1.2.0', time: t - 86400 } },
      { repo: 'Ven4ru/Ven4Tools', ci: { status: 'in_progress', conclusion: '', name: 'build', branch: 'dev', time: t - 60 }, release: { tag: 'v4.9.1', time: t - 400000 } },
    ];
  }
  if (want.youtube) s.youtube = [{ channel: 'UCdemodemodemodemodemo01', author: 'Ven4Tools', title: 'Как за минуту собрать новый ПК', published: t - 172800, views: 1843 }];
  if (want.qr) s.qr = { text: 'https://ven4tools.ru', ts: t };
  if (want.camera) {
    // ?mood=camera — filming, ?mood=camask — the PC asks (screenshots); otherwise off
    s.camera = scene === 'camera' ? { state: 'on', request: null, fps: 30 }
      : scene === 'camask' ? { state: 'asking', request: { id: 'demo', quality: '720p30', camera: 'front' } }
        : { state: 'off', request: null };
  }
  if (want.running) s.running = forApps(layout);
  return s;
}
