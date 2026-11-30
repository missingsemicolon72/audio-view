#version 300 es
// Full-screen triangle for the overlay test pattern (spike S1). No vertex buffers: the three
// corners come from gl_VertexID, so the draw call is gl.drawArrays(gl.TRIANGLES, 0, 3).

void main() {
  vec2 corner = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}
