/**
 * Self-test (`--delay-self-test`): moves a range input through `values`, one per `intervalMs`
 * (the first after one interval), by setting its value and firing a real `input` event. React's
 * own change handler runs, exactly as for a user dragging the slider, so the whole path from
 * the control window to the overlay is exercised. Returns a function that cancels the rest.
 */
export function sweepSlider(
  input: HTMLInputElement,
  values: readonly number[],
  intervalMs: number,
): () => void {
  // React tracks the value itself, so the native setter is needed for it to see the change.
  const descriptor = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value");
  const timers = values.map((value, i) =>
    window.setTimeout(
      () => {
        descriptor?.set?.call(input, String(value));
        input.dispatchEvent(new Event("input", { bubbles: true }));
      },
      (i + 1) * intervalMs,
    ),
  );
  return () => timers.forEach((timer) => window.clearTimeout(timer));
}
