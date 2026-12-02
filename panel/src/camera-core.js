// Camera (1.3) without a page: what the block, the frame and the question show for the bridge answers
// (DockAndroid.cameraModule / cameraState) and the agent's `camera` key. Tested by node --test.
import { T } from './i18n.js';

export const NOT_INSTALLED = 'Модуль камеры не установлен (Ven4Docking на ПК → Модули)';
/** The question «Включить камеру для ПК?» waits this long; no answer is «no». */
export const ASK_MS = 15000;

/** JSON from the bridge → object; null for "", garbage or an old launcher. */
export function parseJson(text) {
  if (!text) return null;
  try {
    const v = JSON.parse(text);
    return v && typeof v === 'object' ? v : null;
  } catch (e) { return null; }
}

/** Is this phone's camera filming (or opening)? The frame is shown from the first moment. */
export function filming(local) {
  return !!local && (local.state === 'on' || local.state === 'starting');
}

/** The PC asks to switch the camera on and nobody has answered this request yet. */
export function askOf(cam, answered, local) {
  const r = cam && cam.request;
  if (!r || r.id == null || filming(local)) return null;
  return answered && answered[r.id] ? null : r;
}

/**
 * The block: {text, aux, button: 'start' | 'stop' | null, cls}.
 * o: {demo, bridge (launcher with the camera bridge), module, local, agent (state.camera),
 *     err (errors.camera), allowed (layout.camera != null), guest}
 */
export function blockView(o) {
  const local = o.local;
  const agent = o.agent;
  if (!o.demo && !o.bridge) return { text: T('Только в лаунчере Ven4Docking'), aux: '', button: null, cls: 'off' };
  if (!o.demo && (!o.module || !o.module.installed)) return { text: T(NOT_INSTALLED), aux: '', button: null, cls: 'off' };
  const btn = (b) => (o.guest ? null : b);
  if (filming(local) || (o.demo && agent && agent.state === 'on')) {
    const on = (local && local.state === 'on') || (o.demo && agent && agent.state === 'on');
    const fps = local && local.fps != null ? local.fps : agent && agent.fps;
    return { text: on ? T('Идёт съёмка') : T('Включается…'), aux: on && fps ? fps + T(' к/с') : '', button: 'stop', cls: 'on' };
  }
  if (agent == null) {
    if (o.err) return { text: T(String(o.err)), aux: '', button: null, cls: 'off' };
    return { text: o.allowed === false ? T('Камера не разрешена для этого телефона') : T('Нет данных от ПК'), aux: '', button: null, cls: 'off' };
  }
  if (agent.state === 'asking') return { text: T('Ждёт ответа на телефоне'), aux: '', button: btn('start'), cls: 'ask' };
  if (agent.state === 'on') return { text: T('Камера ПК занята другим телефоном'), aux: '', button: null, cls: 'off' };
  if (local && local.error) {
    return { text: (local.state === 'error' ? T('Не включилась: ') : T('Выключена: ')) + T(String(local.error)), aux: '', button: btn('start'), cls: local.state === 'error' ? 'fail' : 'off' };
  }
  return { text: T('Выключена'), aux: '', button: btn('start'), cls: 'off' };
}

/** Reason for a failed POST /api/v1/camera/start. */
export function startError(e) {
  const s = e && e.status;
  const why = e && e.body && e.body.error;
  // a public network not confirmed on the PC (spec 1.3 §8): the editor asks «Это ваша сеть?»
  if (s === 403 && why === 'network not confirmed') return T('Сеть не подтверждена: ответьте на ПК в редакторе, ваша ли это сеть');
  if (s === 403 && why === 'network unknown') return T('ПК не определил сеть');
  if (s === 403) return T('Камера не разрешена для этого телефона');
  if (s === 409) return T('На ПК уже работает камера');
  if (s === 404) return T('На ПК не установлен модуль камеры');
  return T('Не вышло');
}
