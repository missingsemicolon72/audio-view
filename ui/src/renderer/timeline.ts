import type { FeatureFrame } from "../shared/FeatureFrame";

/**
 * A synthetic, deterministic test timeline (§11.1: synthetic ground truth): silence, then kick
 * drums at a fixed tempo, then silence again. Used in browser dev mode and with
 * `--source timeline`, so the bass visual can be checked without any audio.
 *
 * These numbers describe test input, not tunables of the analysis or the visuals.
 */
export const KICK_TIMELINE = {
  frameRateHz: 60,
  silenceBeforeS: 2,
  kicksS: 4,
  silenceAfterS: 2,
  bpm: 120,
  /** Sub and bass band level at the moment of a kick, normalized 0-1. */
  kickPeak: 0.9,
  /** Sub and bass band level between kicks. */
  kickFloor: 0.1,
  /** How fast a kick fades, seconds (exponential time constant). */
  kickDecayS: 0.12,
  /** Level of the other bands while the kicks play. */
  otherBands: 0.2,
  rms: 0.1,
} as const;

const BAND_COUNT = 6;
const SPECTRUM_BINS = 64;

/** Total length of {@link kickTimeline}, seconds. */
export function kickTimelineDuration(): number {
  const k = KICK_TIMELINE;
  return k.silenceBeforeS + k.kicksS + k.silenceAfterS;
}

function frameAt(seq: number, t: number, bass: number | null): FeatureFrame {
  const k = KICK_TIMELINE;
  if (bass === null) {
    return {
      schemaVersion: 1,
      t,
      seq,
      level: { rms: 0, peak: 0, silent: true },
      bands: new Array<number>(BAND_COUNT).fill(0),
      spectrum: new Array<number>(SPECTRUM_BINS).fill(0),
    };
  }
  const bands = [bass, bass, k.otherBands, k.otherBands, k.otherBands, k.otherBands];
  return {
    schemaVersion: 1,
    t,
    seq,
    level: { rms: k.rms, peak: Math.min(1, 2 * k.rms + bass / 2), silent: false },
    bands,
    spectrum: Array.from({ length: SPECTRUM_BINS }, (_, i) =>
      i < SPECTRUM_BINS / 8 ? bass : k.otherBands,
    ),
  };
}

/** The frames of the kick timeline at {@link KICK_TIMELINE}.frameRateHz, `t` from 0. */
export function kickTimeline(): FeatureFrame[] {
  const k = KICK_TIMELINE;
  const beatS = 60 / k.bpm;
  const count = Math.round(kickTimelineDuration() * k.frameRateHz);
  const frames: FeatureFrame[] = [];
  for (let seq = 0; seq < count; seq++) {
    const t = seq / k.frameRateHz;
    const intoKicks = t - k.silenceBeforeS;
    if (intoKicks < 0 || intoKicks >= k.kicksS) {
      frames.push(frameAt(seq, t, null));
      continue;
    }
    const sinceBeat = intoKicks % beatS;
    const bass = k.kickFloor + (k.kickPeak - k.kickFloor) * Math.exp(-sinceBeat / k.kickDecayS);
    frames.push(frameAt(seq, t, bass));
  }
  return frames;
}
