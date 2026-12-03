#version 300 es
// Bass glow (M1): a soft band of light rising from the bottom edge that swells with the bass.
//
// The output is PREMULTIPLIED alpha (rgb already multiplied by a). Everything scales with
// u_glow, so u_glow = 0 draws nothing at all: silence stays dark. u_glow must come from the
// SafetyLimiter (G15), never straight from the audio.
//
// Uniforms:
//   u_resolution   vec2   canvas size in device pixels
//   u_time         float  page time in seconds (drives the slow wave)
//   u_glow         float  0-1, limited bass intensity
//   u_max_alpha    float  opacity at full glow (param maxAlpha)
//   u_height       float  glow height at full glow, fraction of the canvas height (param height)
//   u_rest_height  float  glow height at the faintest glow, fraction of u_height (param restHeight)
//   u_wave         float  wave amplitude, fraction of the canvas height (param wave)
//   u_color_low    vec3   colour at faint glow, straight (not premultiplied)
//   u_color_high   vec3   colour at full glow, straight

precision highp float;

uniform vec2 u_resolution;
uniform float u_time;
uniform float u_glow;
uniform float u_max_alpha;
uniform float u_height;
uniform float u_rest_height;
uniform float u_wave;
uniform vec3 u_color_low;
uniform vec3 u_color_high;

out vec4 outColor;

const float TAU = 6.28318530718;
// Look of the wave: two slow sines across the width, mixed 60/40. Frequencies in cycles per
// canvas width, speeds in radians per second. Fixed design constants, not tunables.
const vec2 WAVE_CYCLES = vec2(1.5, 3.7);
const vec2 WAVE_SPEED = vec2(0.7, -1.3);
const vec2 WAVE_MIX = vec2(0.6, 0.4);
// Sharpness of the vertical fade (Gaussian): at the glow height, alpha is exp(-2.5), about 8%.
const float FALLOFF = 2.5;

void main() {
  // (0, 0) is the bottom-left corner.
  vec2 uv = gl_FragCoord.xy / u_resolution;
  vec2 phase = TAU * WAVE_CYCLES * uv.x + WAVE_SPEED * u_time;
  float wave = u_wave * dot(sin(phase), WAVE_MIX);
  float height = u_height * mix(u_rest_height, 1.0, u_glow);
  float d = max(uv.y - wave * u_glow, 0.0) / max(height, 1e-4);
  float shape = exp(-FALLOFF * d * d);
  vec3 color = mix(u_color_low, u_color_high, u_glow);
  float a = u_max_alpha * u_glow * shape;
  outColor = vec4(color * a, a);
}
