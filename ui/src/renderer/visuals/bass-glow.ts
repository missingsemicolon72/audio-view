import fragmentSource from "../shaders/bass-glow.frag.glsl?raw";
import vertexSource from "../shaders/overlay.vert.glsl?raw";
import { linkProgram } from "../gl";
import type { Visual } from "../visual";
import { BASS_GLOW_PARAMS, BassGlowModel } from "./bass-glow-model";

/** Palette (straight RGB): violet when faint, hot pink at full glow. Becomes a parameter when
 * the control window can edit colours. */
const COLOR_LOW: readonly [number, number, number] = [0.35, 0.15, 1.0];
const COLOR_HIGH: readonly [number, number, number] = [1.0, 0.3, 0.65];

/** The bass-reactive visual (§7.1, visual 1): kick pulses over a swell with the bass. */
export function createBassGlow(enforceFlashLimit = true): Visual {
  const model = new BassGlowModel(undefined, undefined, enforceFlashLimit);
  let program: WebGLProgram | null = null;
  let uniforms: Record<string, WebGLUniformLocation | null> = {};
  let width = 1;
  let height = 1;
  let timeS = 0;

  return {
    name: "bass",
    params: BASS_GLOW_PARAMS,
    init(gl) {
      const linked = linkProgram(gl, vertexSource, fragmentSource);
      program = linked;
      const names = [
        "u_resolution",
        "u_time",
        "u_glow",
        "u_max_alpha",
        "u_height",
        "u_rest_height",
        "u_wave",
        "u_color_low",
        "u_color_high",
      ];
      uniforms = Object.fromEntries(names.map((n) => [n, gl.getUniformLocation(linked, n)]));
    },
    resize(w, h) {
      width = w;
      height = h;
    },
    update(_dt, nowS, semantics) {
      timeS = nowS;
      model.update(nowS, semantics);
    },
    render(gl) {
      gl.clear(gl.COLOR_BUFFER_BIT);
      const glow = model.currentGlow();
      // Nothing to draw: skip the GPU work entirely while silent (G18).
      if (glow <= 0 || program === null) return;
      const p = model.params;
      const u = (name: string): WebGLUniformLocation | null => uniforms[name] ?? null;
      gl.useProgram(program);
      gl.uniform2f(u("u_resolution"), width, height);
      gl.uniform1f(u("u_time"), timeS);
      gl.uniform1f(u("u_glow"), glow);
      gl.uniform1f(u("u_max_alpha"), p.maxAlpha);
      gl.uniform1f(u("u_height"), p.height);
      gl.uniform1f(u("u_rest_height"), p.restHeight);
      gl.uniform1f(u("u_wave"), p.wave);
      gl.uniform3f(u("u_color_low"), ...COLOR_LOW);
      gl.uniform3f(u("u_color_high"), ...COLOR_HIGH);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    },
    dispose(gl) {
      if (program !== null) gl.deleteProgram(program);
      program = null;
    },
    status: () => model.status(),
  };
}
