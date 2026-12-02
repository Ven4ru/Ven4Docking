// How old the data of a key may be before its block says so (spec 1.2 §9): a number that stopped is worse
// than an empty place.

const MIN = 60;
const LIMITS = {
  disks: 75, system: 15 * MIN, calendar: 40 * MIN, github: 40 * MIN, youtube: 2 * 60 * MIN, weather: 45 * MIN, qr: 0, servers: 0, running: 0,
};
const USUAL = 15;

/** Seconds for a key; 0 — the key has no age of its own. */
export function limitOf(key) { return Object.prototype.hasOwnProperty.call(LIMITS, key) ? LIMITS[key] : USUAL; }

/** Ages the agent reported, growing with the phone's clock until the next answer. */
export function createAges() {
  const base = {}; // key → {age, at}
  return {
    put(ages, now) {
      Object.keys(ages || {}).forEach((k) => { base[k] = { age: +ages[k] || 0, at: now }; });
    },
    /** Age in seconds, null when unknown. */
    get(key, now) {
      const b = base[key];
      return b ? b.age + Math.max(0, now - b.at) / 1000 : null;
    },
    /** The age to show, or null while it is within the limit. */
    stale(key, now) {
      const lim = limitOf(key), a = this.get(key, now);
      return lim && a != null && a > lim ? a : null;
    },
    clear() { Object.keys(base).forEach((k) => { delete base[k]; }); },
  };
}
