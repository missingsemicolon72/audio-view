import fragmentSource from "./shaders/overlay.frag.glsl?raw";
import vertexSource from "./shaders/overlay.vert.glsl?raw";

export interface GlInfo {
  /** GPU name as the browser reports it. */
  renderer: string;
  /** Whether the context really is premultiplied-alpha, as requested. */
  premultipliedAlpha: boolean;
}

export interface OverlayRenderer {
  readonly info: GlInfo;
  /** Matches the canvas pixel buffer to its on-screen size. Returns true if it changed. */
  resize(): boolean;
  /** Draws one frame of the test pattern. */
  render(timeSeconds: number): void;
}

/** Spike S1 GPU diagnostics, set from the shell's command line. */
export interface RenderOptions {
  /** Clear to transparent every frame and draw nothing. */
  blank: boolean;
  /** Canvas buffer size relative to device pixels (0.1 to 1); the browser scales it up. */
  scale: number;
}

export const DEFAULT_RENDER_OPTIONS: RenderOptions = { blank: false, scale: 1 };

function compile(gl: WebGL2RenderingContext, type: number, source: string): WebGLShader {
  const shader = gl.createShader(type);
  if (shader === null) throw new Error("could not create a shader");
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (gl.getShaderParameter(shader, gl.COMPILE_STATUS) !== true) {
    const log = gl.getShaderInfoLog(shader) ?? "(no log)";
    gl.deleteShader(shader);
    throw new Error(`shader compile failed: ${log}`);
  }
  return shader;
}

function link(gl: WebGL2RenderingContext): WebGLProgram {
  const program = gl.createProgram();
  gl.attachShader(program, compile(gl, gl.VERTEX_SHADER, vertexSource));
  gl.attachShader(program, compile(gl, gl.FRAGMENT_SHADER, fragmentSource));
  gl.linkProgram(program);
  if (gl.getProgramParameter(program, gl.LINK_STATUS) !== true) {
    throw new Error(`program link failed: ${gl.getProgramInfoLog(program) ?? "(no log)"}`);
  }
  return program;
}

/** Creates the S1 test-pattern renderer on a canvas with a transparent, premultiplied context. */
export function createOverlayRenderer(
  canvas: HTMLCanvasElement,
  options: RenderOptions = DEFAULT_RENDER_OPTIONS,
): OverlayRenderer {
  const gl = canvas.getContext("webgl2", {
    alpha: true,
    premultipliedAlpha: true,
    antialias: false,
    depth: false,
    stencil: false,
    powerPreference: "low-power",
  });
  if (gl === null) throw new Error("WebGL2 is not available in this webview");

  const program = link(gl);
  gl.useProgram(program);
  const resolution = gl.getUniformLocation(program, "u_resolution");
  const time = gl.getUniformLocation(program, "u_time");
  const scale = gl.getUniformLocation(program, "u_scale");
  gl.clearColor(0, 0, 0, 0);

  const debugInfo = gl.getExtension("WEBGL_debug_renderer_info");
  const renderer =
    debugInfo === null
      ? String(gl.getParameter(gl.RENDERER))
      : String(gl.getParameter(debugInfo.UNMASKED_RENDERER_WEBGL));
  const info: GlInfo = {
    renderer,
    premultipliedAlpha: gl.getContextAttributes()?.premultipliedAlpha ?? false,
  };

  return {
    info,
    resize() {
      const ratio = window.devicePixelRatio * options.scale;
      const width = Math.max(1, Math.round(canvas.clientWidth * ratio));
      const height = Math.max(1, Math.round(canvas.clientHeight * ratio));
      if (canvas.width === width && canvas.height === height) return false;
      canvas.width = width;
      canvas.height = height;
      gl.viewport(0, 0, width, height);
      return true;
    },
    render(timeSeconds) {
      gl.clear(gl.COLOR_BUFFER_BIT);
      if (options.blank) return;
      gl.uniform2f(resolution, canvas.width, canvas.height);
      gl.uniform1f(time, timeSeconds);
      // Canvas pixels per CSS pixel, so the pattern keeps its CSS size at any render scale.
      gl.uniform1f(scale, window.devicePixelRatio * options.scale);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    },
  };
}
