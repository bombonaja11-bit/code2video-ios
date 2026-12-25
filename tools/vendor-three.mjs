#!/usr/bin/env node
// Unduh three.js 0.169.0 (versi di package.json Toko Penukar Ingatan)
// + examples RoomEnvironment/RoundedBoxGeometry/Reflector dari jsDelivr,
// konversi ESM -> script klasik window.__THREE + window.__THREE_EXAMPLES,
// tulis ke Code2Video/Vendor/three-vendor.js (+ LICENSE-three.txt).
// Pakai: node tools/vendor-three.mjs
import { mkdirSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

const VERSION = '0.169.0';
const base = `https://cdn.jsdelivr.net/npm/three@${VERSION}`;
async function get(path) {
  const res = await fetch(base + path);
  if (!res.ok) throw new Error(`${path}: HTTP ${res.status}`);
  return res.text();
}

let three = await get('/build/three.module.min.js');
const m = three.match(/export\{([^}]*)\};?\s*$/);
if (!m) throw new Error('daftar export three tidak ditemukan');
const pairs = m[1].split(',').map((s) => s.trim()).filter(Boolean).map((s) => {
  const p = s.split(/\s+as\s+/);
  return p.length === 2 ? `${p[1]}:${p[0]}` : `${p[0]}:${p[0]}`;
});
three = three.slice(0, m.index);

let out = `// three.js ${VERSION} (MIT, lihat LICENSE-three.txt) + examples RoomEnvironment/RoundedBoxGeometry/Reflector,\n`
  + `// dikonversi dari ESM ke script klasik: window.__THREE + window.__THREE_EXAMPLES.\n`
  + `// Regenerasi: node tools/vendor-three.mjs\n(function(){\n'use strict';\n${three}\n`
  + `window.__THREE={${pairs.join(',')}};\nwindow.__THREE_EXAMPLES={};\n`;
for (const [path, name] of [
  ['/examples/jsm/environments/RoomEnvironment.js', 'RoomEnvironment'],
  ['/examples/jsm/geometries/RoundedBoxGeometry.js', 'RoundedBoxGeometry'],
  ['/examples/jsm/objects/Reflector.js', 'Reflector'],
]) {
  let code = await get(path);
  code = code.replace(/import\s*\{([^}]*)\}\s*from\s*'three';/,
    (_, names) => `const {${names}}=window.__THREE;`);
  code = code.replace(new RegExp(`export\\s*\\{\\s*${name}\\s*\\};?`), '');
  if (/^\s*(import|export)\s/m.test(code)) throw new Error(`${name} masih punya import/export`);
  out += `(function(){\n${code}\nwindow.__THREE_EXAMPLES.${name}=${name};\n})();\n`;
}
out += '})();\n';

const dir = join(new URL('..', import.meta.url).pathname, 'Code2Video/Vendor');
mkdirSync(dir, { recursive: true });
writeFileSync(join(dir, 'three-vendor.js'), out);
writeFileSync(join(dir, 'LICENSE-three.txt'), await get('/LICENSE'));
console.log(`three-vendor.js ${out.length} byte, ${pairs.length} export`);
