import readline from 'node:readline';
import {
  TikTokLiveConnection,
  ControlEvent,
  WebcastEvent,
  SignConfig,
  RoomIdRouteConfig,
  VERSION as CONNECTOR_VERSION,
} from 'tiktok-live-connector';
import {
  normalizeGiftEvent,
  normalizeLikeEvent,
  normalizeViewerCount,
  normalizeAvailableGifts,
  normalizeChatEvent,
  normalizeSocialEvent,
  formatFriendlyError,
} from './normalize.mjs';

// Keep stdout strictly clean for JSONL IPC; redirect stray library console output to stderr.
const rawStdoutWrite = process.stdout.write.bind(process.stdout);
console.log = (...args) => process.stderr.write(args.join(' ') + '\n');
console.info = (...args) => process.stderr.write(args.join(' ') + '\n');
console.warn = (...args) => process.stderr.write(args.join(' ') + '\n');

function emit(obj) {
  try {
    rawStdoutWrite(JSON.stringify(obj) + '\n');
  } catch (err) {
    process.stderr.write(`emit error: ${err?.message || err}\n`);
  }
}

let activeConn = null;
let reconnectTimer = null;
let sessionGen = 0;
let activeParams = null;
let backoffMs = 5000;

function clearReconnectTimer() {
  if (reconnectTimer) {
    clearTimeout(reconnectTimer);
    reconnectTimer = null;
  }
}

async function teardownConnection() {
  clearReconnectTimer();
  const prev = activeConn;
  activeConn = null;
  if (prev) {
    try {
      prev.removeAllListeners();
      await prev.disconnect();
    } catch {
      // Ignore disconnect errors during teardown
    }
  }
}

/**
 * Fast primary roomId lookup directly from TikTok's public api-live endpoint
 * with a crisp desktop User-Agent (avoids slow HTML scraping & Euler Business 401 fallback).
 */
async function resolveRoomIdFast(username) {
  const url = `https://www.tiktok.com/api-live/user/room/?aid=1988&sourceType=54&uniqueId=${encodeURIComponent(username)}`;
  const headers = {
    'User-Agent':
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
    Accept: 'application/json, text/plain, */*',
    Referer: 'https://www.tiktok.com/',
  };
  for (let attempt = 0; attempt < 2; attempt++) {
    try {
      const resp = await fetch(url, { headers, signal: AbortSignal.timeout(7000) });
      if (!resp.ok) continue;
      const json = await resp.json();
      const user = json?.data?.user;
      const liveRoom = json?.data?.liveRoom;
      const roomId = String(user?.roomId || liveRoom?.roomId || '').trim();
      const status = Number(liveRoom?.status ?? user?.status ?? 0);
      if (status === 4) {
        return { offline: true, roomId: '' };
      }
      if (/^\d{10,}$/.test(roomId)) {
        return { offline: false, roomId };
      }
    } catch {
      // Retry once before letting TikTokLiveConnection try its own routes
    }
    if (attempt === 0) await new Promise((r) => setTimeout(r, 400));
  }
  return { offline: false, roomId: '' };
}

function scheduleReconnect(gen, params) {
  if (gen !== sessionGen || !activeParams) return;
  clearReconnectTimer();
  const waitSec = Math.round(backoffMs / 1000);
  emit({
    type: 'status',
    state: 'connecting',
    username: params.username,
    roomId: '',
    message: `Tự kết nối lại @${params.username} sau ${waitSec}s…`,
  });
  reconnectTimer = setTimeout(() => {
    reconnectTimer = null;
    if (gen !== sessionGen) return;
    attemptConnect(gen, params);
  }, backoffMs);
  backoffMs = Math.min(backoffMs * 2, 30000);
}

async function attemptConnect(gen, params) {
  if (gen !== sessionGen) return;
  await teardownConnection();
  if (gen !== sessionGen) return;

  const { username, apiKey, signUrl, sessionId, ttTargetIdc } = params;
  const basePath =
    typeof signUrl === 'string' && /^https?:\/\//i.test(signUrl.trim())
      ? signUrl.trim().replace(/\/+$/, '')
      : 'https://api.eulerstream.com';

  // Reset cached EulerStream SDK instances so updated or cleared keys take effect immediately.
  SignConfig.basePath = basePath;
  SignConfig.apiKey = apiKey ? String(apiKey).trim() : undefined;
  SignConfig.cachedInstances = undefined;
  // Never call Euler's paid Business-plan roomId fallback when running in free mode.
  RoomIdRouteConfig.skipFetchRoomIdFromEulerRoute = !SignConfig.apiKey;

  const options = {
    processInitialData: false,
    fetchRoomInfoOnConnect: true,
    // Keep false in free public mode to avoid EulerStream 401 on `/tiktok/sign_url`.
    enableExtendedGiftInfo: Boolean(SignConfig.apiKey),
  };
  if (SignConfig.apiKey) {
    options.apiKey = SignConfig.apiKey;
  }
  if (sessionId && String(sessionId).trim()) {
    options.session = {
      cookie: {
        type: 'cookie',
        value: {
          sessionId: String(sessionId).trim(),
          ttTargetIdc: String(ttTargetIdc || 'useast5').trim() || 'useast5',
        },
      },
    };
  }

  emit({
    type: 'status',
    state: 'connecting',
    username,
    roomId: '',
    message: `Đang kết nối phiên LIVE @${username}…`,
  });

  // Fast direct roomId resolution so first-try connects succeed immediately.
  const fast = await resolveRoomIdFast(username);
  if (gen !== sessionGen) return;
  if (fast.offline) {
    const msg = `Kênh @${username} hiện chưa phát LIVE hoặc đã kết thúc phiên LIVE.`;
    emit({
      type: 'status',
      state: 'error',
      username,
      roomId: '',
      message: msg,
      error: msg,
    });
    scheduleReconnect(gen, params);
    return;
  }

  let conn;
  try {
    conn = new TikTokLiveConnection(username, options);
  } catch (err) {
    emit({
      type: 'status',
      state: 'error',
      username,
      roomId: '',
      message: formatFriendlyError(err, username),
      error: formatFriendlyError(err, username),
    });
    return;
  }
  activeConn = conn;
  let streamEnded = false;

  conn.on(WebcastEvent.GIFT, (raw) => {
    if (gen !== sessionGen) return;
    const data = normalizeGiftEvent(raw);
    if (data) emit({ type: 'gift', data });
  });

  conn.on(WebcastEvent.LIKE, (raw) => {
    if (gen !== sessionGen) return;
    const data = normalizeLikeEvent(raw);
    if (data) emit({ type: 'like', data });
  });

  conn.on(WebcastEvent.CHAT, (raw) => {
    if (gen !== sessionGen) return;
    const data = normalizeChatEvent(raw);
    if (data) emit({ type: 'chat', data });
  });

  conn.on(WebcastEvent.FOLLOW, (raw) => {
    if (gen !== sessionGen) return;
    const data = normalizeSocialEvent(raw, 'follow');
    if (data) emit({ type: 'follow', data });
  });

  conn.on(WebcastEvent.SHARE, (raw) => {
    if (gen !== sessionGen) return;
    const data = normalizeSocialEvent(raw, 'share');
    if (data) emit({ type: 'share', data });
  });

  conn.on(WebcastEvent.MEMBER, (raw) => {
    if (gen !== sessionGen) return;
    const data = normalizeSocialEvent(raw, 'member');
    if (data) emit({ type: 'member', data });
  });

  conn.on(WebcastEvent.ROOM_USER, (raw) => {
    if (gen !== sessionGen) return;
    const count = normalizeViewerCount(raw);
    if (count !== null) emit({ type: 'viewers', count });
  });

  conn.on(WebcastEvent.STREAM_END, () => {
    if (gen !== sessionGen) return;
    streamEnded = true;
    activeParams = null;
    clearReconnectTimer();
    emit({
      type: 'status',
      state: 'stream_end',
      username,
      roomId: '',
      message: `Phiên LIVE @${username} đã kết thúc.`,
    });
  });

  conn.on(ControlEvent.DISCONNECTED, () => {
    if (gen !== sessionGen) return;
    if (streamEnded || !activeParams) return;
    scheduleReconnect(gen, params);
  });

  conn.on(ControlEvent.ERROR, (err) => {
    if (gen !== sessionGen) return;
    const detail = err?.info ? `${err.info}: ${err?.exception?.message || ''}` : String(err?.message || err);
    process.stderr.write(`[bridge error] ${detail}\n`);
  });

  try {
    const state = await conn.connect(fast.roomId || undefined);
    if (gen !== sessionGen) {
      await conn.disconnect().catch(() => {});
      return;
    }
    backoffMs = 5000;
    const roomId = String(state?.roomId ?? conn.roomId ?? fast.roomId ?? '');
    if (state?.availableGifts) {
      const items = normalizeAvailableGifts(state.availableGifts);
      if (items.length) emit({ type: 'gifts_catalog', items });
    }
    // Always fetch full regional VN + room gift catalog asynchronously (works even in free public mode!)
    void fetchGiftsFromTikTok(roomId, conn);
    emit({
      type: 'status',
      state: 'connected',
      username,
      roomId,
      message: `Đang theo dõi LIVE @${username}`,
    });
  } catch (err) {
    if (gen !== sessionGen) return;
    const friendly = formatFriendlyError(err, username);
    emit({
      type: 'status',
      state: 'error',
      username,
      roomId: '',
      message: friendly,
      error: friendly,
    });
    if (err?.name === 'InvalidUniqueIdError') {
      activeParams = null;
      return;
    }
    scheduleReconnect(gen, params);
  }
}

async function fetchGiftsFromTikTok(roomId = '', conn = activeConn) {
  const byId = new Map();
  const absorb = (raw, preferVi = false) => {
    const items = normalizeAvailableGifts(raw);
    for (const item of items) {
      const prev = byId.get(item.id);
      if (!prev) {
        byId.set(item.id, item);
      } else {
        byId.set(item.id, {
          ...prev,
          name: prev.name || item.name,
          vi: preferVi && item.vi ? item.vi : prev.vi || item.vi,
          coins: item.coins > 0 ? item.coins : prev.coins,
          src: item.src || prev.src,
        });
      }
    }
  };

  const headers = {
    'User-Agent':
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
    Accept: 'application/json, text/plain, */*',
    Referer: 'https://www.tiktok.com/',
  };
  const roomQuery = roomId ? `&room_id=${encodeURIComponent(roomId)}` : '';
  const endpoints = [
    [`https://webcast.tiktok.com/webcast/gift/list/?aid=1988&app_language=vi-VN&region=VN${roomQuery}`, true],
    [`https://webcast.tiktok.com/webcast/gift/list/?aid=1988&app_language=en&region=US${roomQuery}`, false],
  ];
  for (const [url, isVi] of endpoints) {
    try {
      const resp = await fetch(url, { headers, signal: AbortSignal.timeout(9000) });
      if (resp.ok) {
        const json = await resp.json();
        absorb(json, isVi);
      }
    } catch {
      // Non-fatal: continue with next source
    }
  }
  if (conn && typeof conn.fetchAvailableGifts === 'function') {
    try {
      const liveList = await conn.fetchAvailableGifts();
      absorb(liveList, true);
    } catch {
      // Non-fatal in free mode when Euler signing is required
    }
  }
  if (byId.size > 0) {
    emit({ type: 'gifts_catalog', items: [...byId.values()] });
  }
  return byId.size;
}

async function handleCommand(msg) {
  if (!msg || typeof msg !== 'object') return;
  switch (msg.cmd) {
    case 'ping':
      emit({ type: 'pong', connectorVersion: CONNECTOR_VERSION || '2.6.0' });
      break;
    case 'fetch_gifts': {
      const rid = String(msg.roomId || activeConn?.roomId || '');
      await fetchGiftsFromTikTok(rid, activeConn);
      break;
    }
    case 'connect': {
      const username = String(msg.username || '').trim().replace(/^@+/, '');
      if (!username) {
        emit({
          type: 'status',
          state: 'error',
          username: '',
          roomId: '',
          message: 'Thiếu TikTok username.',
          error: 'Thiếu TikTok username.',
        });
        return;
      }
      sessionGen += 1;
      backoffMs = 5000;
      activeParams = {
        username,
        apiKey: msg.apiKey || null,
        signUrl: msg.signUrl || 'https://api.eulerstream.com',
        sessionId: msg.sessionId || null,
        ttTargetIdc: msg.ttTargetIdc || null,
      };
      await attemptConnect(sessionGen, activeParams);
      break;
    }
    case 'disconnect':
      sessionGen += 1;
      activeParams = null;
      await teardownConnection();
      emit({
        type: 'status',
        state: 'disconnected',
        username: '',
        roomId: '',
        message: 'Đã ngắt kết nối TikTok LIVE.',
      });
      break;
    case 'shutdown':
      sessionGen += 1;
      activeParams = null;
      await teardownConnection();
      process.exit(0);
      break;
    default:
      break;
  }
}

process.on('uncaughtException', (err) => {
  process.stderr.write(`[uncaughtException] ${err?.stack || err}\n`);
});
process.on('unhandledRejection', (err) => {
  process.stderr.write(`[unhandledRejection] ${err?.stack || err}\n`);
});

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  const trimmed = line.trim();
  if (!trimmed) return;
  try {
    const parsed = JSON.parse(trimmed);
    void handleCommand(parsed);
  } catch (err) {
    process.stderr.write(`[bad json] ${err?.message}\n`);
  }
});
rl.on('close', async () => {
  sessionGen += 1;
  activeParams = null;
  await teardownConnection();
  process.exit(0);
});

emit({ type: 'ready', connectorVersion: CONNECTOR_VERSION || '2.6.0' });
