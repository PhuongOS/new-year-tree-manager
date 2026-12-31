/**
 * Normalizes zerodytrash/TikTok-Live-Connector v2.6.0 protobuf events
 * into the deterministic flat payload contract expected by `native/src/live.rs`.
 */

function asString(val) {
  if (val === null || val === undefined) return '';
  if (typeof val === 'bigint') return val.toString();
  return String(val);
}

function asNumber(val, fallback = 0) {
  if (typeof val === 'bigint') {
    const n = Number(val);
    return Number.isFinite(n) && n >= 0 ? n : fallback;
  }
  const n = Number(val);
  return Number.isFinite(n) && n >= 0 ? n : fallback;
}

export function firstHttpsUrl(...sources) {
  for (const src of sources) {
    if (!src) continue;
    if (typeof src === 'string') {
      if (src.startsWith('https://')) return src;
      continue;
    }
    if (Array.isArray(src)) {
      const hit = firstHttpsUrl(...src);
      if (hit) return hit;
      continue;
    }
    if (typeof src === 'object') {
      const hit = firstHttpsUrl(src.url, src.urlList, src.url_list, src.imageUrl, src.uri);
      if (hit) return hit;
    }
  }
  return '';
}

export function extractUser(raw) {
  const user = raw?.user && typeof raw.user === 'object' ? raw.user : raw || {};
  const userId = asString(user.userId ?? user.idStr ?? user.id ?? raw?.userId);
  const uniqueId = asString(user.uniqueId ?? user.displayId ?? raw?.uniqueId);
  const nickname = asString(user.nickname ?? user.nickName ?? raw?.nickname) || uniqueId || 'Khán giả';
  const avatarUrl = firstHttpsUrl(
    raw?.avatarUrl,
    raw?.profilePictureUrl,
    user.profilePictureUrl,
    user.profilePicture,
    user.avatarThumb,
    user.avatarMedium,
    user.avatarLarge,
  );
  return { userId, uniqueId, nickname, avatarUrl };
}

export function normalizeGiftEvent(raw) {
  if (!raw || typeof raw !== 'object') return null;
  const { userId, uniqueId, nickname, avatarUrl } = extractUser(raw);
  const details = raw.giftDetails && typeof raw.giftDetails === 'object' ? raw.giftDetails : {};
  const ext = raw.extendedGiftInfo && typeof raw.extendedGiftInfo === 'object' ? raw.extendedGiftInfo : {};
  const giftObj = raw.gift && typeof raw.gift === 'object' ? raw.gift : {};

  const giftId = asString(raw.giftId ?? details.id ?? giftObj.id ?? ext.id);
  const giftName =
    asString(details.giftName ?? raw.giftName ?? giftObj.name ?? ext.name) || 'Quà TikTok';
  const giftPictureUrl = firstHttpsUrl(
    details.giftImage,
    raw.giftPictureUrl,
    giftObj.image,
    ext.image,
    details.icon,
  );
  const diamondCount = asNumber(
    details.diamondCount ?? raw.diamondCount ?? giftObj.diamondCount ?? ext.diamond_count ?? ext.diamondCount,
    0,
  );
  const giftType = asNumber(
    details.giftType ?? raw.giftType ?? giftObj.type ?? ext.type,
    0,
  );
  const repeatCount = Math.max(
    1,
    asNumber(raw.repeatCount ?? raw.comboCount ?? giftObj.repeatCount, 1),
  );
  const repeatEnd = Boolean(raw.repeatEnd === true || raw.repeatEnd === 1 || raw.repeatEnd === '1');
  const groupId = asString(raw.groupId ?? raw.group_id);
  const msgId = asString(raw.common?.msgId ?? raw.msgId ?? raw.msg_id);

  return {
    userId: userId || uniqueId,
    uniqueId,
    username: uniqueId,
    nickname,
    avatarUrl,
    profilePictureUrl: avatarUrl,
    giftId,
    giftName,
    giftPictureUrl,
    diamondCount,
    giftType,
    repeatCount,
    repeatEnd,
    groupId,
    msgId,
  };
}

export function normalizeLikeEvent(raw) {
  if (!raw || typeof raw !== 'object') return null;
  const { userId, uniqueId, nickname, avatarUrl } = extractUser(raw);
  const likeCount = asNumber(raw.likeCount ?? raw.count, 0);
  const totalLikeCount = asNumber(raw.totalLikeCount ?? raw.totalLikes ?? raw.likeTotal, 0);
  if (likeCount === 0 && totalLikeCount === 0) return null;
  return {
    userId: userId || uniqueId,
    uniqueId,
    nickname,
    avatarUrl,
    likeCount,
    totalLikeCount,
  };
}

export function normalizeViewerCount(raw) {
  if (!raw || typeof raw !== 'object') return null;
  const count = asNumber(raw.viewerCount ?? raw.viewer_count ?? raw.total, -1);
  return count >= 0 ? count : null;
}

export function normalizeChatEvent(raw) {
  if (!raw || typeof raw !== 'object') return null;
  const comment = asString(raw.comment ?? raw.content ?? raw.text).trim();
  if (!comment) return null;
  const { userId, uniqueId, nickname, avatarUrl } = extractUser(raw);
  const msgId = asString(raw.common?.msgId ?? raw.msgId ?? raw.msg_id);
  return {
    userId: userId || uniqueId,
    uniqueId,
    username: uniqueId,
    nickname,
    avatarUrl,
    comment,
    msgId,
  };
}

export function normalizeSocialEvent(raw, kind) {
  if (!raw || typeof raw !== 'object') return null;
  const { userId, uniqueId, nickname, avatarUrl } = extractUser(raw);
  const msgId = asString(raw.common?.msgId ?? raw.msgId ?? raw.msg_id);
  return {
    userId: userId || uniqueId,
    uniqueId,
    username: uniqueId,
    nickname,
    avatarUrl,
    action: kind,
    msgId,
  };
}

export function normalizeAvailableGifts(raw) {
  const flat = [];
  const pushArr = (a) => {
    if (Array.isArray(a)) {
      for (const item of a) flat.push(item);
    }
  };
  if (Array.isArray(raw)) pushArr(raw);
  else if (raw && typeof raw === 'object') {
    pushArr(raw.gifts);
    pushArr(raw.data?.gifts);
    const pages = Array.isArray(raw.pages)
      ? raw.pages
      : Array.isArray(raw.data?.pages)
      ? raw.data.pages
      : [];
    for (const page of pages) pushArr(page?.gifts);
  }
  const seen = new Set();
  const out = [];
  for (const item of flat) {
    if (!item || typeof item !== 'object') continue;
    const id = asString(item.id ?? item.gift_id ?? item.giftId);
    if (!id || seen.has(id)) continue;
    const name = asString(item.name ?? item.giftName);
    const src = firstHttpsUrl(item.image, item.icon, item.giftPictureUrl, item.giftImage);
    if (!name || !src) continue;
    seen.add(id);
    out.push({
      id,
      name,
      vi: name,
      coins: asNumber(item.diamond_count ?? item.diamondCount ?? item.coins, 1),
      src,
    });
  }
  return out;
}

export function formatFriendlyError(err, username) {
  const name = err?.name || '';
  const msg = asString(err?.message || err);
  const full = `${name}: ${msg}`.toLowerCase();
  if (
    name === 'UserOfflineError' ||
    full.includes('offline') ||
    full.includes('not live') ||
    full.includes("isn't online")
  ) {
    return `Kênh @${username} hiện chưa phát LIVE hoặc đã kết thúc phiên LIVE.`;
  }
  if (name === 'SignatureRateLimitError' || full.includes('429') || full.includes('rate limit')) {
    return 'Máy chủ ký TikTok đang bị giới hạn tần suất (429). Hãy chờ vài giây hoặc nhập EulerStream API Key ở mục Cài đặt nâng cao.';
  }
  if (name === 'InvalidUniqueIdError') {
    return `Tên kênh @${username} không hợp lệ. Vui lòng kiểm tra lại TikTok username.`;
  }
  if (name === 'PremiumFeatureError' || full.includes('401') || full.includes('403')) {
    return `Máy chủ ký TikTok yêu cầu xác thực (${msg}). Hãy kiểm tra API Key EulerStream hoặc thử lại sau.`;
  }
  return `Không kết nối được TikTok LIVE (@${username}): ${msg || name || 'Lỗi không xác định'}`;
}
