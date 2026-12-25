#!/usr/bin/env node
// Tes bundle proyek Remotion (canvas 2D maupun three.js) di Chromium
// headless asli: bundle pakai Rust CLI yang sama dengan di HP, muat
// shell HTML yang sama seperti ProjectRenderer.swift (vendor three
// bila ada penanda /*c2v-three*/), capture frame, simpan JPEG, dan
// hitung statistik piksel (rata-rata + varians) untuk membuktikan
// frame tidak hitam/kosong.
//
// Pakai: node tools/test-three.mjs <folder-proyek> [frame,frame,...] [outdir]
// Butuh: cargo di PATH, paket npm playwright-core, dan binary Chromium
// (env CHROME_PATH, default cache ms-playwright).
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { join, relative } from 'node:path';

const root = process.argv[2];
const frames = (process.argv[3] || '0,900,1900').split(',').map(Number);
const outdir = process.argv[4] || '/tmp/c2v-frames';
if (!root) { console.error('pakai: node tools/test-three.mjs <folder-proyek> [frames] [outdir]'); process.exit(1); }
mkdirSync(outdir, { recursive: true });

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

const repo = new URL('..', import.meta.url).pathname;
const bundle = execFileSync(
  'cargo',
  ['run', '--quiet', '--manifest-path', 'rust/Cargo.toml', '--example', 'bundle_cli', '--', '/tmp/c2v-manifest.json'],
  { cwd: repo, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 },
);
if (bundle.startsWith('ERR:')) { console.error('BUNDLE GAGAL:', bundle); process.exit(1); }
console.log(`bundle OK: ${bundle.length} byte JS, three=${bundle.startsWith('/*c2v-three*/')}`);

const vendor = bundle.startsWith('/*c2v-three*/')
  ? `<script>${readFileSync(join(repo, 'Code2Video/Vendor/three-vendor.js'), 'utf8')}</script>`
  : '';
const html = `<!doctype html><html><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<style>html,body{margin:0;padding:0;background:#000;height:100%;overflow:hidden}
#root{position:absolute;inset:0}canvas{width:100%;height:100%;display:block}</style>
</head><body><div id="root"></div>${vendor}<script>${bundle}</script></body></html>`;

let chromium;
try {
  const { createRequire } = await import('node:module');
  ({ chromium } = createRequire(import.meta.url)('playwright-core'));
}
catch { console.error('playwright-core tidak ada: npm i playwright-core (di folder mana pun, NODE_PATH)'); process.exit(1); }
const candidates = [
  process.env.CHROME_PATH,
  join(homedir(), '.cache/ms-playwright/chromium-1148/chrome-linux/chrome'),
  join(homedir(), '.cache/ms-playwright/chromium_headless_shell-1148/chrome-linux/headless_shell'),
].filter(Boolean);
const executablePath = candidates.find((p) => existsSync(p));
const browser = await chromium.launch({
  executablePath,
  args: ['--use-gl=angle', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--no-sandbox'],
});
const page = await browser.newPage({ viewport: { width: 360, height: 640 } });
page.on('pageerror', (e) => console.error('PAGEERROR:', e.message));
page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') console.error('CONSOLE', m.type(), m.text()); });
await page.setContent(html, { waitUntil: 'load' });

const cfgRaw = await page.evaluate(() => window.__getConfig());
console.log('config:', cfgRaw);
const cfg = JSON.parse(cfgRaw);

let failed = false;
for (const frame of frames) {
  const t0 = Date.now();
  const res = await page.evaluate(async (f) => {
    const url = window.__capture(f);
    if (!url.startsWith('data:image/jpeg')) return { error: url.slice(0, 200) };
    const img = new Image();
    await new Promise((ok, err) => { img.onload = ok; img.onerror = err; img.src = url; });
    const c = document.createElement('canvas');
    c.width = 108; c.height = 192;
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0, 108, 192);
    const d = g.getImageData(0, 0, 108, 192).data;
    let sum = 0, sum2 = 0, n = 0, bright = 0;
    for (let i = 0; i < d.length; i += 4) {
      const v = (d[i] + d[i + 1] + d[i + 2]) / 3;
      sum += v; sum2 += v * v; n++;
      if (v > 40) bright++;
    }
    const mean = sum / n;
    return {
      url, length: url.length, width: img.width, height: img.height,
      mean: +mean.toFixed(2), variance: +(sum2 / n - mean * mean).toFixed(1),
      brightPct: +(bright / n * 100).toFixed(1),
    };
  }, frame);
  const ms = Date.now() - t0;
  if (res.error) { console.error(`frame ${frame}: GAGAL ${res.error}`); failed = true; continue; }
  const file = join(outdir, `frame-${frame}.jpg`);
  writeFileSync(file, Buffer.from(res.url.split(',')[1], 'base64'));
  console.log(`frame ${frame}: ${res.width}x${res.height} jpeg ${res.length} char, mean=${res.mean} var=${res.variance} bright=${res.brightPct}% ${ms}ms -> ${file}`);
  if (res.width !== cfg.width || res.height !== cfg.height) { console.error('  ukuran salah'); failed = true; }
  if (res.variance < 50) { console.error('  varians terlalu kecil (frame kosong/hitam?)'); failed = true; }
}
await browser.close();
if (failed) process.exit(1);
console.log('SEMUA FRAME OK');
