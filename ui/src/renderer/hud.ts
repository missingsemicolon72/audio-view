export interface Hud {
  setLines(lines: readonly string[]): void;
}

/** A small text box in the top-left corner, legible over any desktop. Ignores the mouse. */
export function createHud(parent: HTMLElement): Hud {
  const element = document.createElement("div");
  element.id = "hud";
  parent.append(element);
  return {
    setLines(lines) {
      element.textContent = lines.join("\n");
    },
  };
}
