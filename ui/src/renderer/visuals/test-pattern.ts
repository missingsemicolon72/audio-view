import fragmentSource from "../shaders/overlay.frag.glsl?raw";
import vertexSource from "../shaders/overlay.vert.glsl?raw";
import { linkProgram } from "../gl";
import type { Visual } from "../visual";

/** The spike S1 test pattern (`--render pattern`): ignores audio. */
export function createTestPattern(): Visual {
  let program: WebGLProgram | null = null;
  let resolution: WebGLUniformLocation | null = null;
  let time: WebGLUniformLocation | null = null;
  let scale: WebGLUniformLocation | null = null;
  let width = 1;
  let height = 1;
  let pixelsPerCss = 1;
  let timeS = 0;

  return {
    name: "pattern",
    params: [],
    init(gl) {
      program = linkProgram(gl, vertexSource, fragmentSource);
      resolution = gl.getUniformLocation(program, "u_resolution");
      time = gl.getUniformLocation(program, "u_time");
      scale = gl.getUniformLocation(program, "u_scale");
    },
    resize(w, h, dpr) {
      width = w;
      height = h;
      pixelsPerCss = dpr;
    },
    update(_dt, nowS) {
      timeS = nowS;
    },
    render(gl) {
      gl.clear(gl.COLOR_BUFFER_BIT);
      if (program === null) return;
      gl.useProgram(program);
      gl.uniform2f(resolution, width, height);
      gl.uniform1f(time, timeS);
      // Canvas pixels per CSS pixel, so the pattern keeps its CSS size at any render scale.
      gl.uniform1f(scale, pixelsPerCss);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    },
    dispose(gl) {
      if (program !== null) gl.deleteProgram(program);
      program = null;
    },
    status: () => ({}),
  };
}

/** Clears to transparent and draws nothing (`--render blank`, GPU diagnostic from S1). */
export function createBlank(): Visual {
  return {
    name: "blank",
    params: [],
    init() {},
    resize() {},
    update() {},
    render(gl) {
      gl.clear(gl.COLOR_BUFFER_BIT);
    },
    dispose() {},
    status: () => ({}),
  };
}
