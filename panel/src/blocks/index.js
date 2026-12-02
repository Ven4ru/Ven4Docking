// Block registry: type → module with render(el, opts, ctx) → {update(state, errors), resize?(w, h), destroy?()}.
// `req` is the name (or names) for /api/v1/state?blocks=… (null: the block needs no PC data), or a function
// (opts, layout) → name | null when it depends on the block's settings (keys: audio only for mic / audioOut).
// `live`: redrawn on every answer (graphs move even when the value stays); `weather`: shows the age of the weather.
import * as clock from './clock.js';
import * as weather from './weather.js';
import * as cpu from './cpu.js';
import * as gpu from './gpu.js';
import * as ram from './ram.js';
import * as disks from './disks.js';
import * as net from './net.js';
import * as ai from './ai.js';
import * as apps from './apps.js';
import * as media from './media.js';
import * as servers from './servers.js';
import * as phone from './phone.js';
import * as power from './power.js';
import * as keys from './keys.js';
import * as mixer from './mixer.js';
import * as obs from './obs.js';
import * as notify from './notify.js';
import * as status from './status.js';
import * as system from './system.js';
import * as alerts from './alerts.js';
import * as call from './call.js';
import * as venchik from './venchik.js';
import * as timer from './timer.js';
import * as guest from './guest.js';
import * as calendar from './calendar.js';
import * as github from './github.js';
import * as youtube from './youtube.js';
import * as game from './game.js';
import * as qr from './qr.js';
import * as camera from './camera.js';

export const BLOCKS = {
  clock: { mod: clock, req: null, weather: true },
  weather: { mod: weather, req: null, weather: true },
  cpu: { mod: cpu, req: 'cpu' },
  gpu: { mod: gpu, req: 'gpu', live: true },
  ram: { mod: ram, req: (o) => (o.top ? ['ram', 'ramTop'] : 'ram') },
  disks: { mod: disks, req: 'disks' },
  net: { mod: net, req: 'net', live: true },
  ai: { mod: ai, req: 'ai' },
  apps: { mod: apps, req: null },
  media: { mod: media, req: 'media' },
  servers: { mod: servers, req: 'servers' },
  phone: { mod: phone, req: null },
  power: { mod: power, req: null },
  keys: { mod: keys, req: keys.req },
  mixer: { mod: mixer, req: 'audio' },
  obs: { mod: obs, req: 'obs' },
  notify: { mod: notify, req: 'notify', live: true },
  status: { mod: status, req: 'status' },
  system: { mod: system, req: 'system' },
  alerts: { mod: alerts, req: 'alerts' },
  call: { mod: call, req: ['call', 'audio'] },
  venchik: { mod: venchik, req: 'alerts', live: true },
  timer: { mod: timer, req: null },
  guest: { mod: guest, req: null },
  calendar: { mod: calendar, req: 'calendar' },
  github: { mod: github, req: 'github' },
  youtube: { mod: youtube, req: 'youtube' },
  game: { mod: game, req: ['game', 'cpu', 'gpu'] },
  qr: { mod: qr, req: 'qr' },
  // 1.3: the phone camera for the PC (optional module of the launcher); the frame and the question are in ../camera.js
  camera: { mod: camera, req: 'camera' },
};

/** The keys a block needs with these settings. */
export function reqOf(def, opts, layout) {
  const r = typeof def.req === 'function' ? def.req(opts || {}, layout || {}) : def.req;
  return r == null ? [] : Array.isArray(r) ? r : [r];
}
