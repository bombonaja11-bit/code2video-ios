#!/usr/bin/env node
// Tes bundle proyek Remotion canvas asli (Sumur Belakang Part 1):
// 1) buat manifest dari folder proyek hasil unzip,
// 2) bundle pakai Rust CLI (transform yang sama dengan di HP),
// 3) evaluasi bundle di vm dengan stub DOM/canvas pencatat,
// 4) render frame 0, 900, 3000 dan pastikan config + draw call masuk akal.
//
// Pakai: node tools/test-bundle.mjs [folder-proyek]
// Default folder: /tmp/sumur/sumur-belakang-part1
// Butuh cargo (PATH) untuk bundle_cli.
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import vm from 'node:vm';

const root = process.argv[2] || '/tmp/sumur/sumur-belakang-part1';
const manifest = {};
(function walk(dir) {
  for (const name of readdirSync(dir)) {
    const p = join(dir, name);
    if (statSync(p).isDirectory()) walk(p);
    else if (/\.(ts|tsx|js|jsx|json)$/.test(name) && !name.includes('package')) {
      manifest[relative(root, p)] = readFileSync(p, 'utf8');
    }
  }
})(root);
writeFileSync('/tmp/c2v-manifest.json', JSON.stringify(manifest));

const bundle = execFileSync(
  'cargo',
  ['run', '--quiet', '--manifest-path', 'rust/Cargo.toml', '--example', 'bundle_cli', '--', '/tmp/c2v-manifest.json'],
  { cwd: new URL('..', import.meta.url).pathname, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 },
);
if (bundle.startsWith('ERR:')) {
  console.error('BUNDLE GAGAL:', bundle);
  process.exit(1);
}
writeFileSync('/tmp/c2v-bundle.js', bundle);
console.log(`bundle OK: ${bundle.length} byte JS`);

// --- Stub DOM/canvas ---
let drawCalls = 0;
function makeCtx() {
  const gradient = { addColorStop() { drawCalls++; } };
  return new Proxy({}, {
    get(_t, prop) {
      if (prop === 'createRadialGradient' || prop === 'createLinearGradient') {
        return () => { drawCalls++; return gradient; };
      }
      if (prop === 'measureText') return () => ({ width: 100 });
      return (..._a) => { drawCalls++; };
    },
    set() { return true; },
  });
}
function makeEl(tag) {
  const el = {
    tagName: tag.toUpperCase(), nodeType: 1, children: [], style: {},
    firstChild: null, id: '', className: '', width: 300, height: 150,
    appendChild(c) { this.children.push(c); this.firstChild = this.children[0] || null; return c; },
    removeChild(c) {
      this.children = this.children.filter((x) => x !== c);
      this.firstChild = this.children[0] || null; return c;
    },
    setAttribute(k, v) { this[k] = v; },
    getContext() { return makeCtx(); },
    toDataURL(type) { return `data:${type || 'image/png'};base64,${'A'.repeat(200)}`; },
  };
  return el;
}
const rootEl = makeEl('div'); rootEl.id = 'root';
let canvasEl = null;
const documentStub = {
  createElement(tag) { return makeEl(tag); },
  createTextNode(t) { return { nodeType: 3, text: t, textContent: t }; },
  getElementById(id) {
    if (id === 'root') return rootEl;
    if (id === 'c2v-canvas') return canvasEl;
    return null;
  },
  querySelector(sel) { return sel === 'canvas' ? canvasEl : null; },
};
// h('canvas') mencari #c2v-canvas; daftarkan saat dibuat lewat hook createElement
const origCreate = documentStub.createElement;
documentStub.createElement = (tag) => {
  const el = origCreate(tag);
  Object.defineProperty(el, 'childNodes', { get() { return this.children; } });
  if (tag === 'canvas' && !canvasEl) canvasEl = el;
  return el;
};
Object.defineProperty(rootEl, 'childNodes', { get() { return this.children; } });
class Path2DStub { constructor() { drawCalls++; } }
const sandbox = {
  console, document: documentStub, Path2D: Path2DStub,
  requestAnimationFrame: () => 0, setTimeout, clearTimeout,
};
sandbox.window = sandbox;
sandbox.globalThis = sandbox;
vm.createContext(sandbox);
vm.runInContext(bundle, sandbox, { filename: 'bundle.js' });

const cfgRaw = sandbox.window.__getConfig();
console.log('config:', cfgRaw);
const cfg = JSON.parse(cfgRaw);
const assert = (cond, msg) => { if (!cond) { console.error('GAGAL:', msg); process.exit(1); } };
assert(cfg.id === 'Episode', 'id Episode');
assert(cfg.width === 1080 && cfg.height === 1920, '1080x1920');
assert(cfg.fps === 30, 'fps 30');
assert(cfg.durationInFrames === 3255, `durationInFrames 3255 (dapat ${cfg.durationInFrames})`);

for (const frame of [0, 900, 3000, cfg.durationInFrames - 1]) {
  drawCalls = 0;
  const out = sandbox.window.__capture(frame);
  assert(out.startsWith('data:image/jpeg'), `frame ${frame} capture: ${out.slice(0, 80)}`);
  assert(drawCalls > 100, `frame ${frame} drawCalls ${drawCalls} terlalu sedikit`);
  console.log(`frame ${frame}: OK, ${drawCalls} draw call, audio=${sandbox.window.__audioSrc}`);
}
assert(sandbox.window.__audioSrc === 'audio.mp3', 'audio.mp3 terdeteksi');
console.log('SEMUA TES LULUS');
