import { SUPPORTED_SCHEMA_VERSION } from "../src/renderer/live-frames";
import type { FeatureFrame } from "../src/shared/FeatureFrame";

/** A frame with every field present and quiet defaults; override what a test cares about. */
export function makeFrame(overrides: Partial<FeatureFrame> = {}): FeatureFrame {
  return {
    schemaVersion: SUPPORTED_SCHEMA_VERSION,
    t: 0,
    seq: 0,
    level: { rms: 0, peak: 0, agcGainDb: 0, silent: false },
    bands: [0, 0, 0, 0, 0, 0],
    bandOnset: [0, 0, 0, 0, 0, 0],
    onset: { strength: 0, kick: false, snare: false, hat: false },
    spectrum: new Array<number>(64).fill(0),
    ...overrides,
  };
}
