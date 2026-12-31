import test from 'node:test';
import assert from 'node:assert/strict';
import {
  normalizeGiftEvent,
  normalizeLikeEvent,
  normalizeViewerCount,
  normalizeAvailableGifts,
  normalizeChatEvent,
  normalizeSocialEvent,
  formatFriendlyError,
} from '../src/normalize.mjs';

test('normalizes zerodytrash v2.6.0 WebcastGiftMessage with BigInt and nested giftDetails', () => {
  const payload = normalizeGiftEvent({
    giftId: 5655,
    repeatCount: 5,
    repeatEnd: 1,
    groupId: 9988776655443322n,
    common: { msgId: 1234567890123456789n },
    user: {
      userId: 42000123456789n,
      uniqueId: 'viewer_vn',
      nickname: 'Minh Anh',
      profilePicture: { url: ['https://p16-sign.tiktokcdn.com/av.webp'] },
    },
    giftDetails: {
      giftName: 'Rose',
      diamondCount: 1,
      giftType: 1,
      giftImage: { url: ['https://p16-webcast.tiktokcdn.com/rose.png'] },
    },
  });

  assert.equal(payload.userId, '42000123456789');
  assert.equal(payload.uniqueId, 'viewer_vn');
  assert.equal(payload.nickname, 'Minh Anh');
  assert.equal(payload.avatarUrl, 'https://p16-sign.tiktokcdn.com/av.webp');
  assert.equal(payload.giftId, '5655');
  assert.equal(payload.giftName, 'Rose');
  assert.equal(payload.giftPictureUrl, 'https://p16-webcast.tiktokcdn.com/rose.png');
  assert.equal(payload.diamondCount, 1);
  assert.equal(payload.giftType, 1);
  assert.equal(payload.repeatCount, 5);
  assert.equal(payload.repeatEnd, true);
  assert.equal(payload.groupId, '9988776655443322');
  assert.equal(payload.msgId, '1234567890123456789');
});

test('normalizes WebcastLikeMessage and WebcastRoomUserSeqMessage', () => {
  const like = normalizeLikeEvent({
    likeCount: 15,
    totalLikeCount: 12500n,
    user: { userId: 'u1', uniqueId: 'fan1', nickname: 'Fan 1' },
  });
  assert.equal(like.likeCount, 15);
  assert.equal(like.totalLikeCount, 12500);
  assert.equal(like.userId, 'u1');

  assert.equal(normalizeViewerCount({ viewerCount: 312 }), 312);
  assert.equal(normalizeViewerCount({ total: 88n }), 88);
  assert.equal(normalizeViewerCount({}), null);
});

test('filters availableGifts to valid https artwork entries', () => {
  const list = normalizeAvailableGifts({
    gifts: [
      { id: 1, name: 'Rose', diamond_count: 1, image: { url_list: ['https://cdn/rose.png'] } },
      { id: 2, name: 'Bad', diamond_count: 5, image: { url_list: ['http://insecure/x.png'] } },
    ],
  });
  assert.equal(list.length, 1);
  assert.equal(list[0].id, '1');
  assert.equal(list[0].coins, 1);
});

test('formats Vietnamese error messages accurately', () => {
  assert.match(formatFriendlyError({ name: 'UserOfflineError', message: 'offline' }, 'abc'), /chưa phát LIVE/);
  assert.match(formatFriendlyError({ name: 'SignatureRateLimitError', message: '429' }, 'abc'), /429/);
});

test('normalizes chat, follow, and share events cleanly', () => {
  const chat = normalizeChatEvent({
    comment: '  Chúc mừng năm mới!  ',
    common: { msgId: 777n },
    user: { userId: 123n, uniqueId: 'tet_fan', nickname: 'Lan Anh' },
  });
  assert.equal(chat.comment, 'Chúc mừng năm mới!');
  assert.equal(chat.nickname, 'Lan Anh');
  assert.equal(chat.msgId, '777');
  assert.equal(normalizeChatEvent({ comment: '   ' }), null);

  const follow = normalizeSocialEvent(
    { user: { userId: 99n, uniqueId: 'f1', nickname: 'Follower 1' } },
    'follow',
  );
  assert.equal(follow.action, 'follow');
  assert.equal(follow.nickname, 'Follower 1');

  const share = normalizeSocialEvent(
    { user: { userId: 88n, uniqueId: 's1', nickname: 'Sharer 1' } },
    'share',
  );
  assert.equal(share.action, 'share');
  assert.equal(share.nickname, 'Sharer 1');

  const member = normalizeSocialEvent(
    { user: { userId: 77n, uniqueId: 'vip_guest', nickname: 'Khách VIP' }, common: { msgId: 901n } },
    'member',
  );
  assert.equal(member.action, 'member');
  assert.equal(member.uniqueId, 'vip_guest');
  assert.equal(member.nickname, 'Khách VIP');
  assert.equal(member.msgId, '901');
});

test('flattens nested pages and deduplicates availableGifts', () => {
  const list = normalizeAvailableGifts({
    pages: [
      {
        gifts: [
          { id: 5655, name: 'Rose', diamond_count: 1, image: { url_list: ['https://cdn/rose.png'] } },
          { id: 5269, name: 'TikTok', diamond_count: 1, image: { url_list: ['https://cdn/tt.png'] } },
        ],
      },
      {
        gifts: [
          { id: 5655, name: 'Rose dup', diamond_count: 1, image: { url_list: ['https://cdn/rose2.png'] } },
          { id: 7934, name: 'Heart Me', diamond_count: 1, image: { url_list: ['https://cdn/hm.png'] } },
        ],
      },
    ],
  });
  assert.equal(list.length, 3);
  assert.deepEqual(
    list.map((g) => g.id),
    ['5655', '5269', '7934'],
  );
});
