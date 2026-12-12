// Talk-back recorder for the manual-control page.
//
// The robot speaker only plays wav/mp3, so we capture the mic as PCM via the
// Web Audio API, resample to 16 kHz, WAV-encode it in the browser, and POST it
// to /api/v2/robot/audio/play. The Leptos UI drives this through
// window.talkback.start() / .stop() (see robot/manual_control.rs).
//
// getUserMedia requires a secure context: https, or a browser "treat this
// origin as secure" exception for the robot's http:// LAN address.
window.talkback = (function () {
  let rec = null, ctx = null, stream = null, chunks = [];
  let analyser = null, raf = null;

  // Live oscilloscope: draw the mic's time-domain waveform into
  // <canvas id="talkback-wave"> (rendered by the manual-control page) so the
  // user gets feedback that recording is actually running.
  function drawWave() {
    const canvas = document.getElementById("talkback-wave");
    if (!canvas || !analyser) { raf = null; return; }
    const g = canvas.getContext("2d");
    // Match the backing store to the element's displayed size (crisp lines).
    const w = canvas.clientWidth || canvas.width, h = canvas.clientHeight || canvas.height;
    if (canvas.width !== w) canvas.width = w;
    if (canvas.height !== h) canvas.height = h;
    const n = analyser.frequencyBinCount, data = new Uint8Array(n);
    analyser.getByteTimeDomainData(data);
    g.clearRect(0, 0, w, h);
    const accent = getComputedStyle(canvas).color || "#0076ff";
    g.lineWidth = 2;
    g.strokeStyle = accent;
    g.beginPath();
    for (let i = 0; i < n; i++) {
      const x = (i / (n - 1)) * w;
      // data is 0..255 centered on 128; map to full canvas height.
      const y = (data[i] / 255) * h;
      if (i === 0) g.moveTo(x, y); else g.lineTo(x, y);
    }
    g.stroke();
    raf = requestAnimationFrame(drawWave);
  }

  function stopWave() {
    if (raf) { cancelAnimationFrame(raf); raf = null; }
    const canvas = document.getElementById("talkback-wave");
    if (canvas) { const g = canvas.getContext("2d"); g && g.clearRect(0, 0, canvas.width, canvas.height); }
  }

  async function start() {
    if (rec) return;
    try {
      stream = await navigator.mediaDevices.getUserMedia({ audio: { channelCount: 1 } });
    } catch (e) {
      console.error("talkback getUserMedia:", e);
      window.talkback.recording = false;
      return;
    }
    ctx = new (window.AudioContext || window.webkitAudioContext)();
    const src = ctx.createMediaStreamSource(stream);
    const proc = ctx.createScriptProcessor(4096, 1, 1);
    analyser = ctx.createAnalyser();
    analyser.fftSize = 1024;
    chunks = [];
    proc.onaudioprocess = (e) => chunks.push(new Float32Array(e.inputBuffer.getChannelData(0)));
    src.connect(analyser);
    src.connect(proc); proc.connect(ctx.destination);
    rec = { src, proc, sampleRate: ctx.sampleRate };
    window.talkback.recording = true;
    // The canvas is rendered reactively; wait a frame so it's in the DOM.
    requestAnimationFrame(() => requestAnimationFrame(drawWave));
  }

  function encodeWav(pcm, rate) {
    const n = pcm.length * 2, b = new ArrayBuffer(44 + n), v = new DataView(b);
    const w = (o, s) => { for (let i = 0; i < s.length; i++) v.setUint8(o + i, s.charCodeAt(i)); };
    w(0, "RIFF"); v.setUint32(4, 36 + n, true); w(8, "WAVE"); w(12, "fmt ");
    v.setUint32(16, 16, true); v.setUint16(20, 1, true); v.setUint16(22, 1, true);
    v.setUint32(24, rate, true); v.setUint32(28, rate * 2, true); v.setUint16(32, 2, true); v.setUint16(34, 16, true);
    w(36, "data"); v.setUint32(40, n, true);
    for (let i = 0; i < pcm.length; i++) v.setInt16(44 + i * 2, pcm[i], true);
    return new Blob([b], { type: "audio/wav" });
  }

  async function stop() {
    window.talkback.recording = false;
    stopWave();
    analyser = null;
    if (!rec) return;
    const { proc, src, sampleRate } = rec; rec = null;
    proc.disconnect(); src.disconnect();
    stream.getTracks().forEach((t) => t.stop());
    try { await ctx.close(); } catch (e) {}
    let len = chunks.reduce((a, c) => a + c.length, 0);
    if (!len) return;
    const buf = new Float32Array(len); let o = 0;
    for (const c of chunks) { buf.set(c, o); o += c.length; }
    const outRate = 16000, ratio = sampleRate / outRate, outLen = Math.max(1, Math.floor(buf.length / ratio));
    const out = new Int16Array(outLen);
    for (let i = 0; i < outLen; i++) { const s = buf[Math.floor(i * ratio)] || 0; out[i] = Math.max(-1, Math.min(1, s)) * 32767; }
    try {
      await fetch("./api/v2/robot/audio/play", { method: "POST", headers: { "Content-Type": "audio/wav" }, body: encodeWav(out, outRate) });
    } catch (e) { console.error("talkback POST:", e); }
  }

  return { start, stop, recording: false };
})();
