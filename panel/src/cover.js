// Album cover: loaded with the phone's token (an <img> cannot send it), kept as object URLs of one track.
import { getBlob } from './api.js';

export function createCovers() {
  let k = null, urls = {}, wait = {};
  function drop() {
    Object.keys(urls).forEach((x) => { try { URL.revokeObjectURL(urls[x]); } catch (e) { /* ignore */ } });
    urls = {}; wait = {};
  }
  return {
    /** cb(url) for the cover of state.media (or cb(null)); blur — the small blurred copy. */
    get(cover, blur, cb) {
      if (!cover || !cover.k) { cb(null); return; }
      if (cover.src) { cb(blur ? cover.blurSrc || cover.src : cover.src); return; } // demo
      if (cover.k !== k) { drop(); k = cover.k; }
      const id = blur ? 'b' : 'c';
      if (urls[id]) { cb(urls[id]); return; }
      if (wait[id]) { wait[id].push(cb); return; }
      const mine = k;
      wait[id] = [cb];
      const done = (url) => {
        if (mine !== k) { if (url) URL.revokeObjectURL(url); return; }
        const list = wait[id] || [];
        delete wait[id];
        if (url) urls[id] = url;
        list.forEach((f) => f(url));
      };
      getBlob('/api/v1/cover?k=' + encodeURIComponent(k) + (blur ? '&blur=1' : '')).then((b) => done(URL.createObjectURL(b)), () => done(null));
    },
    clear() { k = null; drop(); },
  };
}
