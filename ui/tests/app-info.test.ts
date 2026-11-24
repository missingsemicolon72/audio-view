import { describe, expect, it } from "vitest";
import { APP_NAME } from "../src/renderer/app-info";

// Proves the Vitest + TypeScript pipeline runs. Real renderer tests start in M1/M2.
describe("app-info", () => {
  it("uses the project name", () => {
    expect(APP_NAME).toBe("AudioView");
  });
});
