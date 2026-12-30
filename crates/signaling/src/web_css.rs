//! Stylesheet for the PairDrop web UI, embedded by the signalling server.
//! Generated into Rust at build time by the server (see web.rs); the
//! authored source is this constant in the Rust tree, not a .css file.

pub const CSS: &str = r#"/* Hallmark · checked: 2026-12-31 · genre: playful (inferred) · scope: app
 * floor: 0 FAIL · fixed: 7a 19 30a 33 34 39a 40 48 62 63 67, reflex 12 24b 26b 39b · structural: app scope
 * Hallmark · answered F5 · circular chrome buttons are the reference navigation affordance, icons set in currentColor
 * Hallmark · dismissed 29 · sheet scrim blur sits over the live radar modal layer, the surface behind it stays solid
 * built: the project · redesign: polish · v2.0.0 */
/* PairDrop radar UI. Motion: exponential ease-out springs, staggered
 * fade-ups, expanding pulse rings. Decorative motion stops under
 * prefers-reduced-motion. */

@property --p { syntax: "<number>"; inherits: false; initial-value: 0; }

:root {
  --font-sans: -apple-system, BlinkMacSystemFont, "SF Pro Text", "Segoe UI", Roboto, Helvetica, Arial, sans-serif;
  --spring: cubic-bezier(.22, 1, .36, 1);
  --ease-out: cubic-bezier(.25, .8, .35, 1);
  --dur-micro: .18s;
  --dur-short: .32s;
  --dur-slow: .55s;
  --space-1: 4px;
  --space-2: 8px;
  --space-3: 12px;
  --space-4: 16px;
  --space-5: 20px;
  --space-6: 24px;
  --space-7: 28px;
  --space-8: 32px;
  --peer-grad-0: linear-gradient(150deg, #fb7fb0, #e84393);
  --peer-grad-1: linear-gradient(150deg, #fb7185, #e11d48);
  --peer-grad-2: linear-gradient(150deg, #fb923c, #ea580c);
  --peer-grad-3: linear-gradient(150deg, #38bdf8, #0284c7);
  --peer-grad-4: linear-gradient(150deg, #34d399, #059669);
  --peer-grad-5: linear-gradient(150deg, #fbbf24, #d97706);
  --peer-grad-6: linear-gradient(150deg, #2dd4bf, #0d9488);
  --peer-grad-7: linear-gradient(150deg, #c084fc, #9333ea);
  --peer-grad-8: linear-gradient(150deg, #f87171, #dc2626);
  --peer-grad-9: linear-gradient(150deg, #4ade80, #16a34a);
}

[data-theme="light"] {
  --page-bg: #d9ccc3;
  --bg: #ffffff;
  --bg-elev: #f3f1ef;
  --text: #1c1a19;
  --text-dim: #6f655e;
  --ring: rgba(28, 26, 25, .10);
  --field-edge: #7d746c;
  --disc: #f6efec;
  --btn-bg: #f4f1ef;
  --search-bg: #f4f1ef;
  --accent: #cf2e6f;
  --link: #b81f5d;
  --danger: #b91c1c;
  --on-accent: #fff7f2;
  --self-a: #dd3f82;
  --self-b: #d6336c;
  --self-c: #c2185b;
  --mask-solid: #101010;
  --scrim: rgb(32 18 12 / .32);
  --shadow-disc: inset 0 0 0 1px var(--ring), 0 12px 30px rgb(70 40 25 / .12);
  --shadow-avatar: 0 8px 18px rgb(70 40 25 / .18);
  --shadow-self: 0 8px 20px rgb(232 93 138 / .35);
  --shadow-sheet: 0 -18px 50px rgb(50 25 12 / .25);
  --shadow: 0 30px 80px rgb(90 65 50 / .28);
}
[data-theme="dark"] {
  --page-bg: #3a312c;
  --bg: #171515;
  --bg-elev: #232020;
  --text: #f5f2f0;
  --text-dim: #b3a89f;
  --ring: rgba(245, 242, 240, .13);
  --field-edge: #8d847c;
  --disc: #2b2726;
  --btn-bg: #2a2726;
  --search-bg: #2a2726;
  --accent: #f2799f;
  --link: #f2799f;
  --danger: #ff8a8a;
  --on-accent: #fff7f2;
  --self-a: #dd3f82;
  --self-b: #d6336c;
  --self-c: #c2185b;
  --mask-solid: #101010;
  --scrim: rgb(0 0 0 / .55);
  --shadow-disc: inset 0 0 0 1px var(--ring), 0 12px 30px rgb(0 0 0 / .45);
  --shadow-avatar: 0 8px 18px rgb(0 0 0 / .40);
  --shadow-self: 0 8px 20px rgb(232 93 138 / .35);
  --shadow-sheet: 0 -18px 50px rgb(0 0 0 / .50);
  --shadow: 0 30px 80px rgb(0 0 0 / .55);
}

* { box-sizing: border-box; -webkit-tap-highlight-color: transparent; }
html, body { height: 100%; overflow-x: clip; }
body {
  margin: 0;
  font-family: var(--font-sans);
  background: radial-gradient(120% 90% at 50% 0%, color-mix(in srgb, var(--page-bg) 70%, var(--on-accent) 8%), var(--page-bg));
  color: var(--text);
  display: grid;
  place-items: center;
  transition: background var(--dur-slow) var(--spring), color var(--dur-slow) var(--spring);
}

:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.searchbar input:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
button:disabled { opacity: .45; background: var(--bg-elev); color: var(--text-dim); cursor: not-allowed; }

.phone {
  position: relative;
  width: min(430px, 100%);
  min-height: min(880px, 100dvh);
  background: var(--bg);
  padding: var(--space-4) var(--space-5) var(--space-8);
  display: flex;
  flex-direction: column;
  align-items: center;
  overflow: hidden;
  transition: background var(--dur-slow) var(--spring);
}
@media (min-width: 560px) and (min-height: 920px) {
  .phone { border-radius: 54px; box-shadow: var(--shadow); min-height: 880px; }
}

/* ---------- header ---------- */
.topbar { width: 100%; display: flex; justify-content: space-between; align-items: flex-start; }
.icon-btn, .theme-btn {
  border: 0; cursor: pointer; color: var(--text);
  background: var(--btn-bg);
  width: 40px; height: 40px; border-radius: 50%;
  display: grid; place-items: center; position: relative;
  transition: transform var(--dur-short) var(--spring), background var(--dur-short) var(--spring), color var(--dur-short) var(--spring);
}
.icon-btn:hover, .theme-btn:hover { transform: scale(1.08); }
.icon-btn:active, .theme-btn:active { transform: scale(.92); }
.theme-btn.active { background: var(--text); color: var(--bg); }
.theme-group { display: flex; gap: var(--space-2); }

.greeting { font-size: 27px; font-weight: 600; letter-spacing: -.02em; margin: var(--space-3) 0 var(--space-1); align-self: flex-start; overflow-wrap: break-word; min-width: 0; text-wrap: balance; }
.subtitle { margin: 0 0 var(--space-1); align-self: flex-start; color: var(--text-dim); font-size: 14px; }
.subtitle.error { color: var(--danger); }
h2 { text-wrap: balance; overflow-wrap: break-word; min-width: 0; }

/* ---------- radar ---------- */
.radar { position: relative; width: min(380px, 100%, 44dvh); aspect-ratio: 1; margin: var(--space-1) 0 var(--space-1); flex: none; }
.ring { position: absolute; left: 50%; top: 50%; transform: translate(-50%, -50%); border-radius: 50%; border: 1px solid var(--ring); transition: border-color var(--dur-slow) var(--spring); }
.ring-1 { width: 56%; height: 56%; }
.ring-2 { width: 79%; height: 79%; }
.ring-3 { width: 102%; height: 102%; }
.pulse {
  position: absolute; left: 50%; top: 50%; width: 34%; aspect-ratio: 1;
  border-radius: 50%; border: 2px solid color-mix(in srgb, var(--accent) 45%, transparent);
  transform: translate(-50%, -50%) scale(.7); pointer-events: none;
  animation: ripple 3.2s var(--ease-out) infinite;
}
.pulse-b { animation-delay: -1.6s; }
@keyframes ripple {
  0% { transform: translate(-50%, -50%) scale(.7); opacity: .8; }
  70% { opacity: .25; }
  100% { transform: translate(-50%, -50%) scale(2.6); opacity: 0; }
}

.center-disc {
  position: absolute; left: 50%; top: 50%; width: 36%; aspect-ratio: 1;
  transform: translate(-50%, -50%);
  border-radius: 50%; background: var(--disc);
  display: grid; place-items: center;
  box-shadow: var(--shadow-disc);
  transition: background var(--dur-slow) var(--spring);
}
.center-disc::after {
  content: ""; position: absolute; inset: 0; border-radius: 50%;
  background: conic-gradient(from 210deg, color-mix(in srgb, var(--text) 22%, transparent), transparent 13% 100%);
  opacity: .35; animation: spin 9s linear infinite;
}
@keyframes spin { to { transform: rotate(360deg); } }
.center-avatar {
  width: 64%; aspect-ratio: 1; border-radius: 50%; z-index: 1;
  display: grid; place-items: center; color: var(--on-accent); font-weight: 700; font-size: clamp(15px, 4.5vw, 21px);
  background: linear-gradient(150deg, var(--self-a), var(--self-b) 55%, var(--self-c));
  box-shadow: var(--shadow-self);
  animation: breathe 4s ease-in-out infinite;
}
@keyframes breathe { 0%, 100% { transform: scale(1); } 50% { transform: scale(1.045); } }
.progress-ring {
  position: absolute; inset: -6%; border-radius: 50%; z-index: 2; pointer-events: none;
  background: conic-gradient(var(--accent) calc(var(--p) * 1turn), transparent 0);
  -webkit-mask: radial-gradient(farthest-side, transparent calc(100% - 5px), var(--mask-solid) calc(100% - 4px));
          mask: radial-gradient(farthest-side, transparent calc(100% - 5px), var(--mask-solid) calc(100% - 4px));
  opacity: 0; transition: opacity var(--dur-short) ease;
}
.radar.transferring .progress-ring { opacity: 1; }

/* ---------- peer avatars ---------- */
.peer {
  position: absolute; transform: translate(-50%, -50%);
  border: 0; background: none; padding: 0; cursor: pointer; z-index: 3;
  animation: popInScale .65s var(--spring) backwards;
  transition: opacity var(--dur-short) var(--spring), filter var(--dur-short) var(--spring), transform .35s var(--spring);
}
.peer .peer-face {
  display: grid; place-items: center; border-radius: 50%; color: var(--on-accent); font-weight: 700;
  box-shadow: var(--shadow-avatar), inset 0 0 0 2.5px var(--bg);
  transition: transform var(--dur-short) var(--spring), box-shadow var(--dur-short) ease;
  animation: floaty 5s ease-in-out infinite;
}
.peer:hover .peer-face { transform: scale(1.12); }
.peer:active .peer-face { transform: scale(.92); }
.peer.selected .peer-face {
  box-shadow: var(--shadow-avatar), 0 0 0 3px var(--bg), 0 0 0 5.5px var(--accent);
  transform: scale(1.14);
}
.peer.dimmed { opacity: .18; filter: saturate(.3); pointer-events: none; }
.peer.leaving { animation: none; transform: translate(-50%, -50%) scale(.4); }
@keyframes floaty { 0%, 100% { translate: 0 0; } 50% { translate: 0 -5px; } }
@keyframes popInScale {
  0% { opacity: 0; transform: translate(-50%, -50%) scale(.3); }
  100% { opacity: 1; transform: translate(-50%, -50%) scale(1); }
}

/* ---------- selected / search / lists ---------- */
.selected-info {
  border: 0; background: none; cursor: pointer; color: var(--text);
  display: flex; flex-direction: column; align-items: center; gap: var(--space-1);
  padding: var(--space-2) var(--space-3); border-radius: 16px; min-height: 52px; justify-content: center;
  transition: transform var(--dur-short) var(--spring), background var(--dur-short) ease;
  white-space: nowrap; max-width: 100%; overflow: hidden; text-overflow: ellipsis;
}
.selected-info:disabled { opacity: 1; background: transparent; }
.selected-info:hover { background: var(--bg-elev); }
.selected-info:active { transform: scale(.96); }
.selected-info strong { font-size: 16.5px; font-weight: 600; letter-spacing: -.01em; }
.selected-info span { font-size: 13px; color: var(--text-dim); }

.invite-row {
  width: 100%; background: var(--bg-elev); border-radius: 16px;
  padding: var(--space-3) var(--space-4); display: grid; gap: var(--space-2);
  animation: fadeUp .45s var(--spring) backwards;
}
.invite-row[hidden] { display: none; }
.invite-row p { margin: 0; font-size: 14px; color: var(--text-dim); }
.invite-actions { display: flex; align-items: center; gap: var(--space-3); flex-wrap: wrap; }
.invite-actions a { color: var(--link); font-size: 13px; font-weight: 600; white-space: nowrap; flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.invite-actions .ghost-btn { padding: var(--space-2) var(--space-4); min-height: 40px; }
.phone.is-empty .searchbar { margin-top: var(--space-4); }

.searchbar { position: relative; margin-top: auto; width: 100%; }
.search-icon { color: var(--text-dim); position: absolute; left: var(--space-4); top: 50%; transform: translateY(-50%); pointer-events: none; }
.searchbar input {
  width: 100%; min-width: 0; color: var(--text); font: inherit; font-size: 14.5px;
  background: var(--search-bg); border: 1.5px solid var(--field-edge); border-radius: 999px;
  padding: var(--space-3) 100px var(--space-3) 44px;
  transition: background var(--dur-slow) var(--spring), color var(--dur-slow) var(--spring);
}
.searchbar input::placeholder { color: var(--text-dim); }
.search-go {
  position: absolute; right: var(--space-1); top: 50%; transform: translateY(-50%);
  width: 40px; height: 40px; border: 0; border-radius: 50%; cursor: pointer;
  background: var(--text); color: var(--bg); display: grid; place-items: center;
  transition: transform var(--dur-short) var(--spring);
}
.search-go:hover { transform: translateY(-50%) scale(1.1); }
.search-go:active { transform: translateY(-50%) scale(.9); }

.drop-hint { font-size: 13px; color: var(--text-dim); margin: var(--space-3) 0 0; text-align: center; }
.drop-hint .linklike { color: var(--link); cursor: pointer; text-decoration: underline; text-underline-offset: 3px; }
.file-list { list-style: none; margin: var(--space-3) 0 0; padding: 0; width: 100%; font-size: 14px; }
.file-list li { padding: var(--space-2) var(--space-3); border-radius: 12px; background: var(--bg-elev); margin-top: var(--space-2); animation: fadeUp .45s var(--spring) backwards; word-break: break-all; }
.file-list a { color: var(--link); text-decoration: none; font-weight: 600; }

.drag-overlay {
  position: absolute; inset: var(--space-3); z-index: 40; border-radius: 40px; pointer-events: none;
  border: 2.5px dashed var(--accent); background: color-mix(in srgb, var(--accent) 10%, transparent);
  display: grid; place-items: center; font-size: 20px; font-weight: 700; color: var(--accent);
  opacity: 0; transform: scale(.97); transition: opacity var(--dur-short) var(--spring), transform .35s var(--spring);
}
.phone.dragging .drag-overlay { opacity: 1; transform: scale(1); }

/* ---------- setup sheet ---------- */
.sheet-backdrop {
  position: absolute; inset: 0; z-index: 50; display: grid; align-items: end;
  background: var(--scrim);
  backdrop-filter: blur(3px); -webkit-backdrop-filter: blur(3px);
  opacity: 1; transition: opacity var(--dur-short) var(--spring);
}
html.js .sheet-backdrop.hidden { opacity: 0; pointer-events: none; }
.sheet {
  background: var(--bg); color: var(--text);
  border-radius: 34px 34px 0 0; padding: var(--space-2) var(--space-6) var(--space-7);
  display: grid; gap: var(--space-3);
  transform: translateY(0); transition: transform var(--dur-slow) var(--spring), background var(--dur-slow) var(--spring);
  box-shadow: var(--shadow-sheet);
}
html.js .sheet-backdrop.hidden .sheet { transform: translateY(102%); }
.sheet-handle { width: 40px; height: 5px; border-radius: 3px; margin: var(--space-1) auto var(--space-1); background-color: color-mix(in srgb, var(--text) 22%, transparent); }
.sheet h2 { margin: 0; font-size: 23px; letter-spacing: -.02em; }
.sheet-sub { margin: 0; color: var(--text-dim); font-size: 14px; line-height: 1.45; }
.sheet label { display: grid; gap: var(--space-2); font-size: 13px; font-weight: 600; }
.sheet input {
  font: inherit; font-size: 15px; padding: var(--space-3) var(--space-4); border-radius: 14px; width: 100%;
  border: 1.5px solid var(--field-edge); background: var(--bg-elev); color: var(--text);
  transition: background var(--dur-slow) var(--spring), color var(--dur-slow) var(--spring);
}
.sheet input:focus { outline: 2px solid var(--accent); outline-offset: 1px; }
.room-row { display: flex; gap: var(--space-2); }
.room-row input { flex: 1; }
.ghost-btn { border: 0; border-radius: 14px; padding: 0 var(--space-4); cursor: pointer; background: var(--bg-elev); color: var(--text); font-weight: 600; transition: transform var(--dur-short) var(--spring); }
.ghost-btn:active { transform: scale(.94); }
.primary-btn {
  border: 0; border-radius: 16px; padding: var(--space-3) var(--space-6); cursor: pointer; font-size: 16px; font-weight: 700;
  background: var(--text); color: var(--bg); transition: transform var(--dur-short) var(--spring), opacity var(--dur-short) ease;
}
.primary-btn:hover { transform: translateY(-1px) scale(1.01); }
.primary-btn:active { transform: scale(.97); }
.share-link { margin: 0; font-size: 12px; color: var(--text-dim); word-break: break-all; }
.share-link:empty { display: none; }
.share-link a { color: var(--link); }
.status { margin: 0; font-size: 13px; color: var(--text-dim); }

/* ---------- receive prompt / cancel / search clear ---------- */
.cancel-transfer { margin-top: var(--space-2); min-height: 40px; padding: var(--space-2) var(--space-4); }
.cancel-transfer[hidden] { display: none; }
.search-clear {
  position: absolute; right: 52px; top: 50%; transform: translateY(-50%);
  width: 32px; height: 32px; border: 0; border-radius: 50%; cursor: pointer;
  background: transparent; color: var(--text-dim); display: grid; place-items: center;
  transition: transform var(--dur-short) var(--spring), color var(--dur-short) ease;
}
.search-clear:hover { color: var(--text); transform: translateY(-50%) scale(1.1); }
.search-clear[hidden] { display: none; }
.receive-list { max-height: 38dvh; overflow-y: auto; margin-top: 0; }
.receive-actions { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-3); }
.receive-btn { min-height: 48px; }

/* ---------- entrances ---------- */
.fade-up { animation: fadeUp .8s var(--spring) backwards; animation-delay: var(--d, 0s); }
@keyframes fadeUp { from { opacity: 0; transform: translateY(16px); } to { opacity: 1; transform: translateY(0); } }

@media (prefers-reduced-motion: reduce) {
  *, *::before, *::after { animation-duration: .001s !important; animation-iteration-count: 1 !important; transition-duration: .001s !important; }
}
"#;
