// Venchik's face = the face of the alerts (spec 1.2 §9), not a separate system.

/** env: {items: alerts, quiet, offline, night, call, playing} → sleep | alarm | hot | call | happy | calm */
export function moodOf(env) {
  if (env.offline) return 'sleep';
  const open = (env.items || []).filter((a) => !a.acked);
  if (!env.quiet && open.some((a) => a.level === 'bad')) return 'alarm';
  if ((env.items || []).some((a) => a.kind === 'temp')) return 'hot';
  if (env.night || env.quiet) return 'sleep';
  if (env.call) return 'call';
  if (env.playing && !open.length) return 'happy';
  return 'calm';
}
