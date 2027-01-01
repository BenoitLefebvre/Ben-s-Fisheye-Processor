// A small version of the app's virtual camera ("Straight Lines").
// The photo fills its square and was taken with an equisolid lens.
(() => {
  const canvas = document.getElementById("view");
  const round = document.getElementById("round");
  const photo = round.querySelector("img");
  const frame = document.getElementById("frame");
  const zoom = document.getElementById("zoom");
  const gl = canvas.getContext("webgl2", { antialias: false });
  if (!gl) return;

  const shader = (type, source) => {
    const s = gl.createShader(type);
    gl.shaderSource(s, source);
    gl.compileShader(s);
    return s;
  };
  const program = gl.createProgram();
  gl.attachShader(program, shader(gl.VERTEX_SHADER, `#version 300 es
    out vec2 at;
    void main() {
      at = vec2(gl_VertexID & 1, gl_VertexID >> 1) * 4.0 - 1.0;
      gl_Position = vec4(at, 0.0, 1.0);
    }`));
  gl.attachShader(program, shader(gl.FRAGMENT_SHADER, `#version 300 es
    precision highp float;
    in vec2 at;
    uniform mat3 aim;
    uniform vec2 extent;
    uniform sampler2D photo;
    out vec4 colour;
    void main() {
      vec3 d = normalize(aim * vec3(at * extent, 1.0));
      float n = length(d.xy);
      float r = sin(atan(n, d.z) / 2.0) * 1.41421356;
      vec2 uv = 0.5 + 0.5 * r * vec2(d.x, -d.y) / max(n, 1e-6);
      vec3 c = texture(photo, uv, -0.5).rgb;
      colour = vec4(r <= 1.0 ? c : vec3(0.0), 1.0);
    }`));
  gl.linkProgram(program);
  if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return;
  gl.useProgram(program);
  const aimAt = gl.getUniformLocation(program, "aim");
  const extentAt = gl.getUniformLocation(program, "extent");

  // Farthest the camera turns from the middle of the photo, in radians.
  const MAX_TURN = 0.85;
  let yaw = 0, pitch = 0, queued = false;

  // Half the width of the view at distance 1. Like the app, the focal length
  // sets the height of a 4:3 view: 73.7 degrees at 24 mm.
  const half = () => 24 / zoom.value;

  // Camera axes: right, up, forward.
  const axes = () => {
    const [sy, cy, sp, cp] = [Math.sin(yaw), Math.cos(yaw), Math.sin(pitch), Math.cos(pitch)];
    return [cy, 0, -sy, -sy * sp, cp, -cy * sp, sy * cp, sp, cy * cp];
  };

  const draw = () => {
    queued = false;
    const scale = Math.min(devicePixelRatio || 1, 2);
    const width = Math.round(canvas.clientWidth * scale), height = Math.round(canvas.clientHeight * scale);
    if (canvas.width !== width || canvas.height !== height) {
      canvas.width = width;
      canvas.height = height;
    }
    gl.viewport(0, 0, width, height);
    const m = axes(), w = half(), h = w * 0.75;
    gl.uniformMatrix3fv(aimAt, false, m);
    gl.uniform2f(extentAt, w, h);
    gl.drawArrays(gl.TRIANGLES, 0, 3);

    // The same frame, drawn on the round photo.
    const corners = [[-1, 1], [1, 1], [1, -1], [-1, -1]], points = [];
    for (let i = 0; i < 4; i++) {
      const [a, b] = [corners[i], corners[(i + 1) % 4]];
      for (let t = 0; t < 1; t += 1 / 16) {
        const x = (a[0] + (b[0] - a[0]) * t) * w, y = (a[1] + (b[1] - a[1]) * t) * h;
        const d = [0, 1, 2].map(k => m[k] * x + m[k + 3] * y + m[k + 6]);
        const n = Math.hypot(d[0], d[1]) || 1e-6;
        const r = Math.min(Math.sin(Math.atan2(n, d[2]) / 2) * Math.SQRT2, 1);
        points.push((0.5 + r * d[0] / n / 2).toFixed(4) + " " + (0.5 - r * d[1] / n / 2).toFixed(4));
      }
    }
    frame.setAttribute("d", "M" + points.join("L") + "Z");
  };
  const redraw = () => {
    if (!queued) { queued = true; requestAnimationFrame(draw); }
  };
  const look = (newYaw, newPitch) => {
    const shrink = Math.min(1, MAX_TURN / (Math.hypot(newYaw, newPitch) || 1));
    yaw = newYaw * shrink;
    pitch = newPitch * shrink;
    redraw();
  };

  const drag = (element, start, move) => {
    element.addEventListener("pointerdown", e => {
      if (e.button) return;
      element.setPointerCapture(e.pointerId);
      document.body.classList.add("dragging");
      start(e);
    });
    element.addEventListener("pointermove", e => {
      if (element.hasPointerCapture(e.pointerId)) move(e);
    });
    element.addEventListener("lostpointercapture", () => document.body.classList.remove("dragging"));
  };

  const start = () => {
    gl.bindTexture(gl.TEXTURE_2D, gl.createTexture());
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, photo);
    gl.generateMipmap(gl.TEXTURE_2D);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);

    canvas.hidden = false;
    document.getElementById("controls").hidden = false;
    document.body.classList.add("live");

    let last;
    drag(canvas, e => { last = [e.clientX, e.clientY]; }, e => {
      const perPixel = 2 * half() / canvas.clientWidth;
      look(yaw - (e.clientX - last[0]) * perPixel / Math.cos(pitch), pitch + (e.clientY - last[1]) * perPixel);
      last = [e.clientX, e.clientY];
    });
    const point = e => {
      const box = round.getBoundingClientRect();
      const x = (e.clientX - box.left) / box.width * 2 - 1, y = 1 - (e.clientY - box.top) / box.height * 2;
      const r = Math.hypot(x, y) || 1e-6, angle = 2 * Math.asin(Math.min(r, 1) / Math.SQRT2);
      const s = Math.sin(angle) / r;
      look(Math.atan2(x * s, Math.cos(angle)), Math.asin(y * s));
    };
    drag(round, point, point);

    canvas.addEventListener("keydown", e => {
      const step = half() / 6;
      const turn = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] }[e.key];
      if (turn) look(yaw + turn[0], pitch + turn[1]);
      else if (e.key === "+" || e.key === "=") { zoom.stepUp(5); redraw(); }
      else if (e.key === "-") { zoom.stepDown(5); redraw(); }
      else return;
      e.preventDefault();
    });
    zoom.addEventListener("input", redraw);
    document.getElementById("reset").addEventListener("click", () => { zoom.value = 24; look(0, 0); });
    new ResizeObserver(redraw).observe(canvas);
    // If the browser takes the graphics away, go back to the still picture.
    canvas.addEventListener("webglcontextlost", () => {
      canvas.hidden = true;
      frame.removeAttribute("d");
      document.getElementById("controls").hidden = true;
      document.body.classList.remove("live");
    });
    redraw();
  };
  photo.decode().then(start, () => {});
})();
