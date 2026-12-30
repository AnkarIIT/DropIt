"use strict";
/* PairDrop web client (Phase 1) — Apple-inspired radar UI.
 * Signalling: WebSocket rooms. Files: WebRTC DataChannel, file-by-file,
 * 16 KiB chunks with bufferedAmount backpressure so huge files never sit
 * in RAM. Protocol (JSON control + raw binary over the data channel):
 *   sender   -> {t:"offer", id, files:[{name,size}]}
 *   receiver -> {t:"accept", id} | {t:"reject", id}   (Phase 1: auto-accept)
 *   sender   -> {t:"file", id, index} ...chunks... {t:"file_end", id, index}
 *   sender   -> {t:"done", id}
 */

const CHUNK = 16 * 1024;
const $ = (id) => document.getElementById(id);
const els = {
  phone: $("phone"), greeting: $("greeting"), subtitle: $("subtitle"),
  radar: $("radar"), peersLayer: $("peersLayer"), centerAvatar: $("centerAvatar"),
  centerName: $("centerName"), centerHint: $("centerHint"), shareBtn: $("shareBtn"),
  search: $("searchInput"), searchBtn: $("searchBtn"),
  files: $("fileInput"), folder: $("folderInput"), fileList: $("fileList"),
  received: $("receivedList"), back: $("backBtn"), dragOverlay: $("dragOverlay"),
  sheet: $("setupBackdrop"), setupName: $("setupName"), setupRoom: $("setupRoom"),
  genRoom: $("genRoomBtn"), join: $("joinBtn"), shareLink: $("shareLink"), status: $("status"),
  progressRing: $("progressRing"), centerDisc: $("centerDisc"),
};

/* ---------------- theme ---------------- */
const themeBtns = { light: $("themeLight"), dark: $("themeDark") };
function applyTheme(theme) {
  document.documentElement.dataset.theme = theme;
  themeBtns.light.classList.toggle("active", theme === "light");
  themeBtns.dark.classList.toggle("active", theme === "dark");
  localStorage.setItem("pairdrop-theme", theme);
}
applyTheme(
  localStorage.getItem("pairdrop-theme") ||
  (matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light")
);
themeBtns.light.addEventListener("click", () => applyTheme("light"));
themeBtns.dark.addEventListener("click", () => applyTheme("dark"));

/* ---------------- state ---------------- */
let ws = null;
let myId = null;
let myName = localStorage.getItem("pairdrop-name") || "";
let peers = new Map();          // id -> {id, name}
let selectedPeerId = null;
let selectedFiles = [];         // File[]
const pcs = new Map();          // peerId -> RTCPeerConnection
const channels = new Map();     // peerId -> RTCDataChannel
const pendingAccept = new Map();// transferId -> resolve(bool)
const incoming = new Map();     // peerId:transferId -> receive state
let transferring = false;

els.setupName.value = myName;

function setStatus(text) { els.status.textContent = text; }
function relName(file) { return file.webkitRelativePath || file.name; }
function firstName(name) { return (name || "").trim().split(/\s+/)[0] || "there"; }
function initials(name, fallback) {
  const words = (name || "").trim().split(/\s+/).filter(Boolean);
  if (words.length >= 2) return (words[0][0] + words[1][0]).toUpperCase();
  if (words.length === 1) return words[0].slice(0, 2).toUpperCase();
  return (fallback || "?").slice(0, 2).toUpperCase();
}
const AVATAR_GRADIENTS = [
  ["#fb7fb0", "#e84393"], ["#fb7185", "#e11d48"], ["#fb923c", "#ea580c"],
  ["#818cf8", "#4f46e5"], ["#34d399", "#059669"], ["#fbbf24", "#d97706"],
  ["#22d3ee", "#0284c7"], ["#a78bfa", "#7c3aed"], ["#f87171", "#dc2626"],
  ["#4ade80", "#16a34a"],
];
function gradientFor(key) {
  let h = 0;
  for (const ch of String(key)) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  const [a, b] = AVATAR_GRADIENTS[h % AVATAR_GRADIENTS.length];
  return `linear-gradient(150deg, ${a}, ${b})`;
}

/* ---------------- identity / greeting ---------------- */
function refreshIdentity() {
  els.greeting.textContent = `Hi, ${myName ? firstName(myName) : "there"} ;)`;
  els.centerAvatar.textContent = myName ? initials(myName) : "You";
  els.centerAvatar.style.background = gradientFor(myName || myId || "you");
  if (!selectedPeerId) {
    els.centerName.textContent = myName || "You";
    if (!transferring) els.centerHint.textContent = ws ? "No devices nearby yet" : "Join a room to see devices";
  }
}

/* ---------------- radar peers ---------------- */
/* angle(deg, 0 = east, clockwise), radius (fraction of radar width), size px */
const SLOTS = [
  [-68, .37, 58], [168, .450, 62], [14, .435, 70], [-128, .30, 46],
  [118, .30, 44], [58, .475, 52], [-168, .25, 40], [88, .25, 42],
  [-28, .49, 48], [198, .49, 50],
];

function others() {
  return [...peers.values()].filter((p) => p.id !== myId);
}

const peerEls = new Map(); // peerId -> button element (reused across renders)

function renderPeers() {
  const list = others();
  if (selectedPeerId && !list.some((p) => p.id === selectedPeerId)) selectedPeerId = null;
  if (!selectedPeerId && list.length) selectedPeerId = list[0].id;

  const query = (els.search.value || "").trim().toLowerCase();

  // Departed peers shrink away instead of vanishing instantly.
  for (const [id, el] of [...peerEls]) {
    if (!list.some((p) => p.id === id)) {
      peerEls.delete(id);
      el.classList.add("leaving");
      setTimeout(() => el.remove(), 380);
    }
  }

  list.forEach((peer, i) => {
    const [angleDeg, radius, size] = SLOTS[i % SLOTS.length];
    const rad = (angleDeg * Math.PI) / 180;
    const x = 50 + Math.cos(rad) * radius * 100;
    const y = 50 + Math.sin(rad) * radius * 100;

    let btn = peerEls.get(peer.id);
    if (!btn) {
      btn = document.createElement("button");
      btn.type = "button";
      const face = document.createElement("span");
      face.className = "peer-face";
      btn.appendChild(face);
      btn.addEventListener("click", () => onPeerTap(peer.id));
      btn.style.animationDelay = `${i * 70}ms`;
      peerEls.set(peer.id, btn);
      els.peersLayer.appendChild(btn);
    }
    const face = btn.firstElementChild;
    btn.className =
      "peer" +
      (peer.id === selectedPeerId ? " selected" : "") +
      (query && !(peer.name || "").toLowerCase().includes(query) ? " dimmed" : "");
    btn.style.left = `${x}%`;
    btn.style.top = `${y}%`;
    btn.style.zIndex = String(10 - i);
    btn.setAttribute("aria-label", `Share with ${peer.name || peer.id}`);

    face.style.width = `${size}px`;
    face.style.height = `${size}px`;
    face.style.fontSize = `${Math.round(size * 0.34)}px`;
    face.style.background = gradientFor(peer.name || peer.id);
    face.style.animationDelay = `${(i * 0.7) % 5}s`;
    face.textContent = initials(peer.name, peer.id);
  });
  refreshSelectedInfo();
}

function refreshSelectedInfo() {
  const peer = peers.get(selectedPeerId);
  if (peer) {
    els.centerName.textContent = peer.name || peer.id;
    if (!transferring) els.centerHint.textContent = "Tap to share";
  } else {
    refreshIdentity();
  }
}

function setProgress(fraction, label) {
  if (fraction == null) {
    els.radar.classList.remove("transferring");
    els.progressRing.style.setProperty("--p", 0);
    if (label) els.centerHint.textContent = label;
    transferring = false;
    refreshSelectedInfo();
    return;
  }
  transferring = true;
  els.radar.classList.add("transferring");
  els.progressRing.style.setProperty("--p", Math.max(0, Math.min(1, fraction)));
  if (label) els.centerHint.textContent = label;
}

function onPeerTap(peerId) {
  selectedPeerId = peerId;
  renderPeers();
  if (selectedFiles.length && !transferring) {
    sendFiles();
  } else if (!transferring) {
    els.files.click();
  }
}

els.shareBtn.addEventListener("click", () => {
  if (transferring) return;
  if (!ws) { showSheet(); return; }
  if (!selectedPeerId) { els.search.focus(); return; }
  if (selectedFiles.length) sendFiles(); else els.files.click();
});
els.search.addEventListener("input", renderPeers);
els.searchBtn.addEventListener("click", () => {
  const list = others();
  const query = (els.search.value || "").trim().toLowerCase();
  const match = list.find((p) => (p.name || "").toLowerCase().includes(query)) || list[0];
  if (match) onPeerTap(match.id);
  else if (!ws) connect();
});

/* ---------------- files ---------------- */
function refreshFileList() {
  els.fileList.innerHTML = selectedFiles
    .map((f) => `<li>${relName(f)} (${f.size.toLocaleString()} bytes)</li>`)
    .join("");
}

function setSelectedFiles(files) {
  selectedFiles = [...files];
  refreshFileList();
  if (selectedFiles.length && selectedPeerId && ws && !transferring) sendFiles();
}

els.files.addEventListener("change", (e) => setSelectedFiles(e.target.files));
els.folder.addEventListener("change", (e) => setSelectedFiles(e.target.files));

let dragDepth = 0;
els.phone.addEventListener("dragenter", (e) => {
  e.preventDefault();
  dragDepth++;
  els.phone.classList.add("dragging");
});
els.phone.addEventListener("dragleave", (e) => {
  e.preventDefault();
  if (--dragDepth <= 0) { dragDepth = 0; els.phone.classList.remove("dragging"); }
});
els.phone.addEventListener("dragover", (e) => e.preventDefault());
els.phone.addEventListener("drop", (e) => {
  e.preventDefault();
  dragDepth = 0;
  els.phone.classList.remove("dragging");
  setSelectedFiles(e.dataTransfer.files);
});

/* ---------------- signalling ---------------- */
function showSheet() { els.sheet.classList.remove("hidden"); }
function hideSheet() { els.sheet.classList.add("hidden"); }

function randomRoom() {
  const alphabet = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";
  return Array.from({ length: 6 }, () => alphabet[Math.floor(Math.random() * alphabet.length)]).join("");
}
els.genRoom.addEventListener("click", () => { els.setupRoom.value = randomRoom(); });

function connect() {
  const room = (els.setupRoom.value || "").trim().toUpperCase();
  myName = (els.setupName.value || "").trim();
  localStorage.setItem("pairdrop-name", myName);
  refreshIdentity();
  if (!room) { setStatus("Enter a room code — or generate one."); return; }
  location.hash = `room=${encodeURIComponent(room)}`;
  els.shareLink.innerHTML = `Anyone with this link joins your room:<br><a href="${location.href}">${location.href}</a>`;
  const proto = location.protocol === "https:" ? "wss:" : "ws:";
  ws = new WebSocket(`${proto}//${location.host}/ws`);
  ws.onopen = () => {
    ws.send(JSON.stringify({ type: "join", room, name: myName || "pairdrop-device" }));
    els.subtitle.textContent = `Room ${room} · waiting for devices…`;
    hideSheet();
  };
  ws.onmessage = (ev) => onSignalMessage(JSON.parse(ev.data));
  ws.onclose = () => { setStatus("Disconnected."); els.subtitle.textContent = "With whom to share?"; };
  ws.onerror = () => setStatus("Could not reach the signalling server.");
}
els.join.addEventListener("click", connect);
els.setupRoom.addEventListener("keydown", (e) => { if (e.key === "Enter") connect(); });

els.back.addEventListener("click", () => {
  if (ws) ws.close();
  ws = null; myId = null; peers.clear(); selectedPeerId = null;
  peerEls.clear(); els.peersLayer.innerHTML = "";
  for (const pc of pcs.values()) pc.close();
  pcs.clear(); channels.clear();
  renderPeers();
  refreshIdentity();
  els.subtitle.textContent = "With whom to share?";
  setStatus("Not connected");
  showSheet();
});

function sendSignal(to, data) {
  if (ws && ws.readyState === WebSocket.OPEN) {
    ws.send(JSON.stringify({ type: "signal", to, data }));
  }
}

function onSignalMessage(msg) {
  if (msg.type === "peers") {
    if (msg.you) myId = msg.you;
    peers = new Map((msg.peers || []).map((p) => [p.id, p]));
    renderPeers();
    const n = others().length;
    els.subtitle.textContent = n
      ? `Room · ${n} device${n === 1 ? "" : "s"} nearby`
      : "With whom to share?";
    return;
  }
  if (msg.type !== "signal") return;
  const from = msg.from;
  const data = msg.data || {};
  if (data.kind === "offer") {
    const pc = ensurePeer(from, false);
    pc.setRemoteDescription({ type: "offer", sdp: data.sdp })
      .then(() => pc.createAnswer())
      .then((answer) => pc.setLocalDescription(answer))
      .then(() => sendSignal(from, { kind: "answer", sdp: pc.localDescription.sdp }));
  } else if (data.kind === "answer") {
    pcs.get(from)?.setRemoteDescription({ type: "answer", sdp: data.sdp });
  } else if (data.kind === "ice" && data.candidate) {
    pcs.get(from)?.addIceCandidate(data.candidate).catch(() => {});
  }
}

function ensurePeer(peerId, initiator) {
  if (pcs.has(peerId)) return pcs.get(peerId);
  const pc = new RTCPeerConnection({ iceServers: [{ urls: "stun:stun.l.google.com:19302" }] });
  pcs.set(peerId, pc);
  pc.onicecandidate = (ev) => {
    if (ev.candidate) sendSignal(peerId, { kind: "ice", candidate: ev.candidate.toJSON() });
  };
  pc.onconnectionstatechange = () => {
    if (pc.connectionState === "failed") setStatus(`Connection to ${peerId} failed (NAT?).`);
  };
  if (initiator) {
    bindChannel(peerId, pc.createDataChannel("pairdrop"));
    pc.createOffer()
      .then((offer) => pc.setLocalDescription(offer))
      .then(() => sendSignal(peerId, { kind: "offer", sdp: pc.localDescription.sdp }));
  } else {
    pc.ondatachannel = (ev) => bindChannel(peerId, ev.channel);
  }
  return pc;
}

function bindChannel(peerId, dc) {
  dc.binaryType = "arraybuffer";
  channels.set(peerId, dc);
  dc.onopen = () => refreshSelectedInfo();
  dc.onmessage = (ev) => onChannelMessage(peerId, ev.data);
  dc.onclose = () => channels.delete(peerId);
}

async function openChannel(peerId) {
  const existing = channels.get(peerId);
  if (existing && existing.readyState === "open") return existing;
  ensurePeer(peerId, true);
  const deadline = Date.now() + 15000;
  while (Date.now() < deadline) {
    const dc = channels.get(peerId);
    if (dc && dc.readyState === "open") return dc;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error("timed out opening the peer connection");
}

function waitDrain(dc) {
  return new Promise((resolve) => {
    if (dc.bufferedAmount <= CHUNK * 4) return resolve();
    dc.onbufferedamountlow = () => { dc.onbufferedamountlow = null; resolve(); };
    dc.bufferedAmountLowThreshold = CHUNK * 4;
  });
}

/* ---------------- transfer ---------------- */
async function sendFiles() {
  const peerId = selectedPeerId;
  if (!peerId || !selectedFiles.length || transferring) return;
  const peerName = peers.get(peerId)?.name || peerId;
  try {
    const dc = await openChannel(peerId);
    const id = Math.random().toString(36).slice(2, 10);
    const meta = selectedFiles.map((f) => ({ name: relName(f), size: f.size }));
    const total = meta.reduce((a, f) => a + f.size, 0);
    let sent = 0;

    const accepted = new Promise((resolve) => pendingAccept.set(id, resolve));
    dc.send(JSON.stringify({ t: "offer", id, files: meta }));
    setProgress(0, `Waiting for ${peerName} to accept…`);
    if (!(await accepted)) throw new Error(`${peerName} rejected the transfer.`);
    setProgress(total ? 0 : 1, `Sending to ${peerName}…`);

    for (let i = 0; i < selectedFiles.length; i++) {
      const file = selectedFiles[i];
      dc.send(JSON.stringify({ t: "file", id, index: i }));
      for (let off = 0; off < file.size; off += CHUNK) {
        const buf = await file.slice(off, off + CHUNK).arrayBuffer();
        dc.send(buf);
        sent += buf.byteLength;
        setProgress(total ? sent / total : 1,
          `Sending to ${peerName} · ${total ? Math.round((sent / total) * 100) : 100}%`);
        await waitDrain(dc);
      }
      dc.send(JSON.stringify({ t: "file_end", id, index: i }));
    }
    dc.send(JSON.stringify({ t: "done", id }));
    setProgress(null, `Sent to ${peerName} · tap to share more`);
  } catch (e) {
    setProgress(null, `Failed: ${e.message}`);
  }
}

function receiveProgress(state) {
  const total = state.files.reduce((a, f) => a + f.size, 0);
  const got = state.files.reduce((a, f) => a + f.got, 0);
  return total ? got / total : 0;
}

function finishFile(state) {
  const meta = state.files[state.index];
  if (!meta) return;
  const blob = new Blob(meta.parts, { type: "" });
  const url = URL.createObjectURL(blob);
  const li = document.createElement("li");
  const a = document.createElement("a");
  a.href = url;
  a.download = meta.name.split("/").pop();
  a.textContent = `⬇ ${meta.name} (${meta.size.toLocaleString()} bytes)`;
  li.appendChild(a);
  els.received.appendChild(li);
}

function onChannelMessage(peerId, data) {
  if (typeof data !== "string") {
    const state = [...incoming.values()].find((s) => s.index >= 0 && s.peerId === peerId);
    if (!state) return;
    const meta = state.files[state.index];
    if (meta && meta.got < meta.size) {
      meta.parts.push(data);
      meta.got += data.byteLength;
      setProgress(receiveProgress(state),
        `Receiving from ${peers.get(peerId)?.name || peerId} · ${Math.round(receiveProgress(state) * 100)}%`);
    }
    return;
  }
  const msg = JSON.parse(data);
  if (msg.t === "offer") {
    const state = {
      peerId, id: msg.id, index: -1,
      files: msg.files.map((f) => ({ name: f.name, size: f.size, parts: [], got: 0 })),
    };
    incoming.set(`${peerId}:${msg.id}`, state);
    setProgress(0, `Receiving from ${peers.get(peerId)?.name || peerId}…`);
    channels.get(peerId)?.send(JSON.stringify({ t: "accept", id: msg.id })); // Phase 1: auto-accept
  } else if (msg.t === "accept" || msg.t === "reject") {
    pendingAccept.get(msg.id)?.(msg.t === "accept");
    pendingAccept.delete(msg.id);
  } else if (msg.t === "file") {
    incoming.get(`${peerId}:${msg.id}`) && (incoming.get(`${peerId}:${msg.id}`).index = msg.index);
  } else if (msg.t === "file_end") {
    const state = incoming.get(`${peerId}:${msg.id}`);
    if (state) finishFile(state);
  } else if (msg.t === "done") {
    incoming.delete(`${peerId}:${msg.id}`);
    setProgress(null, "Received · tap a device to share");
  }
}

/* ---------------- init ---------------- */
refreshIdentity();
const roomFromHash = new URLSearchParams(location.hash.slice(1)).get("room");
if (roomFromHash) {
  els.setupRoom.value = roomFromHash;
  connect();
} else {
  showSheet();
}
