#version 300 es
// Overlay test pattern for spike S1 (CLAUDE.md section 12, M0).
//
// The output is PREMULTIPLIED alpha: rgb is already multiplied by a, which is what the browser
// compositor expects from a WebGL context created with premultipliedAlpha: true. The background
// is fully transparent so the desktop shows through.
//
// Uniforms:
//   u_resolution  vec2   canvas size in device pixels
//   u_time        float  seconds since the renderer started
//   u_scale       float  device pixels per CSS pixel (window.devicePixelRatio)
//
// What each part is for:
//   - the 4-CSS-pixel lime frame and the coloured corner squares show whether the canvas
//     covers the whole window, and that nothing is flipped or offset (DPI / multi-monitor);
//   - the magenta ramp (alpha 0 to 1, left to right) shows whether alpha blending is right:
//     it should fade smoothly into the desktop with no dark or bright fringe;
//   - the cyan glow pulses at 0.33 Hz, and the white bar sweeps at 240 CSS px/s, so judder
//     and tearing are visible.

precision highp float;

uniform vec2 u_resolution;
uniform float u_time;
uniform float u_scale;

out vec4 outColor;

// Premultiplied "over": top is drawn on top of bottom.
vec4 over(vec4 top, vec4 bottom) {
  return top + bottom * (1.0 - top.a);
}

// Premultiplied colour from straight rgb and alpha.
vec4 premul(vec3 rgb, float a) {
  return vec4(rgb * a, a);
}

float insideBox(vec2 p, vec2 lo, vec2 hi) {
  vec2 s = step(lo, p) * step(p, hi);
  return s.x * s.y;
}

void main() {
  // Pixel position in CSS pixels with the origin at the top-left, like the page.
  vec2 css = vec2(gl_FragCoord.x, u_resolution.y - gl_FragCoord.y) / u_scale;
  vec2 size = u_resolution / u_scale;
  vec4 color = vec4(0.0);

  // Pulsing cyan glow in the middle.
  float pulse = 0.5 + 0.5 * sin(u_time * 2.0);
  vec2 c = (css - 0.5 * size) / min(size.x, size.y);
  float glow = exp(-dot(c, c) * 18.0) * (0.45 + 0.4 * pulse);
  color = over(premul(vec3(0.15, 0.8, 1.0), glow), color);

  // Magenta alpha ramp in the lower third.
  float inRamp = insideBox(css, vec2(0.15 * size.x, 0.72 * size.y), vec2(0.85 * size.x, 0.82 * size.y));
  float ramp = clamp((css.x - 0.15 * size.x) / (0.7 * size.x), 0.0, 1.0);
  color = over(premul(vec3(1.0, 0.1, 0.8), ramp * inRamp), color);

  // Sweeping white bar.
  float barX = mod(u_time * 240.0, size.x);
  float inBar = insideBox(css, vec2(barX, 0.0), vec2(barX + 6.0, size.y));
  color = over(premul(vec3(1.0), 0.55 * inBar), color);

  // Lime frame, 4 CSS px wide, on the very edge of the canvas.
  float edge = 4.0;
  float onFrame = 1.0 - insideBox(css, vec2(edge), size - vec2(edge));
  color = over(premul(vec3(0.5, 1.0, 0.1), onFrame), color);

  // Corner squares, 24 CSS px: top-left red, top-right green, bottom-left blue, bottom-right yellow.
  float sq = 24.0;
  color = over(premul(vec3(1.0, 0.1, 0.1), insideBox(css, vec2(0.0), vec2(sq))), color);
  color = over(premul(vec3(0.1, 1.0, 0.1), insideBox(css, vec2(size.x - sq, 0.0), vec2(size.x, sq))), color);
  color = over(premul(vec3(0.2, 0.3, 1.0), insideBox(css, vec2(0.0, size.y - sq), vec2(sq, size.y))), color);
  color = over(premul(vec3(1.0, 0.9, 0.1), insideBox(css, size - vec2(sq), size)), color);

  outColor = color;
}
