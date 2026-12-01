// Short tones through Web Audio: no files, no permissions.
let ac = null;

export function beep(times, hz) {
  try {
    const A = window.AudioContext || window.webkitAudioContext;
    if (!A) return;
    ac = ac || new A();
    if (ac.state === 'suspended' && ac.resume) ac.resume();
    for (let i = 0; i < (times || 1); i++) {
      const t = ac.currentTime + i * 0.28;
      const o = ac.createOscillator(), g = ac.createGain();
      o.frequency.value = hz || 880;
      g.gain.setValueAtTime(0.0001, t);
      g.gain.linearRampToValueAtTime(0.25, t + 0.02);
      g.gain.linearRampToValueAtTime(0.0001, t + 0.2);
      o.connect(g); g.connect(ac.destination);
      o.start(t); o.stop(t + 0.22);
    }
  } catch (e) { /* no sound on this phone */ }
}
