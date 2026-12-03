/**
 * Moves `current` toward `target`, quickly when rising (attack) and slowly when falling
 * (release). Frame-rate independent: after one time constant it has covered 63% of the
 * distance, however that time was split into frames.
 *
 * @param dt seconds since the last call
 * @param attackS time constant while rising, seconds (0 = jump)
 * @param releaseS time constant while falling, seconds (0 = jump)
 */
export function follow(
  current: number,
  target: number,
  dt: number,
  attackS: number,
  releaseS: number,
): number {
  const tau = target > current ? attackS : releaseS;
  if (tau <= 0 || dt <= 0) return tau <= 0 ? target : current;
  return target + (current - target) * Math.exp(-dt / tau);
}
