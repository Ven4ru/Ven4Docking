// Guest mode: chosen block types are covered and their data is not even requested. Kept on the phone.
const KEY = 'v4d.guest';

export function createGuest() {
  let on = false, hide = [];
  try { on = window.localStorage.getItem(KEY) === '1'; } catch (e) { /* no storage */ }
  return {
    on: () => on,
    configure(list) { hide = Array.isArray(list) ? list : []; },
    hides: (type) => on && hide.indexOf(type) >= 0,
    set(v) {
      on = !!v;
      try { window.localStorage.setItem(KEY, on ? '1' : '0'); } catch (e) { /* lives until a reload */ }
    },
  };
}
