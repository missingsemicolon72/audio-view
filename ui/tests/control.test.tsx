import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import { CalibrationHint } from "../src/control/CalibrationHint";
import { DelayControl } from "../src/control/DelayControl";
import {
  describeDelay,
  formatDelay,
  SELF_TEST_VALUES,
  snapDelay,
  type DelayRange,
} from "../src/control/delay-model";
import type { FeatureFrame } from "../src/shared/FeatureFrame";
import { JitterBuffer } from "../src/renderer/feature-source";

const range: DelayRange = { min: 0, max: 500, step: 5 };

describe("snapDelay", () => {
  it("rounds to the step and clamps into the range", () => {
    expect(snapDelay(0, range)).toBe(0);
    expect(snapDelay(122, range)).toBe(120);
    expect(snapDelay(123, range)).toBe(125);
    expect(snapDelay(500, range)).toBe(500);
    expect(snapDelay(-40, range)).toBe(0);
    expect(snapDelay(9999, range)).toBe(500);
  });

  it("falls back to the minimum for values that are not numbers", () => {
    expect(snapDelay(Number.NaN, range)).toBe(0);
    expect(snapDelay(Number.POSITIVE_INFINITY, range)).toBe(0);
  });

  it("never returns a value above the maximum, even if the step does not divide the range", () => {
    expect(snapDelay(499, { min: 0, max: 500, step: 30 })).toBe(500);
    expect(snapDelay(500, { min: 0, max: 499, step: 30 })).toBe(499);
  });

  it("keeps the self-test values on the slider's grid", () => {
    for (const value of SELF_TEST_VALUES) expect(snapDelay(value, range)).toBe(value);
  });
});

describe("delay text", () => {
  it("formats and describes the setting", () => {
    expect(formatDelay(120)).toBe("120 ms");
    expect(formatDelay(119.6)).toBe("120 ms");
    expect(describeDelay(0)).toBe("no delay");
    expect(describeDelay(150)).toBe("picture held back 150 ms");
  });
});

describe("DelayControl", () => {
  const html = (value: number): string =>
    renderToStaticMarkup(
      <DelayControl
        value={value}
        range={range}
        onChange={() => undefined}
        onReset={() => undefined}
      />,
    );

  it("renders a labelled slider over the whole range with the current value", () => {
    const markup = html(120);
    expect(markup).toContain('type="range"');
    expect(markup).toContain('min="0"');
    expect(markup).toContain('max="500"');
    expect(markup).toContain('step="5"');
    expect(markup).toContain('value="120"');
    expect(markup).toContain('for="visual-delay"');
    expect(markup).toContain("120 ms");
    expect(markup).toContain('aria-valuetext="picture held back 120 ms"');
  });

  it("disables the reset button when the delay is already 0", () => {
    expect(html(0)).toMatch(/<button[^>]*disabled/);
    expect(html(5)).not.toMatch(/<button[^>]*disabled/);
  });

  it("uses no inline styles, which the page's CSP would block", () => {
    expect(html(50)).not.toContain("style=");
  });
});

describe("CalibrationHint", () => {
  it("tells the user what to do and how often the thump plays", () => {
    const markup = renderToStaticMarkup(<CalibrationHint periodS={1} />);
    expect(markup).toContain("Calibration is on");
    expect(markup).toContain("every 1 s");
    expect(markup).toContain("raise the delay");
    expect(markup).not.toContain("style=");
  });
});

describe("visual delay in the jitter buffer", () => {
  it("makes the shown frame older by exactly the delay", () => {
    const period = 1000 / 60;
    const frame = (seq: number): FeatureFrame => ({
      schemaVersion: 1,
      t: (seq * period) / 1000,
      seq,
      level: { rms: 0, peak: 0, silent: false },
      bands: [0, 0, 0, 0, 0, 0],
      spectrum: [],
    });
    const buffer = new JitterBuffer({ capacity: 64, holdMs: 15, staleMs: 250 });
    for (let seq = 0; seq < 60; seq++) buffer.push(frame(seq), 1000 + seq * period + 4);
    const meanAge = (): number => {
      let sum = 0;
      let count = 0;
      for (let now = 1300; now < 1700; now += 1) {
        const shown = buffer.frameAt(now);
        const age = shown === null ? null : buffer.ageMs(shown, now);
        if (age !== null) {
          sum += age;
          count += 1;
        }
      }
      return sum / count;
    };
    const base = meanAge();
    buffer.delayMs = 250;
    const delayed = meanAge();
    expect(delayed - base).toBeCloseTo(250, 0);
    expect(base).toBeGreaterThan(15); // at least the hold-back
    expect(base).toBeLessThan(15 + period + 1);
  });
});
