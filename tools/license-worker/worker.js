/**
 * Festival Gift Studio — Cloudflare Worker License Relay (Auto-HWID 1-Machine Lock).
 *
 * Security model:
 * - GitHub stores ONLY SHA-256 hashes of the 500 keys (`config/keys-registry.json`).
 * - The scoped GitHub PAT (`GITHUB_TOKEN`) and Ed25519 signing private key
 *   (`LICENSE_ED25519_PKCS8_B64`) live ONLY in Cloudflare Worker Secrets — NEVER in the .exe!
 * - First activation of a key automatically binds the user's 4-signal HWID to GitHub.
 * - Re-activating the same key on the same machine (>= 3/4 HWID signals match) succeeds forever.
 * - Activating the same key on any other machine (< 3/4 signals match) returns 403.
 */

const JSON_HEADERS = {
  'content-type': 'application/json; charset=utf-8',
  'cache-control': 'no-store',
  'access-control-allow-origin': '*',
  'access-control-allow-methods': 'GET, POST, OPTIONS',
  'access-control-allow-headers': 'content-type',
};

function jsonResp(body, status = 200) {
  return new Response(JSON.stringify(body), { status, headers: JSON_HEADERS });
}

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

function b64ToBytes(b64) {
  const bin = atob(b64.replace(/\s+/g, ''));
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

function bytesToB64(bytes) {
  let bin = '';
  for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
  return btoa(bin);
}

function utf8ToB64(str) {
  return bytesToB64(new TextEncoder().encode(str));
}

function b64ToUtf8(b64) {
  return new TextDecoder().decode(b64ToBytes(b64));
}

async function signLicenseCert(pkcs8B64, cert) {
  const key = await crypto.subtle.importKey(
    'pkcs8',
    b64ToBytes(pkcs8B64),
    { name: 'Ed25519' },
    false,
    ['sign'],
  );
  const canonical = `FGS-LIC-v1|${cert.keyHash}|${cert.tier}|${cert.hwid[0]}|${cert.hwid[1]}|${cert.hwid[2]}|${cert.hwid[3]}|${cert.boundAt}`;
  const sigBuf = await crypto.subtle.sign('Ed25519', key, new TextEncoder().encode(canonical));
  return bytesToB64(new Uint8Array(sigBuf));
}

async function githubFetchRegistry(env) {
  const owner = env.GITHUB_OWNER || 'PhuongOS';
  const repo = env.GITHUB_REPO || 'new-year-tree-manager';
  const filePath = env.GITHUB_PATH || 'config/keys-registry.json';
  const branch = env.GITHUB_BRANCH || 'main';
  const url = `https://api.github.com/repos/${owner}/${repo}/contents/${filePath}?ref=${encodeURIComponent(branch)}`;
  const res = await fetch(url, {
    headers: {
      authorization: `Bearer ${env.GITHUB_TOKEN}`,
      accept: 'application/vnd.github+json',
      'user-agent': 'FGS-License-Worker/1.0',
      'x-github-api-version': '2022-11-28',
    },
  });
  if (!res.ok) {
    throw new Error(`GitHub GET failed (${res.status}): ${await res.text()}`);
  }
  const data = await res.json();
  const parsed = JSON.parse(b64ToUtf8(data.content));
  return { registry: parsed, sha: data.sha };
}

async function githubPutRegistry(env, registry, sha, message) {
  const owner = env.GITHUB_OWNER || 'PhuongOS';
  const repo = env.GITHUB_REPO || 'new-year-tree-manager';
  const filePath = env.GITHUB_PATH || 'config/keys-registry.json';
  const branch = env.GITHUB_BRANCH || 'main';
  const url = `https://api.github.com/repos/${owner}/${repo}/contents/${filePath}`;
  const body = {
    message,
    content: utf8ToB64(JSON.stringify(registry, null, 2) + '\n'),
    sha,
    branch,
  };
  const res = await fetch(url, {
    method: 'PUT',
    headers: {
      authorization: `Bearer ${env.GITHUB_TOKEN}`,
      accept: 'application/vnd.github+json',
      'content-type': 'application/json',
      'user-agent': 'FGS-License-Worker/1.0',
      'x-github-api-version': '2022-11-28',
    },
    body: JSON.stringify(body),
  });
  return res;
}

async function handleActivate(request, env) {
  if (!env.GITHUB_TOKEN || !env.LICENSE_ED25519_PKCS8_B64) {
    return jsonResp(
      { ok: false, code: 'SERVER_MISCONFIGURED', message: 'Máy chủ kích hoạt chưa được cấu hình bí mật.' },
      500,
    );
  }

  let body;
  try {
    body = await request.json();
  } catch {
    return jsonResp({ ok: false, code: 'BAD_JSON', message: 'Dữ liệu yêu cầu không hợp lệ.' }, 400);
  }

  const keyHash = String(body?.keyHash || '').trim().toLowerCase();
  const hwid = Array.isArray(body?.hwid) ? body.hwid.map((s) => String(s || '').trim().toLowerCase()) : null;

  if (!isValidHash(keyHash) || !isValidHwid(hwid)) {
    return jsonResp({ ok: false, code: 'INVALID_PARAMS', message: 'Mã key hoặc mã phần cứng không hợp lệ.' }, 400);
  }

  // Retry loop handles concurrent activations causing GitHub SHA 409 conflict
  for (let attempt = 0; attempt < 3; attempt++) {
    const { registry, sha } = await githubFetchRegistry(env);
    const entry = registry?.keys?.[keyHash];

    if (!entry) {
      return jsonResp(
        { ok: false, code: 'KEY_NOT_FOUND', message: 'Key không tồn tại trong danh sách bản quyền.' },
        404,
      );
    }
    if (entry.status !== 'active') {
      return jsonResp(
        { ok: false, code: 'KEY_REVOKED', message: 'Key bản quyền này đã bị thu hồi hoặc tạm khóa.' },
        403,
      );
    }

    const nowIso = new Date().toISOString();
    const tier = entry.tier === 'standard' ? 'standard' : 'pro';
    let boundAt = entry.boundAt || nowIso;

    if (!entry.hwid) {
      // First activation: permanently bind to this machine's 4 HWID signals on GitHub
      entry.hwid = hwid;
      entry.boundAt = boundAt;
      const putRes = await githubPutRegistry(
        env,
        registry,
        sha,
        `license: bind key ${keyHash.slice(0, 10)}`,
      );
      if (putRes.status === 409) {
        continue; // Retry with latest SHA
      }
      if (!putRes.ok) {
        return jsonResp(
          { ok: false, code: 'REGISTRY_WRITE_FAILED', message: 'Không lưu được trạng thái kích hoạt lên hệ thống. Hãy thử lại.' },
          502,
        );
      }
    } else {
      const matches = countHwidMatches(entry.hwid, hwid);
      if (matches < 3) {
        return jsonResp(
          {
            ok: false,
            code: 'KEY_BOUND_OTHER_MACHINE',
            message: 'Key này đã được kích hoạt trên một thiết bị khác. Mỗi key chỉ dùng cho 1 máy duy nhất.',
          },
          403,
        );
      }
    }

    const cert = {
      version: 1,
      keyHash,
      tier,
      hwid,
      boundAt,
      issuedAt: nowIso,
    };
    const signature = await signLicenseCert(env.LICENSE_ED25519_PKCS8_B64, cert);
    return jsonResp({ ok: true, cert, signature }, 200);
  }

  return jsonResp(
    { ok: false, code: 'CONFLICT_RETRY', message: 'Hệ thống đang bận đồng bộ. Vui lòng bấm kích hoạt lại.' },
    409,
  );
}

export default {
  async fetch(request, env) {
    if (request.method === 'OPTIONS') {
      return new Response(null, { status: 204, headers: JSON_HEADERS });
    }
    const url = new URL(request.url);
    if (request.method === 'GET' && url.pathname === '/health') {
      return jsonResp({ ok: true, service: 'fgs-license-worker', version: 1 });
    }
    if (request.method === 'POST' && (url.pathname === '/activate' || url.pathname === '/')) {
      try {
        return await handleActivate(request, env);
      } catch (err) {
        return jsonResp(
          { ok: false, code: 'INTERNAL_ERROR', message: `Lỗi máy chủ kích hoạt: ${err?.message || err}` },
          500,
        );
      }
    }
    return jsonResp({ ok: false, code: 'NOT_FOUND', message: 'Endpoint không tồn tại.' }, 404);
  },
};
