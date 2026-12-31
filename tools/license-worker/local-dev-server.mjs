#!/usr/bin/env node
/**
 * Local DEV license server matching `worker.js` 1:1.
 * Backed by local `config/keys-registry.json` and Ed25519 private key `.pk8`.
 */
import http from 'node:http';
import fs from 'node:fs';
import path from 'node:path';
import crypto from 'node:crypto';
import { fileURLToPath } from 'node:url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(__dirname, '../..');
const PORT = Number(process.env.FGS_LICENSE_PORT || 8788);
const REGISTRY_PATH = process.env.FGS_KEYS_REGISTRY || path.join(REPO_ROOT, 'config', 'keys-registry.json');
const PRIV_KEY_PATH = process.env.FGS_LICENSE_KEY_PATH || 'C:\\Users\\NTH\\.fgs-release-keys\\fgs-license-ed25519.pk8';

const privKey = crypto.createPrivateKey({
  key: fs.readFileSync(PRIV_KEY_PATH),
  format: 'der',
  type: 'pkcs8',
});

function isValidHash(v) {
  return typeof v === 'string' && /^[0-9a-f]{64}$/i.test(v);
}

function isValidHwid(arr) {
  return (
    Array.isArray(arr) &&
    arr.length === 4 &&
    arr.every((s) => typeof s === 'string' && s.length >= 16 && s.length <= 128 && /^[0-9a-f]+$/i.test(s))
  );
}

function countHwidMatches(a, b) {
  if (!Array.isArray(a) || !Array.isArray(b) || a.length !== 4 || b.length !== 4) return 0;
  let hits = 0;
  for (let i = 0; i < 4; i++) {
    if (a[i] && b[i] && a[i].toLowerCase() === b[i].toLowerCase()) hits++;
  }
  return hits;
}

function signCert(cert) {
  const canonical = `FGS-LIC-v1|${cert.keyHash}|${cert.tier}|${cert.hwid[0]}|${cert.hwid[1]}|${cert.hwid[2]}|${cert.hwid[3]}|${cert.boundAt}`;
  return crypto.sign(null, Buffer.from(canonical, 'utf8'), privKey).toString('base64');
}

function readRegistry() {
  return JSON.parse(fs.readFileSync(REGISTRY_PATH, 'utf8'));
}

function writeRegistryAtomic(registry) {
  const tmp = `${REGISTRY_PATH}.tmp`;
  fs.writeFileSync(tmp, JSON.stringify(registry, null, 2) + '\n', 'utf8');
  fs.renameSync(tmp, REGISTRY_PATH);
}

function sendJson(res, status, data) {
  const body = JSON.stringify(data);
  res.writeHead(status, {
    'content-type': 'application/json; charset=utf-8',
    'cache-control': 'no-store',
    'access-control-allow-origin': '*',
    'content-length': Buffer.byteLength(body),
  });
  res.end(body);
}

const server = http.createServer((req, res) => {
  if (req.method === 'OPTIONS') {
    res.writeHead(204, {
      'access-control-allow-origin': '*',
      'access-control-allow-methods': 'GET, POST, OPTIONS',
      'access-control-allow-headers': 'content-type',
    });
    res.end();
    return;
  }

  const url = new URL(req.url || '/', `http://127.0.0.1:${PORT}`);
  if (req.method === 'GET' && url.pathname === '/health') {
    sendJson(res, 200, { ok: true, service: 'fgs-license-local-dev', registry: REGISTRY_PATH });
    return;
  }

  if (req.method === 'POST' && (url.pathname === '/activate' || url.pathname === '/')) {
    const chunks = [];
    req.on('data', (c) => chunks.push(c));
    req.on('end', () => {
      try {
        const body = JSON.parse(Buffer.concat(chunks).toString('utf8'));
        const keyHash = String(body?.keyHash || '').trim().toLowerCase();
        const hwid = Array.isArray(body?.hwid)
          ? body.hwid.map((s) => String(s || '').trim().toLowerCase())
          : null;

        if (!isValidHash(keyHash) || !isValidHwid(hwid)) {
          sendJson(res, 400, { ok: false, code: 'INVALID_PARAMS', message: 'Mã key hoặc mã phần cứng không hợp lệ.' });
          return;
        }

        const registry = readRegistry();
        const entry = registry?.keys?.[keyHash];
        if (!entry) {
          sendJson(res, 404, { ok: false, code: 'KEY_NOT_FOUND', message: 'Key không tồn tại trong danh sách bản quyền.' });
          return;
        }
        if (entry.status !== 'active') {
          sendJson(res, 403, { ok: false, code: 'KEY_REVOKED', message: 'Key bản quyền này đã bị thu hồi hoặc tạm khóa.' });
          return;
        }

        const nowIso = new Date().toISOString();
        const tier = entry.tier === 'standard' ? 'standard' : 'pro';
        let boundAt = entry.boundAt || nowIso;

        if (!entry.hwid) {
          entry.hwid = hwid;
          entry.boundAt = boundAt;
          writeRegistryAtomic(registry);
          console.log(`[license-dev] BOUND key ${keyHash.slice(0, 12)}... at ${boundAt}`);
        } else {
          const matches = countHwidMatches(entry.hwid, hwid);
          if (matches < 3) {
            console.log(`[license-dev] REJECTED key ${keyHash.slice(0, 12)}... (other machine: ${matches}/4 matches)`);
            sendJson(res, 403, {
              ok: false,
              code: 'KEY_BOUND_OTHER_MACHINE',
              message: 'Key này đã được kích hoạt trên một thiết bị khác. Mỗi key chỉ dùng cho 1 máy duy nhất.',
            });
            return;
          }
          console.log(`[license-dev] RE-ACTIVATED same machine key ${keyHash.slice(0, 12)}... (${matches}/4 matches)`);
        }

        const cert = { version: 1, keyHash, tier, hwid, boundAt, issuedAt: nowIso };
        const signature = signCert(cert);
        sendJson(res, 200, { ok: true, cert, signature });
      } catch (err) {
        sendJson(res, 400, { ok: false, code: 'BAD_REQUEST', message: String(err?.message || err) });
      }
    });
    return;
  }

  sendJson(res, 404, { ok: false, code: 'NOT_FOUND', message: 'Endpoint không tồn tại.' });
});

server.listen(PORT, '127.0.0.1', () => {
  console.log(`[fgs-license-local-dev] Listening on http://127.0.0.1:${PORT}/activate`);
  console.log(`[fgs-license-local-dev] Registry: ${REGISTRY_PATH}`);
});
