/**
 * Bundles `src/bridge.mjs` + `zerodytrash/TikTok-Live-Connector` into a single CJS script
 * via esbuild, then packages it as a standalone Windows Single Executable Application (SEA)
 * at `../native/runtime/fgs-tiktok-bridge.exe` so end users never need Node.js installed.
 */
import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import esbuild from 'esbuild';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, '..');
const distDir = path.join(rootDir, 'dist');
const runtimeDir = path.resolve(rootDir, '..', 'native', 'runtime');
const bundlePath = path.join(distDir, 'bridge.cjs');
const blobPath = path.join(distDir, 'sea-prep.blob');
const seaConfigPath = path.join(distDir, 'sea-config.json');
const outExe = path.join(runtimeDir, 'fgs-tiktok-bridge.exe');

fs.mkdirSync(distDir, { recursive: true });
fs.mkdirSync(runtimeDir, { recursive: true });

console.log('1/4 Bundling bridge.mjs + tiktok-live-connector with esbuild...');
await esbuild.build({
  entryPoints: [path.join(rootDir, 'src', 'bridge.mjs')],
  outfile: bundlePath,
  bundle: true,
  platform: 'node',
  target: 'node20',
  format: 'cjs',
  minify: true,
  sourcemap: false,
  logLevel: 'info',
});

console.log('2/4 Generating Node.js SEA preparation blob...');
fs.writeFileSync(
  seaConfigPath,
  JSON.stringify(
    {
      main: bundlePath,
      output: blobPath,
      disableExperimentalSEAWarning: true,
      useCodeCache: false,
    },
    null,
    2,
  ),
);
execFileSync(process.execPath, ['--experimental-sea-config', seaConfigPath], {
  stdio: 'inherit',
});

console.log('3/4 Copying Node runtime and injecting SEA blob via postject...');
fs.copyFileSync(process.execPath, outExe);

const postjectCli = path.join(rootDir, 'node_modules', 'postject', 'dist', 'cli.js');
execFileSync(
  process.execPath,
  [
    postjectCli,
    outExe,
    'NODE_SEA_BLOB',
    blobPath,
    '--sentinel-fuse',
    'NODE_SEA_FUSE_fce680ab2cc467b6e072b8b5df1996b2',
  ],
  { stdio: 'inherit' },
);

console.log('4/4 Verifying standalone fgs-tiktok-bridge.exe ping/pong...');
const check = spawnSync(outExe, [], {
  input: '{"cmd":"ping"}\n{"cmd":"shutdown"}\n',
  encoding: 'utf8',
  timeout: 15000,
});
if (check.status !== 0 || !check.stdout.includes('"type":"pong"')) {
  console.error('SEA verification failed!\nSTDOUT:', check.stdout, '\nSTDERR:', check.stderr);
  process.exit(1);
}
const mb = (fs.statSync(outExe).size / 1048576).toFixed(2);
console.log(`SUCCESS: ${outExe} (${mb} MB)`);
console.log('Verification output:', check.stdout.trim().replaceAll('\n', ' | '));
