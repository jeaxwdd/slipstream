// Wind tunnel behind the home panel. Processor load makes the air turbulent, boost makes it smooth and fast.
const FRAG = `#version 300 es
precision highp float;
uniform vec2 size; uniform float phase, wave, rough, boost; out vec4 o;
float h(float n){return fract(sin(n*91.7)*4375.5);}
void main(){
  vec2 p = gl_FragCoord.xy/size; float x = p.x*size.x/size.y;
  float bend = sin(x*1.7-wave)*.5+sin(x*3.9+p.y*5.-wave*1.6)*.3+sin(x*8.3-p.y*9.-wave*2.3)*.2*rough;
  float v = p.y*30.+bend*(.35+rough*3.2);
  float id = floor(v), k = h(id), d = abs(fract(v)-.5);
  float line = smoothstep(fwidth(v)*1.1,0.,d);
  float t = fract(x*(.22+k*.3)-phase*(.35+k*.8)+k*13.);
  float tail = pow(t,7.);
  vec3 blue = vec3(.36,.67,.93), green = vec3(.2,.78,.5), orange = vec3(.95,.42,.12);
  vec3 c = k>.86 ? orange : mix(blue,green,max(boost,step(.62,k)));
  float a = line*(.07+tail*.85)*mix(1.,.38,smoothstep(.35,.75,p.y));
  o = vec4(c*a,a);
}`;
export function flow(canvas, read) {
  const gl = canvas.getContext('webgl2', { premultipliedAlpha: true, antialias: false, powerPreference: 'low-power', failIfMajorPerformanceCaveat: true }); // never drawn by the processor
  if (!gl) return;
  const prog = gl.createProgram();
  for (const [type, src] of [[gl.VERTEX_SHADER, '#version 300 es\nvoid main(){vec2 p=vec2(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.);gl_Position=vec4(p,0,1);}'], [gl.FRAGMENT_SHADER, FRAG]]) {
    const s = gl.createShader(type); gl.shaderSource(s, src); gl.compileShader(s); gl.attachShader(prog, s);
  }
  gl.linkProgram(prog);
  if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) return;
  gl.useProgram(prog);
  const u = Object.fromEntries(['size', 'phase', 'wave', 'rough', 'boost'].map(n => [n, gl.getUniformLocation(prog, n)]));
  let last = 0, phase = 0, wave = 0, rough = .3, boost = 0, still = false;
  function frame(now) {
    if (!canvas.isConnected) { gl.getExtension('WEBGL_lose_context')?.loseContext(); return; }
    const s = read();
    // 30 frames a second is plenty here, and nothing is drawn while the window is in the background.
    if ((document.hasFocus() && s.motion && now - last > 32) || !still) {
      const dt = Math.min(.05, (now - last) / 1000 || 0); last = now; still = true;
      rough += ((s.boosted ? .02 : .12 + s.load * .9) - rough) * dt * 2.2;
      boost += ((s.boosted ? 1 : 0) - boost) * dt * 2.5;
      phase += dt * (.32 + s.load * .3 + boost * .75); wave += dt * (.5 + rough);
      const w = canvas.clientWidth, h = canvas.clientHeight;
      if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; gl.viewport(0, 0, w, h); }
      gl.uniform2f(u.size, w, h);
      gl.uniform1f(u.phase, phase); gl.uniform1f(u.wave, wave); gl.uniform1f(u.rough, rough); gl.uniform1f(u.boost, boost);
      gl.drawArrays(gl.TRIANGLES, 0, 3);
    }
    requestAnimationFrame(frame);
  }
  addEventListener('resize', () => still = false);
  requestAnimationFrame(frame);
}
