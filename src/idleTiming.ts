export const idleDelayMs = 2 * 60_000;
export const deepSleepIdleMs = 8 * 60_000;
export const shortIdleMinMs = 25_000;
export const shortIdleMaxMs = 45_000;
export const shortIdleTriggerChance = 0.35;
export const shortIdleCooldownMs = 3 * 60_000;

const nightStartsAtHour = 23;
const nightEndsAtHour = 5;

export function sleepWaitMs(inactiveMs: number, localTime: Date): number {
  const deepSleepWait = Math.max(0, deepSleepIdleMs - inactiveMs);
  if (deepSleepWait === 0) return 0;

  const idleWait = Math.max(0, idleDelayMs - inactiveMs);
  const firstEligibleTime = new Date(localTime.getTime() + idleWait);
  const hour = firstEligibleTime.getHours();
  if (hour >= nightStartsAtHour || hour < nightEndsAtHour) return idleWait;

  const tonight = firstEligibleTime.setHours(nightStartsAtHour, 0, 0, 0);
  return Math.min(deepSleepWait, tonight - localTime.getTime());
}
