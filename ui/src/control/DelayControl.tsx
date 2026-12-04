import type { ChangeEvent, Ref } from "react";
import { describeDelay, formatDelay, type DelayRange } from "./delay-model";

interface Props {
  value: number;
  range: DelayRange;
  /** Called with the raw slider value while it moves. */
  onChange: (event: ChangeEvent<HTMLInputElement>) => void;
  onReset: () => void;
  sliderRef?: Ref<HTMLInputElement>;
}

/** The visual-delay slider (§4.4). Purely presentational: the state lives in `ControlApp`. */
export function DelayControl({ value, range, onChange, onReset, sliderRef }: Props) {
  return (
    <section className="control">
      <div className="control-head">
        <label htmlFor="visual-delay">Visual delay</label>
        <output htmlFor="visual-delay" className="value">
          {formatDelay(value)}
        </output>
      </div>
      <input
        id="visual-delay"
        ref={sliderRef}
        type="range"
        min={range.min}
        max={range.max}
        step={range.step}
        value={value}
        aria-valuetext={describeDelay(value)}
        onChange={onChange}
      />
      <div className="scale" aria-hidden="true">
        <span>{range.min} ms</span>
        <span>{range.max} ms</span>
      </div>
      <p className="hint">
        Holds the picture back so it lines up with sound that reaches your ears late. Wired
        speakers: 0 ms. Bluetooth: often 100 to 200 ms. It applies live, to live audio.
      </p>
      <button type="button" onClick={onReset} disabled={value === range.min}>
        Reset to {formatDelay(range.min)}
      </button>
    </section>
  );
}
