import { useEffect, useRef, useState, type ChangeEvent } from "react";
import { CalibrationHint } from "./CalibrationHint";
import { DelayControl } from "./DelayControl";
import { SELF_TEST_INTERVAL_MS, SELF_TEST_VALUES, snapDelay, type DelayRange } from "./delay-model";
import { sweepSlider } from "./self-test";
import { getControlState, setVisualDelay, type ControlState } from "./shell";

function rangeOf(state: ControlState): DelayRange {
  return { min: 0, max: state.maxVisualDelayMs, step: state.visualDelayStepMs };
}

/** The control window (§7.2). In M1 it has one control, the visual delay. */
export function ControlApp() {
  const [state, setState] = useState<ControlState | null>(null);
  const [delay, setDelay] = useState(0);
  const [error, setError] = useState<string | null>(null);
  const slider = useRef<HTMLInputElement>(null);

  useEffect(() => {
    getControlState()
      .then((loaded) => {
        setState(loaded);
        setDelay(loaded.visualDelayMs);
      })
      .catch((e: unknown) => setError(String(e)));
  }, []);

  // Self-test: move the slider by itself, through a real input event (see self-test.ts).
  useEffect(() => {
    if (state?.delaySelfTest !== true || slider.current === null) return;
    return sweepSlider(slider.current, SELF_TEST_VALUES, SELF_TEST_INTERVAL_MS);
  }, [state]);

  const apply = (requested: number): void => {
    if (state === null) return;
    const ms = snapDelay(requested, rangeOf(state));
    setDelay(ms);
    setVisualDelay(ms)
      .then(() => setError(null))
      .catch((e: unknown) => setError(String(e)));
  };

  return (
    <main>
      <h1>AudioView controls</h1>
      {state?.calibration == null ? null : <CalibrationHint periodS={state.calibration.periodS} />}
      {state === null ? null : (
        <DelayControl
          value={delay}
          range={rangeOf(state)}
          sliderRef={slider}
          onChange={(event: ChangeEvent<HTMLInputElement>) => apply(Number(event.target.value))}
          onReset={() => apply(0)}
        />
      )}
      <p className={error === null ? "status" : "status error"} role="status">
        {error ?? (state === null ? "Connecting to AudioView…" : "Connected to the overlay.")}
      </p>
    </main>
  );
}
