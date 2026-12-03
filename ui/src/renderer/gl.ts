export interface GlInfo {
  /** GPU name as the browser reports it. */
  renderer: string;
  /** Whether the context really is premultiplied-alpha, as requested. */
  premultipliedAlpha: boolean;
}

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

/** Compiles and links a shader program; throws with the compiler log on failure. */
export function linkProgram(
  gl: WebGL2RenderingContext,
  vertexSource: string,
  fragmentSource: string,
): WebGLProgram {
  const program = gl.createProgram();
  gl.attachShader(program, compile(gl, gl.VERTEX_SHADER, vertexSource));
  gl.attachShader(program, compile(gl, gl.FRAGMENT_SHADER, fragmentSource));
  gl.linkProgram(program);
  if (gl.getProgramParameter(program, gl.LINK_STATUS) !== true) {
    throw new Error(`program link failed: ${gl.getProgramInfoLog(program) ?? "(no log)"}`);
  }
  return program;
}

/** A WebGL2 context for the overlay: transparent, premultiplied alpha (§7.1), cleared to
 * fully transparent. */
export function createGlContext(canvas: HTMLCanvasElement): {
  gl: WebGL2RenderingContext;
  info: GlInfo;
} {
  const gl = canvas.getContext("webgl2", {
    alpha: true,
    premultipliedAlpha: true,
    antialias: false,
    depth: false,
    stencil: false,
    powerPreference: "low-power",
  });
  if (gl === null) throw new Error("WebGL2 is not available in this webview");
  gl.clearColor(0, 0, 0, 0);

  const debugInfo = gl.getExtension("WEBGL_debug_renderer_info");
  const renderer =
    debugInfo === null
      ? String(gl.getParameter(gl.RENDERER))
      : String(gl.getParameter(debugInfo.UNMASKED_RENDERER_WEBGL));
  return {
    gl,
    info: {
      renderer,
      premultipliedAlpha: gl.getContextAttributes()?.premultipliedAlpha ?? false,
    },
  };
}

/**
 * Matches the canvas pixel buffer to its on-screen size times `scale` (S1 render-scale
 * diagnostic; 1 = device pixels). Returns true if the size changed.
 */
export function fitCanvas(
  gl: WebGL2RenderingContext,
  canvas: HTMLCanvasElement,
  scale: number,
): boolean {
  const ratio = window.devicePixelRatio * scale;
  const width = Math.max(1, Math.round(canvas.clientWidth * ratio));
  const height = Math.max(1, Math.round(canvas.clientHeight * ratio));
  if (canvas.width === width && canvas.height === height) return false;
  canvas.width = width;
  canvas.height = height;
  gl.viewport(0, 0, width, height);
  return true;
}
