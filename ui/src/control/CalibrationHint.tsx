interface Props {
  /** Seconds between thumps. */
  periodS: number;
}

/** Shown above the slider while the calibration click track plays (`--calibrate`). */
export function CalibrationHint({ periodS }: Props) {
  return (
    <section className="calibration" aria-label="Calibration">
      <h2>Calibration is on</h2>
      <p>
        A low thump plays through your default output every {periodS} s, and the overlay glows on
        it. Watch the bottom edge of the screen while you listen, and drag the slider until the glow
        and the thump land together. If the glow comes before the thump, raise the delay. Note the
        value when it looks right.
      </p>
    </section>
  );
}
