#!/usr/bin/env node
// Tes generik proyek Remotion: bundle pakai Rust CLI yang sama dengan
// di HP, muat shell HTML yang sama seperti ProjectRenderer.swift,
// capture frame dan buktikan tidak kosong (statistik piksel).
//
// Pakai: node tools/test-projects.mjs <folder-proyek> [frame,frame] [outdir]
// Butuh: cargo di PATH, playwright-core (NODE_PATH), Chromium
// (env CHROME_PATH atau cache ms-playwright).
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { basename, join, relative } from 'node:path';

const root = process.argv[2];
const framesArg = process.argv[3] || 'auto';
const outdir = process.argv[4] || '/tmp/c2v-frames';
if (!root) { console.error('pakai: node tools/test-projects.mjs <folder-proyek> [frames|auto] [outdir]'); process.exit(1); }
mkdirSync(outdir, { recursive: true });

const manifest = {};
(function walk(dir) {
  for (const name of readdirSync(dir)) {
    if (name === 'node_modules' || name === '__MACOSX') continue;
    const p = join(dir, name);
    if (statSync(p).isDirectory()) walk(p);
    else if (/\.(ts|tsx|js|jsx|mjs|json|css|scss|svg)$/.test(name) && !/^(package|package-lock|tsconfig)/.test(name)) {
      manifest[relative(root, p)] = readFileSync(p, 'utf8');
    }
  }
})(root);
const manifestPath = `/tmp/c2v-manifest-${basename(root)}.json`;
writeFileSync(manifestPath, JSON.stringify(manifest));

const repo = new URL('..', import.meta.url).pathname;
const bundle = execFileSync(
  'cargo',
  ['run', '--quiet', '--manifest-path', 'rust/Cargo.toml', '--example', 'bundle_cli', '--', manifestPath],
  { cwd: repo, encoding: 'utf8', maxBuffer: 64 * 1024 * 1024 },
);
if (bundle.startsWith('ERR:')) { console.error('BUNDLE GAGAL:', bundle); process.exit(1); }
console.log(`bundle OK: ${bundle.length} byte JS, three=${bundle.startsWith('/*c2v-three*/')}`);
writeFileSync(join(outdir, 'bundle.js'), bundle);

const vendor = bundle.startsWith('/*c2v-three*/')
  ? `<script>${readFileSync(join(repo, 'Code2Video/Vendor/three-vendor.js'), 'utf8')}</script>`
  : '';
const esc = (s) => s.replace(/<\/script/gi, '<\\/script');
// Aset public/ sebagai data URI, sama seperti ProjectImport.swift
const assets = {};
const pubDir = join(root, 'public');
if (existsSync(pubDir)) {
  const mimes = {'.png':'image/png','.jpg':'image/jpeg','.jpeg':'image/jpeg','.gif':'image/gif','.webp':'image/webp','.svg':'image/svg+xml'};
  for (const name of readdirSync(pubDir)) {
    const ext = name.slice(name.lastIndexOf('.')).toLowerCase();
    if (mimes[ext]) assets[name] = `data:${mimes[ext]};base64,${readFileSync(join(pubDir, name)).toString('base64')}`;
  }
}
const html = `<!doctype html><html><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<style>html,body{margin:0;padding:0;background:#000;height:100%;overflow:hidden}
#root{position:absolute;inset:0}canvas{width:100%;height:100%;display:block}</style>
</head><body><div id="root"></div><script>window.__assets=${JSON.stringify(assets)};</script>${vendor}<script>try{${esc(bundle)}}catch(e){window.__bundleError=String(e&&e.stack||e);}</script></body></html>`;

let chromium;
try {
  const { createRequire } = await import('node:module');
  ({ chromium } = createRequire(import.meta.url)('playwright-core'));
} catch { console.error('playwright-core tidak ada (NODE_PATH)'); process.exit(1); }
const candidates = [
  process.env.CHROME_PATH,
  join(homedir(), '.cache/ms-playwright/chromium-1148/chrome-linux/chrome'),
  join(homedir(), '.cache/ms-playwright/chromium_headless_shell-1148/chrome-linux/headless_shell'),
].filter(Boolean);
const browser = await chromium.launch({
  executablePath: candidates.find((p) => existsSync(p)),
  args: ['--use-gl=angle', '--use-angle=swiftshader', '--enable-unsafe-swiftshader', '--no-sandbox'],
});
const page = await browser.newPage({ viewport: { width: 360, height: 640 } });
let pageError = null;
page.on('pageerror', (e) => { pageError = e.message; console.error('PAGEERROR:', e.message); });
await page.setContent(html, { waitUntil: 'load' });
await page.waitForTimeout(300);

const cfgRaw = await page.evaluate(() => window.__getConfig ? window.__getConfig() : 'ERR:no-__getConfig');
console.log('config:', cfgRaw);
if (cfgRaw.startsWith('ERR:')) { await browser.close(); process.exit(1); }
const cfg = JSON.parse(cfgRaw);
const frames = framesArg === 'auto'
  ? [...new Set([0, 30, Math.floor(cfg.durationInFrames / 2), cfg.durationInFrames - 1].filter((f) => f >= 0 && f < cfg.durationInFrames))]
  : framesArg.split(',').map(Number);

let failed = !!pageError;
let anyContent = false;
for (const frame of frames) {
  const t0 = Date.now();
  const res = await page.evaluate(async (f) => {
    const url = window.__capture(f);
    if (!url.startsWith('data:image/jpeg')) return { error: url.slice(0, 500) };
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
    return { url, length: url.length, width: img.width, height: img.height,
      mean: +mean.toFixed(2), variance: +(sum2 / n - mean * mean).toFixed(1),
      brightPct: +(bright / n * 100).toFixed(1), audio: window.__audioSrc };
  }, frame);
  const ms = Date.now() - t0;
  if (res.error) { console.error(`frame ${frame}: GAGAL ${res.error}`); failed = true; continue; }
  const file = join(outdir, `${basename(root)}-frame-${frame}.jpg`);
  writeFileSync(file, Buffer.from(res.url.split(',')[1], 'base64'));
  console.log(`frame ${frame}: ${res.width}x${res.height} jpeg ${res.length} char, mean=${res.mean} var=${res.variance} bright=${res.brightPct}% audio=${res.audio} ${ms}ms -> ${file}`);
  if (res.width !== cfg.width || res.height !== cfg.height) { console.error('  ukuran salah'); failed = true; }
  if (res.variance < 20) console.log('  (frame gelap: fade in/out wajar)');
  if (res.variance >= 20) anyContent = true;
}
await browser.close();
if (!anyContent) { console.error('SEMUA frame kosong/hitam'); failed = true; }
if (failed) process.exit(1);
console.log('SEMUA FRAME OK');
