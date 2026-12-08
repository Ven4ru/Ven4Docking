// Monitor (1.4): the «Стать монитором» button in the top strip of the panel. Shown while the agent says the phone
// can be the PC's second screen (state.monitor.available — USB cable, driver, module, not blocked) and the mode is
// off. A tap → POST /api/v1/monitor/start → «Включаю…» until the launcher switches to the monitor screen
// (the agent starts it over adb). 409 / 412 — a plate with the reason.
import { h } from './util.js';
import { T } from './i18n.js';
import { buttonView, startError, STARTING_MS } from './monitor-core.js';

const NOTE_MS = 6000;

/** deps: {demo, post(path, body) → Promise} */
export function createMonitor(deps) {
  let mon;
  let startingSince = 0;
  let noteTimer = null, startTimer = null;

  const bar = h('div', null);
  bar.id = 'monbar';
  const btn = h('span', 'monbtn', T('Стать монитором'));
  btn.setAttribute('role', 'button');
  const note = h('div', 'note');
  bar.appendChild(btn);
  bar.appendChild(note);
  document.body.appendChild(bar);

  function render() {
    const v = buttonView(mon, startingSince, Date.now());
    if (btn.textContent !== v.text && v.text) btn.textContent = v.text;
    btn.className = 'monbtn' + (v.busy ? ' busy' : '') + (v.show ? '' : ' off');
    bar.className = v.show || note.textContent ? 'on' : '';
  }

  function showNote(text) {
    note.textContent = text;
    clearTimeout(noteTimer);
    noteTimer = setTimeout(() => { note.textContent = ''; render(); }, NOTE_MS);
    render();
  }

  btn.addEventListener('click', () => {
    if (startingSince || !mon || !mon.available || mon.active) return;
    startingSince = Date.now();
    note.textContent = '';
    render();
    clearTimeout(startTimer);
    // no switch to the monitor screen in time: the button comes back
    startTimer = setTimeout(() => { startingSince = 0; render(); }, STARTING_MS);
    if (deps.demo) return;
    deps.post('/api/v1/monitor/start', {}).then(() => { /* 202: the launcher takes over */ }, (e) => {
      startingSince = 0;
      clearTimeout(startTimer);
      showNote(startError(e));
    });
  });

  return {
    /** A new state from the agent. */
    update(state) {
      const next = state ? state.monitor : undefined;
      // the mode went on (or the agent reports a failure of the start): «Включаю…» is over
      if (next && (next.active || (startingSince && next.error))) { startingSince = 0; clearTimeout(startTimer); }
      if (next && next.error && next.error !== (mon && mon.error)) showNote(T('Не удалось включить монитор: ') + String(next.error));
      mon = next;
      render();
    },
  };
}
