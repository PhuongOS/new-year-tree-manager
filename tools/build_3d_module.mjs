#!/usr/bin/env node
/**
 * FGS 3D Module Builder CLI (`fgs-3d-module/2`)
 *
 * Modes:
 *  1) Bundle Three.js ESM (r187) into a single browser global script (`window.THREE`):
 *     node tools/build_3d_module.mjs --runtime-three <three.module.min.js> --out <three-r187.min.js>
 *
 *  2) Bundle a standalone 3D module JS (externalizing `three` -> `window.THREE`):
 *     node tools/build_3d_module.mjs --bundle-js <entry.js> --module-id <id> --out <module.js>
 *
 *  3) Build a distributable `.fgs3d` ZIP package ready to import directly into Festival Gift Studio:
 *     node tools/build_3d_module.mjs --entry <entry.js> --manifest <manifest.json> [--thumb <img.webp|png>] --out <out.fgs3d>
 */
import fs from 'node:fs';
import path from 'node:path';
import { createRequire } from 'node:module';
import zlib from 'node:zlib';

const require = createRequire(import.meta.url);
const esbuildCandidates = [
  path.resolve('tiktok-bridge/node_modules/esbuild'),
  path.resolve('node_modules/esbuild'),
];
let esbuild = null;
for (const candidate of esbuildCandidates) {
  if (fs.existsSync(candidate)) {
    esbuild = require(candidate);
    break;
  }
}
if (!esbuild) {
  esbuild = require('esbuild');
}

function argVal(name) {
  const idx = process.argv.indexOf(name);
  return idx >= 0 && idx + 1 < process.argv.length ? process.argv[idx + 1] : null;
}

/** Minimal zero-dependency ZIP creator (STORE/DEFLATE) so `.fgs3d` files work on all platforms. */
function buildZip(files) {
  const crcTable = new Uint32Array(256);
  for (let i = 0; i < 256; i++) {
    let c = i;
    for (let k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
    crcTable[i] = c >>> 0;
  }
  const crc32 = (buf) => {
    let c = 0xffffffff;
    for (let i = 0; i < buf.length; i++) c = crcTable[(c ^ buf[i]) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };

  const locals = [];
  const centrals = [];
  let offset = 0;

  for (const { name, data } of files) {
    const nameBuf = Buffer.from(name, 'utf8');
    const raw = Buffer.isBuffer(data) ? data : Buffer.from(data);
    const deflated = zlib.deflateRawSync(raw, { level: 9 });
    const useDeflate = deflated.length < raw.length;
    const payload = useDeflate ? deflated : raw;
    const method = useDeflate ? 8 : 0;
    const crc = crc32(raw);

    const local = Buffer.alloc(30 + nameBuf.length);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0x0800, 6); // UTF-8
    local.writeUInt16LE(method, 8);
    local.writeUInt16LE(0, 10);
    local.writeUInt16LE(0, 12);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(payload.length, 18);
    local.writeUInt32LE(raw.length, 22);
    local.writeUInt16LE(nameBuf.length, 26);
    local.writeUInt16LE(0, 28);
    nameBuf.copy(local, 30);
    locals.push(local, payload);

    const central = Buffer.alloc(46 + nameBuf.length);
    central.writeUInt32LE(0x02014b50, 0);
    central.writeUInt16LE(20, 4);
    central.writeUInt16LE(20, 6);
    central.writeUInt16LE(0x0800, 8);
    central.writeUInt16LE(method, 10);
    central.writeUInt16LE(0, 12);
    central.writeUInt16LE(0, 14);
    central.writeUInt32LE(crc, 16);
    central.writeUInt32LE(payload.length, 20);
    central.writeUInt32LE(raw.length, 24);
    central.writeUInt16LE(nameBuf.length, 28);
    central.writeUInt16LE(0, 30);
    central.writeUInt16LE(0, 32);
    central.writeUInt16LE(0, 34);
    central.writeUInt16LE(0, 36);
    central.writeUInt32LE(0, 38);
    central.writeUInt32LE(offset, 42);
    nameBuf.copy(central, 46);
    centrals.push(central);

    offset += local.length + payload.length;
  }

  const centralBuf = Buffer.concat(centrals);
  const eocd = Buffer.alloc(22);
  eocd.writeUInt32LE(0x06054b50, 0);
  eocd.writeUInt16LE(0, 4);
  eocd.writeUInt16LE(0, 6);
  eocd.writeUInt16LE(files.length, 8);
  eocd.writeUInt16LE(files.length, 10);
  eocd.writeUInt32LE(centralBuf.length, 12);
  eocd.writeUInt32LE(offset, 16);
  eocd.writeUInt16LE(0, 20);

  return Buffer.concat([...locals, centralBuf, eocd]);
}

function threeGlobalPlugin() {
  return {
    name: 'fgs-global-three',
    setup(build) {
      build.onResolve({ filter: /^three$/ }, () => ({ path: 'three', namespace: 'fgs-three' }));
      build.onLoad({ filter: /.*/, namespace: 'fgs-three' }, () => ({
        contents: 'module.exports = globalThis.THREE;',
        loader: 'js',
      }));
    },
  };
}

async function bundleThreeRuntime(threeEntry, outFile) {
  const abs = path.resolve(threeEntry);
  const result = await esbuild.build({
    stdin: {
      contents: `import * as T from ${JSON.stringify(abs)}; globalThis.THREE = Object.assign({}, T);`,
      resolveDir: path.dirname(abs),
      loader: 'js',
    },
    bundle: true,
    format: 'iife',
    minify: true,
    target: ['es2020'],
    write: false,
  });
  fs.mkdirSync(path.dirname(path.resolve(outFile)), { recursive: true });
  fs.writeFileSync(outFile, result.outputFiles[0].text, 'utf8');
  console.log(`Built Three.js runtime -> ${outFile} (${result.outputFiles[0].text.length} bytes)`);
}

async function bundleModuleJs(entryPath, moduleId) {
  const abs = path.resolve(entryPath);
  const result = await esbuild.build({
    stdin: {
      contents: `
import * as Mod from ${JSON.stringify(abs)};
(function() {
  const reg = (globalThis.__FGS_3D_V2__ = globalThis.__FGS_3D_V2__ || { modules: Object.create(null), register(id, m){ this.modules[id] = m; }, get(id){ return this.modules[id] || null; } });
  const exported = Mod.default && typeof Mod.default === 'object' ? Object.assign({}, Mod, Mod.default) : Mod;
  reg.register(${JSON.stringify(moduleId)}, exported);
})();
`,
      resolveDir: path.dirname(abs),
      loader: 'js',
    },
    bundle: true,
    format: 'iife',
    minify: true,
    target: ['es2020'],
    plugins: [threeGlobalPlugin()],
    write: false,
  });
  return result.outputFiles[0].text;
}

function validateManifest(m) {
  if (!m || typeof m !== 'object') throw new Error('manifest.json must be a JSON object');
  if (m.schema !== 'fgs-3d-module/2') throw new Error('manifest.schema must be "fgs-3d-module/2"');
  if (!/^[a-z0-9][a-z0-9_-]{0,63}$/.test(m.id || '')) throw new Error(`Invalid manifest.id: ${m.id}`);
  if (!['tree3d', 'actor3d'].includes(m.kind)) throw new Error(`Invalid manifest.kind: ${m.kind}`);
  if (!m.name || typeof m.name !== 'string') throw new Error('manifest.name is required');
  return m;
}

async function main() {
  const runtimeThree = argVal('--runtime-three');
  const bundleJs = argVal('--bundle-js');
  const entry = argVal('--entry');
  const out = argVal('--out');
  if (!out) {
    console.error('Missing --out <path>');
    process.exit(1);
  }

  if (runtimeThree) {
    await bundleThreeRuntime(runtimeThree, out);
    return;
  }

  if (bundleJs) {
    const moduleId = argVal('--module-id');
    if (!moduleId) {
      console.error('Missing --module-id <id> with --bundle-js');
      process.exit(1);
    }
    const js = await bundleModuleJs(bundleJs, moduleId);
    fs.mkdirSync(path.dirname(path.resolve(out)), { recursive: true });
    fs.writeFileSync(out, js, 'utf8');
    console.log(`Bundled module '${moduleId}' -> ${out} (${js.length} bytes)`);
    return;
  }

  if (entry) {
    const manifestPath = argVal('--manifest');
    if (!manifestPath) {
      console.error('Missing --manifest <manifest.json>');
      process.exit(1);
    }
    const manifest = validateManifest(JSON.parse(fs.readFileSync(manifestPath, 'utf8').replace(/^\uFEFF/, '')));
    const js = await bundleModuleJs(entry, manifest.id);
    const thumbPath = argVal('--thumb');
    const files = [
      { name: 'manifest.json', data: Buffer.from(JSON.stringify(manifest, null, 2), 'utf8') },
      { name: 'module.js', data: Buffer.from(js, 'utf8') },
    ];
    if (thumbPath && fs.existsSync(thumbPath)) {
      const ext = path.extname(thumbPath).toLowerCase();
      const thumbName = manifest.thumb && /\.(webp|png|jpg|jpeg)$/i.test(manifest.thumb)
        ? path.basename(manifest.thumb)
        : `thumb${ext === '.webp' ? '.webp' : '.png'}`;
      manifest.thumb = thumbName;
      files[0].data = Buffer.from(JSON.stringify(manifest, null, 2), 'utf8');
      files.push({ name: thumbName, data: fs.readFileSync(thumbPath) });
    }
    const zipBytes = buildZip(files);
    fs.mkdirSync(path.dirname(path.resolve(out)), { recursive: true });
    fs.writeFileSync(out, zipBytes);
    console.log(`Packaged .fgs3d '${manifest.id}' (${manifest.kind}) -> ${out} (${zipBytes.length} bytes)`);
    return;
  }

  console.error('Specify --runtime-three, --bundle-js, or --entry');
  process.exit(1);
}

main().catch((err) => {
  console.error(err?.stack || err?.message || String(err));
  process.exit(1);
});
