'use strict';

const $ = s => document.querySelector(s);
const byId = s => document.getElementById(s);
const icon = name => '<svg viewBox="0 0 24 24" aria-hidden="true">' + (icons[name] || '') + '</svg>';
const clamp = (x, lo, hi) => Math.max(lo, Math.min(hi, x));
const num = (v, d) => (typeof v === 'number' && Number.isFinite(v) ? v : d);
const esc = s => String(s ?? '').replaceAll('&', '&amp;').replaceAll('<', '&lt;').replaceAll('>', '&gt;').replaceAll('"', '&quot;');
const normText = s => String(s ?? '').normalize('NFD').replace(/\p{M}/gu, '').toLowerCase().replaceAll('đ', 'd');
const fmtNum = v => Math.max(0, Math.floor(Number(v) || 0)).toLocaleString('vi-VN');

// Hydrate initial Lucide icons declared via data-i
document.querySelectorAll('[data-i]').forEach(el => {
  const html = icon(el.dataset.i);
  if (el.tagName === 'I') el.outerHTML = html;
  else el.insertAdjacentHTML('afterbegin', html);
});

// --- Toast & Modal ---
let toastTimer = 0;
function toast(msg) {
  clearTimeout(toastTimer);
  const el = byId('toast');
  el.textContent = msg || '';
  if (msg) toastTimer = setTimeout(() => { el.textContent = ''; }, 2400);
}

function modal(title, msg, actions, value) {
  const dlg = byId('modal');
  const entry = byId('entry');
  const row = dlg.querySelector('.row');
  dlg.querySelector('h2').textContent = title;
  dlg.querySelector('p').textContent = msg || '';
  entry.hidden = value === undefined;
  entry.value = value ?? '';
  row.replaceChildren();
  for (const [label, fn] of Object.entries({ ...actions, Đóng: null })) {
    const btn = document.createElement('button');
    btn.textContent = label;
    if (!row.children.length && fn) btn.className = 'primary';
    btn.onclick = () => { dlg.close(); fn?.(entry.value.trim()); };
    row.append(btn);
  }
  entry.onkeydown = e => { if (e.key === 'Enter' && row.firstChild) row.firstChild.click(); };
  dlg.showModal();
  if (!entry.hidden) { entry.focus(); entry.select(); }
}

// --- Rust WebView2 IPC Bridge ---
let reqSeq = 0;
const pending = new Map();

function fire(cmd, payload = {}) {
  window.ipc?.postMessage(JSON.stringify({ cmd, payload }));
}

function call(cmd, payload = {}) {
  return new Promise((resolve, reject) => {
    const id = ++reqSeq;
    pending.set(id, { resolve, reject });
    window.ipc?.postMessage(JSON.stringify({ id, cmd, payload }));
  });
}

window.__fgsReply = (id, data, err) => {
  const task = pending.get(id);
  if (!task) return;
  pending.delete(id);
  if (err) task.reject(new Error(err));
  else task.resolve(data);
};

window.__fgsWindowState = info => {
  if (typeof info?.fullscreen === 'boolean') {
    const btn = byId('full');
    btn.innerHTML = icon(info.fullscreen ? 'minimize' : 'maximize');
    btn.title = info.fullscreen ? 'Thoát toàn màn hình' : 'Toàn màn hình';
  }
};

// --- Application State ---
const FAVORITES_KEY = 'fgs_favorites_v1';
const TET_PALETTE_KEY = 'fgs_tet_palette_v1';
let favorites = new Set();
let savedTetPalette = '0';
try {
  const savedFav = JSON.parse(localStorage.getItem(FAVORITES_KEY) || '[]');
  if (Array.isArray(savedFav)) favorites = new Set(savedFav);
  const p = localStorage.getItem(TET_PALETTE_KEY);
  if (p === '0' || p === '1' || p === '2') savedTetPalette = p;
} catch {}
function saveFavorites() {
  try { localStorage.setItem(FAVORITES_KEY, JSON.stringify([...favorites])); } catch {}
}
function saveTetPalette(val) {
  try { localStorage.setItem(TET_PALETTE_KEY, val); } catch {}
}

const state = {
  ready: false,
  bootstrapped: false,
  rev: 0,
  version: '2.1.0',
  activeSeason: 'noel',
  season: null,
  vaultSync: { phase: 'checking', activeSeason: null, assetVersion: '', percent: 0, downloaded: 0, total: 0, message: 'Đang kiểm tra cấu hình mùa từ GitHub…', source: 'github' },
  update: { state: 'idle', currentVersion: '2.1.0', latestVersion: null, mandatory: false, changelog: [], percent: 0, downloaded: 0, total: 0, message: '' },
  catalog: { trees: [], trees3d: [], stickers: [], banners: [], balls: [], gifts: [] },
  catalogStatus: '',
  project: { name: 'Giáng sinh 2026', seasonId: 'noel', tree: 0, treeScale: 100, treeX: 0, treeY: 0, objects: [], fx: [], live: {} },
  outputBase: '',
  undo: false,
  redo: false,
  mediaBusy: false,
  obs: { connected: false, message: 'OBS · đang tìm…', scenes: [], selected: null, selectedAvailable: false, program: '', collection: '', sourceStatus: '', sourceReady: false, hasOutput: false },
  tiktok: { connected: false, connecting: false, username: '', roomId: '', viewerCount: 0, status: 'Chưa kết nối', error: null, hasApiKey: false, hasSession: false, ttTargetIdc: 'useast5', signUrl: 'https://api.eulerstream.com', connectorVersion: '2.6.0', recentUsernames: [], counts: {}, recent: [], dropped: 0, accepted: 0, ignored: 0, last: '' },
  // UI-only state
  page: 'decor',        // 'decor' | 'live' | 'obs'
  liveTab: 'overview',  // 'overview' | 'config' | 'history'
  palette: 'trees',     // 'trees' | 'stickers' | 'banners' | 'balls' | 'gifts'
  treeSubTab: 'basic',  // 'basic' | '3d'
  tetPalette: savedTetPalette, // '0' Đỏ Son | '1' Ngọc Bích | '2' Hoàng Kim
  assetPage: 0,
  onlyFav: false,
  query: '',
  giftSort: 0,
  replaceGift: true,
  selected: 'tree',     // 'tree' | 'object:<id>' | null
  inspectorTab: 'props',// 'props' | 'fx'
  preview: false,
  snap: true,
  hand: false,
  zoom: 1,
  pan: [0, 0],
};

let activeDrag = null;
let sliderBusy = false;
let deferredPush = null;
let lastWsSig = '';
let lastWinThemeSig = '';
let smokeSent = false;
let draftTtUsername = null;
let draftTtApiKey = '';
let draftTtSignUrl = null;
let draftTtSessionId = '';
let draftTtTargetIdc = null;

function showUpdateModal() {
  const dlg = byId('update-modal');
  if (!dlg) return;
  renderUpdateModal();
  if (!dlg.open) dlg.showModal();
}

function renderUpdateModal() {
  const dlg = byId('update-modal');
  if (!dlg) return;
  const u = state.update || {};
  const busy = u.state === 'checking' || u.state === 'downloading' || u.state === 'verifying' || u.state === 'readyToRestart';
  const hasNew = u.state === 'available' || u.state === 'downloading' || u.state === 'verifying' || u.state === 'readyToRestart';
  const changelogHtml = Array.isArray(u.changelog) && u.changelog.length
    ? `<ul class="update-changelog">${u.changelog.map(line => `<li>${esc(line)}</li>`).join('')}</ul>`
    : '';
  const progressHtml = (u.state === 'downloading' || u.state === 'verifying')
    ? `<div class="progress-bar"><div class="progress-fill" style="width:${clamp(num(u.percent, 0), 0, 100)}%"></div></div>`
    : '';
  const subtitle = hasNew && u.latestVersion
    ? `Hiện tại: v${esc(state.version)} → Bản mới: v${esc(u.latestVersion)}`
    : `Phiên bản hiện tại: v${esc(state.version)} (Pro vĩnh viễn)`;

  dlg.innerHTML = `
    <div class="update-head">
      <div class="update-head-icon">${icon('download')}</div>
      <div style="flex:1;min-width:0">
        <h2 style="font-size:15px;margin:0">Cập nhật tự động · GitHub</h2>
        <div class="ws-muted">${subtitle}</div>
      </div>
      <span class="ws-badge ${u.state === 'available' ? 'ok' : ''}">${esc(
        u.state === 'available' ? 'Có bản mới' :
        u.state === 'upToDate' ? 'Mới nhất' :
        u.state === 'checking' ? 'Đang kiểm tra…' :
        u.state === 'downloading' ? `Đang tải ${num(u.percent, 0)}%` :
        u.state === 'verifying' ? 'Đang xác thực…' :
        u.state === 'readyToRestart' ? 'Đang khởi động lại…' :
        u.state === 'error' ? 'Lỗi' : 'Sẵn sàng'
      )}</span>
    </div>
    <p style="font-size:12px">${esc(u.message || 'Kiểm tra bản phát hành mới được ký số Ed25519 trên GitHub Releases.')}</p>
    ${progressHtml}
    ${changelogHtml}
    <div class="update-actions">
      <button id="upd-check" ${busy ? 'disabled' : ''}>${icon('refresh-cw')} Kiểm tra lại</button>
      ${u.state === 'available' || u.state === 'error' && u.latestVersion && u.latestVersion !== state.version
        ? `<button id="upd-install" class="primary" ${busy ? 'disabled' : ''}>${icon('download')} Tải &amp; Cập nhật ngay</button>`
        : ''}
      <button id="upd-close" ${u.mandatory && u.state !== 'error' ? 'disabled' : ''}>Đóng</button>
    </div>`;

  dlg.querySelector('#upd-close').onclick = () => dlg.close();
  dlg.querySelector('#upd-check').onclick = () => runCmd('updateCheck');
  const inst = dlg.querySelector('#upd-install');
  if (inst) inst.onclick = () => runCmd('updateInstall');
}

function isTetSeason() {
  return (state.activeSeason || state.project?.seasonId) === 'tet';
}

function applySeasonTheme() {
  const season = state.activeSeason || state.project?.seasonId || 'noel';
  const isTet = season === 'tet';
  const effectivePalette = state.tetPalette;
  document.body.dataset.season = season;
  const wrap = byId('tet-palette-wrap');
  const sel = byId('tet-palette');
  if (isTet) {
    document.body.dataset.palette = effectivePalette;
    if (wrap) wrap.hidden = false;
    if (sel) {
      const opt1 = sel.querySelector('option[value="1"]');
      const opt2 = sel.querySelector('option[value="2"]');
      if (opt1) opt1.textContent = 'Ngọc Bích';
      if (opt2) opt2.textContent = 'Hoàng Kim';
      if (sel.value !== effectivePalette) sel.value = effectivePalette;
    }
    document.title = 'Festival Gift Studio · Tết';
  } else {
    delete document.body.dataset.palette;
    if (wrap) wrap.hidden = true;
    document.title = 'Festival Gift Studio';
  }
  const sig = `${season}:${isTet ? effectivePalette : '0'}`;
  if (sig !== lastWinThemeSig) {
    lastWinThemeSig = sig;
    fire('winTheme', { season, palette: isTet ? effectivePalette : '0' });
  }
}

function activeSeasonSpec() {
  if (state.season && state.season.labels) return state.season;
  return {
    id: state.activeSeason || 'noel',
    labels: {
      displayName: isTetSeason() ? 'Tết' : 'Noel',
      panelTitle: isTetSeason() ? 'Trang trí Tết' : 'Trang trí Noel',
      treeLabel: isTetSeason() ? 'Cây Tết' : 'Cây Noel',
      ornamentTab: isTetSeason() ? 'Trang trí' : 'Châu',
      replaceGift: isTetSeason() ? 'Thay quà trong mục trang trí đã chọn' : 'Thay quà trong châu đã chọn',
      attachTree: isTetSeason() ? 'Bám theo cây Tết' : 'Bám theo cây Noel',
      liveSubtitle: isTetSeason() ? 'Quản lý quà tặng, tương tác và hiệu ứng trên cây Tết.' : 'Quản lý quà tặng, tương tác và hiệu ứng trên cây Noel.',
    },
  };
}

function resolveAssetUrl(src) {
  if (typeof src !== 'string' || !src) return '';
  if (src.startsWith('data:image/') || src.startsWith('https://')) return src;
  if (src.startsWith('media:')) {
    return (state.outputBase || '') + 'media/' + encodeURIComponent(src.slice(6));
  }
  return 'artwork/' + src.split('/').map(encodeURIComponent).join('/');
}

function catalogSrc(group, index) {
  return state.catalog?.[group]?.[index]?.src || '';
}

function objectVisualSrc(obj) {
  const kind = obj.type || '';
  if (kind === 'banner') return catalogSrc('banners', obj.banner || 0);
  if (kind === 'sticker') return catalogSrc('stickers', obj.sticker || 0);
  if (kind === 'heartjar') return 'heart_star.png';
  if (kind === 'ball') return catalogSrc('balls', Math.max(0, num(obj.shape, 10) - 10));
  return obj.src || '';
}

function objectThumbSrc(obj) {
  if (obj.type === 'ball' && obj.src) return obj.src;
  return objectVisualSrc(obj);
}

function activeTree3dItem() {
  const id = state.project?.tree3dId;
  if (!id || !Array.isArray(state.catalog?.trees3d)) return null;
  return state.catalog.trees3d.find(t => t.id === id) || null;
}

function isTree3d() {
  return state.project?.treeMode === '3d' && !!activeTree3dItem();
}

function isLiveAttachedOn3dTree(raw, now) {
  if (!isTree3d() || !raw?.live) return false;
  const cfg = state.project.live || {};
  const drop = cfg.drop === true && raw.liveDropAt > 0 && now >= raw.liveDropAt;
  if (drop) return false;
  return raw.treeAttached !== false;
}

function treeSrc() {
  if (isTree3d()) return activeTree3dItem()?.src || '';
  return state.project?.customTree?.src || catalogSrc('trees', state.project?.tree || 0);
}

function treeName() {
  const custom = state.project?.treeName || state.project?.customTree?.name;
  if (custom) return custom;
  if (isTree3d()) {
    const item = activeTree3dItem();
    return item?.vi || item?.name || 'Cây 3D';
  }
  const idx = state.project?.tree || 0;
  const item = state.catalog?.trees?.[idx];
  return item?.vi || item?.name || activeSeasonSpec().labels.treeLabel;
}

// --- Encrypted 3D Tree Lazy Loader & WebGL Runtime (season-isolated) ---
let threeLoadPromise = null;
const tree3dScriptPromises = new Map();
const tree3dRuntime = { key: null, season: null, id: null, container: null, api: null, loadingKey: null };

function loadExternalScript(url) {
  return new Promise((resolve, reject) => {
    const s = document.createElement('script');
    s.src = url;
    s.async = true;
    s.onload = () => resolve();
    s.onerror = () => reject(new Error('Không tải được ' + url));
    document.head.appendChild(s);
  });
}

function ensureThree() {
  if (window.THREE) return Promise.resolve(window.THREE);
  if (!threeLoadPromise) {
    threeLoadPromise = loadExternalScript('3d/three.min.js')
      .then(() => {
        if (!window.THREE) throw new Error('Thiếu thư viện WebGL 3D');
        return window.THREE;
      })
      .catch(err => {
        threeLoadPromise = null;
        throw err;
      });
  }
  return threeLoadPromise;
}

function lookupTree3dFactory(season, id) {
  const reg = window.__FGS_TREE_FACTORIES__;
  if (!reg) return null;
  return reg[`${season}/${id}`] || (season === 'noel' ? reg[id] : null) || null;
}

function ensureTree3dFactory(season, id) {
  const key = `${season}/${id}`;
  const existing = lookupTree3dFactory(season, id);
  if (existing) return ensureThree().then(() => existing);
  if (!tree3dScriptPromises.has(key)) {
    const url = '3d/tree/' + encodeURIComponent(season) + '/' + encodeURIComponent(id) + '.js';
    const p = ensureThree()
      .then(() => loadExternalScript(url))
      .then(() => {
        const fn = lookupTree3dFactory(season, id);
        if (typeof fn !== 'function') throw new Error('Không tìm thấy mô hình 3D: ' + id);
        return fn;
      })
      .catch(err => {
        tree3dScriptPromises.delete(key);
        throw err;
      });
    tree3dScriptPromises.set(key, p);
  }
  return tree3dScriptPromises.get(key);
}

function disposeTree3d() {
  tree3dRuntime.loadingKey = null;
  if (tree3dRuntime.api) {
    try { tree3dRuntime.api.dispose(); } catch {}
    tree3dRuntime.api = null;
  }
  tree3dRuntime.key = null;
  tree3dRuntime.season = null;
  tree3dRuntime.id = null;
  tree3dRuntime.container = null;
}

function syncTree3dLiveGifts(now = Date.now()) {
  if (!tree3dRuntime.api || !isTree3d()) return;
  const list = [];
  const objs = state.project.objects || [];
  let idx = 0;
  for (const raw of objs) {
    if (raw.hidden === true || !isLiveAttachedOn3dTree(raw, now)) continue;
    const vis = liveVisual(raw, now);
    if (!vis) continue;
    const sender = state.project.live?.names === true ? `${(raw.sender || '').slice(0, 14)} ` : '';
    const caption = `${sender}×${num(raw.liveQty, 1)}`;
    const imgSrc = raw.src || objectVisualSrc(raw);
    list.push({
      id: raw.id,
      imageUrl: resolveAssetUrl(imgSrc),
      size: num(vis.size, num(raw.size, 94)),
      hangIndex: Number.isInteger(raw.hangIndex) ? raw.hangIndex : idx,
      updated: num(raw.updated, num(raw.born, 0)),
      caption,
    });
    idx++;
  }
  tree3dRuntime.api.syncLiveGifts(list);
}

function heartFxList() {
  const tet = isTetSeason();
  return [
    {
      id: 'snow',
      label: tet ? 'Hoa mai rơi' : 'Tuyết rơi',
      hint: tet ? 'Cánh hoa mai/đào rơi trên khung 9:16 + cánh hoa 3D có chiều sâu' : 'Tuyết 2D toàn khung 9:16 + tuyết 3D có chiều sâu',
    },
    {
      id: 'garland_sweep',
      label: 'Dây phát sáng chạy dọc thân cây',
      hint: tet ? 'Dải ánh sáng vàng kim xoắn ốc chạy từ gốc lên đỉnh' : 'Dải đèn xoắn ốc & tia lửa chạy từ gốc lên đỉnh',
    },
    { id: 'star_twinkle', label: 'Bão sao lấp lánh', hint: 'Mưa sao 8 cánh lấp lánh quanh cây' },
    { id: 'star_crown', label: 'Bùng sáng ngôi sao đỉnh', hint: 'Hào quang và chùm tia sáng quanh đỉnh cây' },
    { id: 'festive_spin', label: 'Xoay lung linh & gió nhẹ', hint: 'Tăng nhịp xoay cây 3D & sóng gió đung đưa quà' },
  ];
}

function activeHeartEffects(now = Date.now()) {
  const cfg = state.project?.live || {};
  if (num(cfg.heartStormUntil, 0) <= now) return [];
  if (Array.isArray(cfg.heartStormEffects) && cfg.heartStormEffects.length) {
    return cfg.heartStormEffects;
  }
  return ['snow'];
}

function applyTree3dRuntimeSettings() {
  if (!tree3dRuntime.api || !isTree3d()) return;
  const opts = state.project.tree3dOptions || {};
  tree3dRuntime.api.setOptions({
    spinSpeed: num(opts.spinSpeed, 1),
    wind: num(opts.wind, 1),
    decorations: opts.decorations !== false,
    paused: false,
  });
  const showHang = state.project.live?.showHangPoints !== false && !state.preview && !state.hand;
  tree3dRuntime.api.setShowAnchors(showHang);
  tree3dRuntime.api.setMaxAnchors(num(state.project.live?.max, 24));
  tree3dRuntime.api.setCustomOffsets(state.project.hangPoints3d || {});
  if (typeof tree3dRuntime.api.setMilestoneEffects === 'function') {
    const live = state.project.live || {};
    tree3dRuntime.api.setMilestoneEffects({
      effects: activeHeartEffects(Date.now()),
      startedAt: num(live.heartStormFrom, 0),
      untilAt: num(live.heartStormUntil, 0),
      seq: num(live.heartStormSeq, 0),
    });
  }
  syncTree3dLiveGifts();
}

function syncTree3dRuntime(hostEl) {
  if (!isTree3d() || state.project.treeHidden === true || !state.ready) {
    disposeTree3d();
    return;
  }
  const targetSeason = state.activeSeason || state.project.seasonId || 'noel';
  const targetId = state.project.tree3dId;
  const targetKey = `${targetSeason}/${targetId}`;
  if (tree3dRuntime.key === targetKey && tree3dRuntime.api) {
    if (tree3dRuntime.container !== hostEl && tree3dRuntime.api.canvas) {
      hostEl.replaceChildren(tree3dRuntime.api.canvas);
      tree3dRuntime.container = hostEl;
    }
    applyTree3dRuntimeSettings();
    return;
  }
  if (tree3dRuntime.loadingKey === targetKey) return;
  disposeTree3d();
  tree3dRuntime.loadingKey = targetKey;
  ensureTree3dFactory(targetSeason, targetId).then(factory => {
    if (tree3dRuntime.loadingKey !== targetKey) return;
    const curSeason = state.activeSeason || state.project.seasonId || 'noel';
    if (!isTree3d() || curSeason !== targetSeason || state.project.tree3dId !== targetId || state.project.treeHidden === true || !state.ready || !hostEl.isConnected) {
      tree3dRuntime.loadingKey = null;
      return;
    }
    hostEl.replaceChildren();
    const api = factory(window.THREE, hostEl, { preserveDrawingBuffer: true, maxDpr: 1.5, maxFps: 60 });
    tree3dRuntime.key = targetKey;
    tree3dRuntime.season = targetSeason;
    tree3dRuntime.id = targetId;
    tree3dRuntime.container = hostEl;
    tree3dRuntime.api = api;
    tree3dRuntime.loadingKey = null;
    applyTree3dRuntimeSettings();
  }).catch(err => {
    if (tree3dRuntime.loadingKey === targetKey) tree3dRuntime.loadingKey = null;
    toast(err?.message || 'Không thể dựng cây 3D');
  });
}

function selectedObject() {
  if (typeof state.selected !== 'string' || !state.selected.startsWith('object:')) return null;
  const id = Number(state.selected.slice(7));
  return (state.project.objects || []).find(o => o.id === id) || null;
}

function layerOrderEntries() {
  const objects = state.project.objects || [];
  const entries = [
    { key: 'tree', object: null },
    ...objects.map((object, index) => ({
      key: Number.isInteger(object.id) ? 'object:' + object.id : 'index:' + index,
      object,
    })),
  ];
  const defaults = [
    entries[0],
    ...entries.slice(1).filter(e => e.object.type !== 'banner'),
    ...entries.slice(1).filter(e => e.object.type === 'banner'),
  ];
  const ordered = [];
  for (const key of state.project.layerOrder || []) {
    const entry = entries.find(e => e.key === key);
    if (entry && !ordered.includes(entry)) ordered.push(entry);
  }
  for (const entry of defaults) {
    if (!ordered.includes(entry)) ordered.push(entry);
  }
  return ordered; // back -> front
}

// --- Exact 720x1280 Geometry & Live Visual Math (matches Rust + OBS overlay.html) ---
function treeTransform() {
  const p = state.project;
  const iw = num(p.treeImage?.width, 0);
  const ih = num(p.treeImage?.height, 0);
  if (iw <= 0 || ih <= 0) return null;
  const fit = Math.min(670 / iw, 1020 / ih);
  const baseW = iw * fit;
  const baseH = ih * fit;
  const factor = clamp(num(p.treeScale, 100), 10, 400) / 100;
  const offset = 440 - baseH / 2;
  return {
    cx: 360 + num(p.treeX, 0),
    cy: 680 + num(p.treeY, 0) + offset * factor,
    w: baseW * factor,
    h: baseH * factor,
    rotDeg: num(p.treeRot, 0),
    rotRad: num(p.treeRot, 0) * Math.PI / 180,
    offset,
  };
}

function toWorld(tf, u, v) {
  const lx = (u - 0.5) * tf.w;
  const ly = (v - 0.5) * tf.h;
  const c = Math.cos(tf.rotRad), s = Math.sin(tf.rotRad);
  return { x: tf.cx + c * lx - s * ly, y: tf.cy + s * lx + c * ly };
}

function toLocal(tf, wx, wy) {
  const dx = wx - tf.cx, dy = wy - tf.cy;
  const c = Math.cos(-tf.rotRad), s = Math.sin(-tf.rotRad);
  const lx = c * dx - s * dy;
  const ly = s * dx + c * dy;
  return { u: lx / tf.w + 0.5, v: ly / tf.h + 0.5 };
}

function objectDimensions(obj) {
  const size = clamp(num(obj.size, 94), 12, 1200);
  if (obj.type === 'media') {
    const aspect = clamp(num(obj.aspect, 1), 0.01, 100);
    return aspect >= 1 ? [size, size / aspect] : [size * aspect, size];
  }
  if (obj.type === 'banner') return [size, size * 0.25];
  if (obj.type === 'treeobj') return [size * 0.7, size];
  return [size, size];
}

function buildFilter(o, glowScale = 1) {
  if (!o || typeof o !== 'object') return 'none';
  const l = num(o.light, 100), s = num(o.sat, 100), h = num(o.hue, 0), c = num(o.contrast, 100), g = num(o.glow, 0);
  if (l === 100 && s === 100 && h === 0 && c === 100 && g === 0) return 'none';
  const glowColor = isTetSeason() ? '#ffca6b' : '#ae89ff';
  return `brightness(${l}%) saturate(${s}%) hue-rotate(${h}deg) contrast(${c}%)` +
    (g > 0 ? ` drop-shadow(0 0 ${(g * glowScale).toFixed(2)}px ${glowColor})` : '');
}

function hanging(rest, result, time, reference, swing = true) {
  const size = num(result.size, 94);
  const length = reference * (0.48 + clamp(num(rest.cord, 65), 0, 200) / 100);
  const base = num(rest.rot, 0) * Math.PI / 180;
  const born = num(rest.born, 0);
  const updated = Math.max(born, num(rest.updated, born));
  const id = num(rest.id, 0);
  const speed = clamp(num(rest.speed, 100), 0, 300) / 100;
  const intensity = clamp(num(rest.intensity, 100), 0, 200) / 100;
  const age = Math.max(0, time - born) / 1000;
  const phase = age * speed * 1.75 + id * 1.7;
  let angle = 0;
  if (swing) {
    const sway = Math.sin(phase) * 0.30 * intensity;
    const breeze = Math.sin(phase * 0.43 + id * 0.9) * 0.05 * intensity;
    const kickAge = Math.max(0, time - updated) / 1000;
    const impulse = updated > 0 && kickAge < 3.5
      ? Math.exp(-kickAge * 1.35) * Math.sin(kickAge * 5.2) * 0.24 * intensity
      : 0;
    angle = clamp(sway + breeze + impulse, -0.62, 0.62);
  }
  const rotation = base + angle;
  const hookX = num(rest.x, 360) + Math.sin(base) * length;
  const hookY = num(rest.y, 680) - Math.cos(base) * length;
  const x = hookX - Math.sin(rotation) * length;
  const y = hookY + Math.cos(rotation) * length;
  Object.assign(result, {
    x, y, rot: rotation * 180 / Math.PI,
    _hanger: {
      x: hookX, y: hookY,
      endX: x + Math.sin(rotation) * size * 0.42,
      endY: y - Math.cos(rotation) * size * 0.42,
      width: Math.max(2.2, size * 0.036),
      radius: Math.max(3.2, size * 0.048),
    },
  });
  return result;
}

function liveVisual(o, time) {
  if (!o.live) {
    return o.anim === 10 && o.type !== 'media'
      ? hanging(o, { ...o }, time, num(o.size, 94), true)
      : o;
  }
  const cfg = state.project.live || {};
  const drop = cfg.drop === true && o.liveDropAt > 0 && time >= o.liveDropAt;
  const expiry = num(o.liveExpireAt, 0);
  const left = Math.max(0, expiry - time) / Math.max(1, num(o.liveTTL, 60000));
  if (cfg.decay === true && expiry > 0 && time >= expiry && !drop) return null;
  const attached = o.treeAttached !== false && o.treeAnchor && typeof o.treeAnchor === 'object';
  if (!drop && attached && (state.project.treeHidden === true || o.attachmentUnavailable === true)) return null;
  const inherited = !drop && attached ? clamp(num(state.project.treeOpacity, 100), 0, 100) / 100 : 1;
  const global = clamp(num(cfg.globalScale, 100), 40, 200) / 100;
  const maxSize = clamp(num(cfg.maxGiftSize, 150), 60, 300);
  const decayScale = cfg.decay === true && expiry > 0 ? 0.48 + 0.52 * clamp(left, 0, 1) : 1;
  const targetSize = num(o.size, 94) * decayScale;
  let grownSize = targetSize;
  if (o.liveGrowAt > 0 && time >= o.liveGrowAt && time - o.liveGrowAt < 520) {
    const p = clamp((time - o.liveGrowAt) / 520, 0, 1);
    const ease = 1 - Math.pow(1 - p, 3);
    const pop = 1 + Math.sin(p * Math.PI) * 0.14;
    const from = num(o.liveGrowFrom, num(o.size, 94)) * decayScale;
    grownSize = (from + (targetSize - from) * ease) * pop;
  }
  const result = { ...o, size: Math.min(grownSize * global, maxSize) };
  result.opacity = num(o.opacity, 100) * inherited;
  if (cfg.decay === true && expiry > 0 && !drop) result.opacity *= clamp(left * 15, 0, 1);
  if (drop) {
    const size = Math.min(100 * num(cfg.dropScale, 55) / 100, maxSize);
    const fallen = (state.project.objects || []).filter(v => v.live && v.liveDropAt > 0 && time >= v.liveDropAt);
    const idx = Math.max(0, fallen.findIndex(v => v.id === o.id));
    const cols = Math.max(1, Math.floor(700 / (size + 4)));
    const floorX = 10 + size / 2 + (idx % cols) * (size + 4);
    const floorY = 1268 - size / 2 - Math.floor(idx / cols) * (size + 4);
    const age = Math.max(0, time - o.liveDropAt) / 1000;
    const bounce = age < 0.35 ? Math.sin(Math.PI * age / 0.35) * size * 0.20 : age < 0.55 ? Math.sin(Math.PI * (age - 0.35) / 0.20) * size * 0.06 : 0;
    Object.assign(result, { size, x: floorX, y: Math.max(1201, floorY - bounce), rot: num(o.dropRotation, num(o.rot, 0)) });
  } else if (o.treeAttached !== false && (o.anim == null || o.anim === 10)) {
    const spinBoost = activeHeartEffects(time).includes('festive_spin');
    const rest = {
      ...o,
      cord: num(cfg.cord, 65),
      speed: num(cfg.swingSpeed, 100) + (spinBoost ? 45 : 0),
      intensity: num(cfg.swingIntensity, 100) + (spinBoost ? 40 : 0),
    };
    hanging(rest, result, time, Math.min(num(o.size, 94) * global, maxSize), cfg.swing !== false);
    const born = num(o.born, 0);
    if (o.liveFlyIn === true && born > 0 && time >= born && time - born < 550) {
      const p = clamp((time - born) / 550, 0, 1);
      const ease = 1 - Math.pow(1 - p, 3);
      result.x = 360 + (result.x - 360) * ease + Math.sin(p * Math.PI * 2) * 38 * (1 - p);
      result.y = 1340 + (result.y - 1340) * ease;
      result.size *= 0.72 + 0.28 * ease;
      if (p < 0.75) delete result._hanger;
    }
  }
  return result;
}

// --- Apply Snapshot from Rust ---
function applyGeometryPatch(patch) {
  if (!patch || patch.kind !== 'patch') return;
  if (patch.treeImage) state.project.treeImage = patch.treeImage;
  if (Array.isArray(patch.hangPoints)) state.project.hangPoints = patch.hangPoints;
  if (Array.isArray(patch.liveObjects)) {
    for (const upd of patch.liveObjects) {
      const target = (state.project.objects || []).find(o => o.id === upd.id);
      if (target) Object.assign(target, upd);
    }
  }
  if (typeof patch.undo === 'boolean') state.undo = patch.undo;
  if (typeof patch.redo === 'boolean') state.redo = patch.redo;
  updateHistoryButtons();
  renderSceneFrame(performance.now());
  renderHangPoints();
}

function applySnapshot(snap) {
  if (!snap || snap.cancelled) return;
  if (snap.kind === 'patch') {
    applyGeometryPatch(snap);
    return;
  }
  if (snap.notice) toast(snap.notice);
  if (snap.version) state.version = snap.version;
  if (typeof snap.ready === 'boolean') state.ready = snap.ready;
  if (snap.activeSeason) state.activeSeason = snap.activeSeason;
  if (snap.season) state.season = snap.season;
  if (snap.vaultSync) state.vaultSync = snap.vaultSync;
  if (snap.update) {
    const prevUpdState = state.update?.state;
    state.update = snap.update;
    if (byId('update-modal')?.open) renderUpdateModal();
    else if (snap.update.mandatory && snap.update.state === 'available' && prevUpdState !== 'available') {
      showUpdateModal();
    }
  }
  if (snap.catalog) state.catalog = snap.catalog;
  if (typeof snap.catalogStatus === 'string') state.catalogStatus = snap.catalogStatus;
  if (typeof snap.outputBase === 'string') state.outputBase = snap.outputBase;
  if (typeof snap.undo === 'boolean') state.undo = snap.undo;
  if (typeof snap.redo === 'boolean') state.redo = snap.redo;
  if (typeof snap.mediaBusy === 'boolean') state.mediaBusy = snap.mediaBusy;
  if (snap.obs) state.obs = snap.obs;
  if (snap.tiktok) {
    state.tiktok = snap.tiktok;
    if (draftTtUsername === null && snap.tiktok.username) draftTtUsername = snap.tiktok.username;
    if (draftTtSignUrl === null && snap.tiktok.signUrl) draftTtSignUrl = snap.tiktok.signUrl;
    if (draftTtTargetIdc === null && snap.tiktok.ttTargetIdc) draftTtTargetIdc = snap.tiktok.ttTargetIdc;
  }

  if (snap.kind === 'full' && snap.project) {
    const prevMode = state.project?.treeMode;
    const prevSeason = state.project?.seasonId;
    state.project = snap.project;
    if (prevSeason && prevSeason !== state.project.seasonId) {
      disposeTree3d();
      state.assetPage = 0;
      state.treeSubTab = state.project.treeMode === '3d' ? '3d' : 'basic';
    } else if (state.project.treeMode === '3d' && prevMode !== '3d') {
      state.treeSubTab = '3d';
    } else if (!(state.catalog?.trees3d?.length > 0)) {
      state.treeSubTab = 'basic';
    }
    if (snap.selectedTarget !== undefined) {
      state.selected = snap.selectedTarget;
    } else if (state.selected && state.selected !== 'tree' && !selectedObject()) {
      state.selected = 'tree';
    }
    state.bootstrapped = true;
    renderAll();
  } else {
    renderHeaderStatus();
    if (state.page !== 'decor') renderWorkspaceIfChanged();
    if (state.palette === 'gifts') byId('catalog-status').textContent = state.catalogStatus;
    updateVaultGate();
  }

  if (window.__FGS_SMOKE__ && state.ready && !smokeSent) {
    smokeSent = true;
    requestAnimationFrame(() => requestAnimationFrame(() => fire('smokeReady')));
  }
}

window.__fgsPush = snap => {
  if (activeDrag || sliderBusy) {
    deferredPush = snap;
    if (snap?.obs) state.obs = snap.obs;
    if (snap?.tiktok) state.tiktok = snap.tiktok;
    if (snap?.update) state.update = snap.update;
    renderHeaderStatus();
    return;
  }
  applySnapshot(snap);
};

async function runCmd(cmd, payload = {}) {
  try {
    const res = await call(cmd, payload);
    applySnapshot(res);
    return res;
  } catch (err) {
    toast(err?.message || String(err));
    return null;
  }
}

// --- Header, Status, Navigation & Vault Sync Gate ---
function updateHistoryButtons() {
  const ok = state.ready;
  byId('undo').disabled = !ok || !state.undo;
  byId('redo').disabled = !ok || !state.redo;
  byId('open').disabled = !ok;
  byId('save').disabled = !ok;
  byId('project').disabled = !ok;
}

function updateVaultGate() {
  const main = byId('app');
  const ready = state.ready;
  const gate = byId('vault-gate');
  const nav = byId('sidebar');
  const lib = byId('library');
  const ws = byId('workspace');
  const stage = byId('stage');
  const insp = byId('inspector');

  if (!ready) {
    disposeTree3d();
    main.classList.add('mode-locked');
    main.classList.remove('mode-subpage');
    nav.hidden = lib.hidden = ws.hidden = stage.hidden = insp.hidden = true;
    gate.hidden = false;
    renderVaultGate();
    return;
  }
  main.classList.remove('mode-locked');
  gate.hidden = true;
  nav.hidden = false;
  stage.hidden = false;
  const isDecor = state.page === 'decor';
  main.classList.toggle('mode-subpage', !isDecor);
  lib.hidden = !isDecor;
  insp.hidden = !isDecor;
  ws.hidden = isDecor;
}

function renderVaultGate() {
  const v = state.vaultSync || {};
  const isError = v.phase === 'error';
  const isMaint = v.phase === 'maintenance';
  const pct = clamp(num(v.percent, 0), 0, 100);
  const badgeText = isMaint ? 'Tạm ngưng' : isError ? 'Lỗi kết nối' : v.phase === 'downloading' ? `Đang tải ${pct}%` : v.phase === 'verifying' ? 'Đang xác thực' : 'Đang đồng bộ';
  const progressHtml = !isError && !isMaint
    ? `<div class="progress-bar"><div class="progress-fill" style="width:${v.phase === 'checking' ? 18 : pct}%"></div></div>`
    : '';
  byId('vault-gate').innerHTML = `
    <div class="ws-card gate-box">
      <div class="ws-head">
        <h2>${icon(isError || isMaint ? 'shield-alert' : 'download')} Festival Gift Studio · Kho Tài Nguyên Mã Hóa</h2>
        <span class="ws-badge ${isError ? 'warn' : ''}">${esc(badgeText)}</span>
      </div>
      <p class="ws-muted" style="font-size:12.5px;color:#eae7ff">${esc(v.message || 'Đang đồng bộ tài nguyên chủ đề từ GitHub…')}</p>
      ${progressHtml}
      <div class="ws-muted">Tất cả mẫu cây 2D/3D đều được mã hóa AES-256-GCM và giải mã trực tiếp trong RAM để chống đánh cắp tài nguyên. Ứng dụng chỉ tải đúng 1 chủ đề đang bật trên hệ thống.</div>
      ${(isError || isMaint) ? `<div class="ws-row-wrap"><button id="vault-retry" class="primary">${icon('refresh-cw')} Thử kết nối lại</button></div>` : ''}
    </div>`;
  const retry = byId('vault-gate').querySelector('#vault-retry');
  if (retry) retry.onclick = () => runCmd('vaultRefresh');
}

function renderHeaderStatus() {
  applySeasonTheme();
  updateHistoryButtons();
  const spec = activeSeasonSpec();
  byId('project').querySelector('b').textContent = state.project.name || (isTetSeason() ? 'Tết 2026' : 'Giáng sinh 2026');

  const seasonLabel = byId('season-pill-label');
  if (seasonLabel) {
    seasonLabel.textContent = state.ready ? (spec.labels?.displayName || 'Noel') : 'Đang đồng bộ…';
  }

  const updDot = byId('update-dot');
  const updBtn = byId('update-btn');
  const hasUpdate = state.update?.state === 'available';
  if (updDot) updDot.hidden = !hasUpdate;
  if (updBtn) {
    updBtn.title = hasUpdate
      ? `Đã có phiên bản mới v${state.update.latestVersion} — bấm để cập nhật`
      : `Kiểm tra cập nhật (v${state.version})`;
  }

  const liveDot = byId('st-live-dot');
  const liveTxt = byId('st-live-text');
  if (state.tiktok.connected) {
    liveDot.className = 'online';
    liveTxt.textContent = 'Live';
  } else if (state.tiktok.connecting) {
    liveDot.className = 'dev';
    liveTxt.textContent = 'Kết nối…';
  } else {
    liveDot.className = 'offline';
    liveTxt.textContent = 'Offline';
  }

  const obsDot = byId('st-obs-dot');
  const obsTxt = byId('st-obs-text');
  obsDot.className = state.obs.connected ? 'online' : 'offline';
  obsTxt.textContent = state.obs.connected ? (state.obs.sourceReady ? 'Live' : 'Online') : 'Offline';
  byId('st-scene').textContent = state.obs.selected?.name || 'Chưa chọn';
  byId('st-version').textContent = 'v' + state.version;

  byId('decor').classList.toggle('active', state.page === 'decor');
  byId('live').classList.toggle('active', state.page === 'live');
  byId('obs').classList.toggle('active', state.page === 'obs');
}

// --- Library Panel ---
function renderLibrary() {
  const spec = activeSeasonSpec();
  byId('lib-title').textContent = spec.labels.panelTitle || 'Thư viện';
  byId('replace-gift-label').textContent = spec.labels.replaceGift || 'Thay quà trong châu đã chọn';
  byId('catalog-status').textContent = state.catalogStatus;
  byId('favorites').classList.toggle('active', state.onlyFav);
  const uploadBtn = byId('upload');
  uploadBtn.disabled = state.mediaBusy;
  uploadBtn.classList.remove('is-pro-locked');
  uploadBtn.innerHTML = icon('image-plus') + 'Thêm ảnh';

  const cats = [
    ['trees', 'Cây'],
    ['stickers', 'Sticker'],
    ['banners', 'Banner'],
    ['balls', spec.labels.ornamentTab || 'Châu'],
    ['gifts', 'Quà'],
  ];
  const tabsEl = byId('tabs');
  tabsEl.replaceChildren();
  for (const [key, label] of cats) {
    const btn = document.createElement('button');
    btn.className = state.palette === key ? 'active' : '';
    btn.textContent = label;
    btn.onclick = () => { state.palette = key; state.assetPage = 0; renderLibrary(); };
    tabsEl.append(btn);
  }

  const has3dTrees = Array.isArray(state.catalog?.trees3d) && state.catalog.trees3d.length > 0;
  if (!has3dTrees && state.treeSubTab === '3d') state.treeSubTab = 'basic';
  const showTreeSub = state.palette === 'trees' && has3dTrees;
  const subEl = byId('tree-subtabs');
  subEl.hidden = !showTreeSub;
  if (showTreeSub) {
    subEl.querySelectorAll('button[data-tsub]').forEach(btn => {
      btn.classList.toggle('active', btn.dataset.tsub === state.treeSubTab);
      if (btn.dataset.tsub === '3d') btn.textContent = 'Cây 3D';
    });
  }

  const isGifts = state.palette === 'gifts';
  const isTrees3d = state.palette === 'trees' && state.treeSubTab === '3d' && has3dTrees;
  byId('gift-controls').hidden = !isGifts;
  byId('gift-sort').value = String(state.giftSort);
  byId('replace-gift').checked = state.replaceGift;

  const rawItems = isTrees3d ? (state.catalog?.trees3d || []) : (state.catalog?.[state.palette] || []);
  const q = normText(state.query);
  let rows = rawItems.map((item, index) => {
    const name = (item.vi && item.vi.length ? item.vi : item.name) || spec.labels.displayName;
    const src = item.src || '';
    const coins = num(item.coins, 0);
    const favKey = `${isTrees3d ? 'trees3d' : state.palette}:${src || item.id || index}`;
    return { index, item, name, src, coins, favKey, is3d: isTrees3d };
  }).filter(r => {
    if (state.onlyFav && !favorites.has(r.favKey)) return false;
    if (!q) return true;
    return normText(r.name).includes(q) || normText(r.item.name).includes(q) || normText(r.item.id).includes(q);
  });

  if (isGifts) {
    rows.sort((a, b) => {
      if (state.giftSort === 1) return b.coins - a.coins;
      if (state.giftSort === 2) return a.name.localeCompare(b.name, 'vi');
      return a.coins - b.coins;
    });
  }

  const perPage = 12;
  const pages = Math.max(1, Math.ceil(rows.length / perPage));
  state.assetPage = clamp(state.assetPage, 0, pages - 1);
  byId('count').textContent = `${rows.length} tài nguyên`;
  byId('page').textContent = `${state.assetPage + 1} / ${pages}`;
  byId('prev').disabled = state.assetPage === 0;
  byId('next').disabled = state.assetPage >= pages - 1;

  const grid = byId('grid');
  grid.replaceChildren();
  if (!rows.length) {
    grid.innerHTML = '<span style="grid-column:1/-1;text-align:center;padding:18px 0;color:#bcb8d5">Không có tài nguyên phù hợp</span>';
    return;
  }

  const active3d = isTree3d();
  const activeTreeIdx = !active3d && !state.project.customTree?.src ? (state.project.tree || 0) : -1;
  const selObj = selectedObject();

  for (const row of rows.slice(state.assetPage * perPage, state.assetPage * perPage + perPage)) {
    const isActive =
      (row.is3d && active3d && state.project.tree3dId === row.item.id) ||
      (state.palette === 'trees' && !row.is3d && row.index === activeTreeIdx) ||
      (state.palette === 'stickers' && selObj?.type === 'sticker' && selObj.sticker === row.index) ||
      (state.palette === 'banners' && selObj?.type === 'banner' && selObj.banner === row.index) ||
      (state.palette === 'balls' && selObj?.type === 'ball' && selObj.shape === row.index + 10) ||
      (state.palette === 'gifts' && selObj?.type === 'ball' && selObj.src && selObj.src === row.src);

    const card = document.createElement('button');
    card.className = 'card' + (isActive ? ' active' : '');
    card.title = isGifts ? `${row.name} (${fmtNum(row.coins)} xu)` : row.name;
    const imgUrl = resolveAssetUrl(row.src);
    const badge3dHtml = row.is3d ? '<span class="badge-3d">3D</span>' : '';
    card.innerHTML =
      `<img draggable="false" loading="lazy" alt="">` +
      `<span>${esc(row.name)}</span>` +
      badge3dHtml +
      (isGifts ? `<span class="coin-tag">${fmtNum(row.coins)} xu</span>` : '') +
      `<i title="Yêu thích" class="${favorites.has(row.favKey) ? 'liked' : ''}">${icon('heart')}</i>` +
      (isActive ? `<div class="tick">${icon('check')}</div>` : '');
    if (imgUrl) card.querySelector('img').src = imgUrl;
    card.querySelector('i').onclick = e => {
      e.stopPropagation();
      if (favorites.has(row.favKey)) favorites.delete(row.favKey);
      else favorites.add(row.favKey);
      saveFavorites();
      renderLibrary();
    };
    card.onclick = () => onChooseAsset(row);
    grid.append(card);
  }
}

function onChooseAsset(row) {
  state.preview = false;
  state.hand = false;
  if (state.palette === 'trees') {
    if (row.is3d) {
      runCmd('setTree3d', { id: row.item.id });
    } else {
      runCmd('setTree', { index: row.index });
    }
    return;
  }
  const selObj = selectedObject();
  if (state.palette === 'gifts' && state.replaceGift && selObj?.type === 'ball' && !selObj.locked) {
    runCmd('replaceBallGift', { id: selObj.id, src: row.src, name: row.name });
    return;
  }
  const object =
    state.palette === 'stickers'
      ? { type: 'sticker', sticker: row.index, name: row.name, x: 360, y: 680, size: 105 }
      : state.palette === 'banners'
      ? { type: 'banner', banner: row.index, name: row.name, x: 360, y: 92, size: 420 }
      : state.palette === 'balls'
      ? { type: 'ball', shape: row.index + 10, name: row.name, x: 360, y: 640, size: 94, anim: 10, cord: 65, speed: 100, intensity: 100 }
      : { type: 'ball', shape: 10, name: row.name, src: row.src, x: 360, y: 640, size: 94, anim: 10, cord: 65, speed: 100, intensity: 100 };
  runCmd('addObject', { object });
}

// --- Stage 9:16 Rendering, Animations & Interactions ---
const board = byId('board');
const viewport = byId('viewport');
const sceneObjectsEl = byId('scene-objects');
const hangLayerEl = byId('hang-layer');
const cordCanvas = byId('cord-canvas');
const cordCtx = cordCanvas.getContext('2d');
const fxCanvas = byId('fx-canvas');
const fxCtx = fxCanvas.getContext('2d');
const domLayers = new Map();

function layoutBoard() {
  const vw = viewport.clientWidth;
  const vh = viewport.clientHeight;
  if (vw <= 0 || vh <= 0) return;
  const k = Math.min((vw - 12) / 720, (vh - 12) / 1280) * state.zoom;
  const w = Math.max(1, 720 * k);
  const h = Math.max(1, 1280 * k);
  board.style.width = w + 'px';
  board.style.height = h + 'px';
  board.style.left = `calc(50% + ${state.pan[0]}px)`;
  board.style.top = `calc(50% + ${state.pan[1]}px)`;
  byId('zoom-out').textContent = Math.round(state.zoom * 100) + '%';
  viewport.style.cursor = state.hand ? 'grab' : 'default';
}

function boardScale() {
  return (board.clientWidth || 360) / 720;
}

function ensureLayerEl(key, isVideo) {
  let el = domLayers.get(key);
  const wantsTag = isVideo ? 'VIDEO' : 'IMG';
  if (el && el.dataset.mediaTag !== wantsTag) {
    el.remove();
    el = null;
    domLayers.delete(key);
  }
  if (!el) {
    el = document.createElement('div');
    el.className = 'obj';
    el.dataset.key = key;
    el.dataset.mediaTag = wantsTag;
    const main = isVideo ? document.createElement('video') : document.createElement('img');
    main.className = 'main-media';
    main.draggable = false;
    if (isVideo) {
      main.muted = true;
      main.loop = true;
      main.autoplay = true;
      main.playsInline = true;
    } else {
      main.alt = '';
    }
    el.append(main);
    el.addEventListener('pointerdown', onLayerPointerDown);
    domLayers.set(key, el);
  }
  return el;
}

function syncHandles(el, show) {
  const existing = el.querySelectorAll(':scope > i.h');
  if (show) {
    if (existing.length !== 4) {
      existing.forEach(n => n.remove());
      for (let c = 0; c < 4; c++) {
        const h = document.createElement('i');
        h.className = 'h';
        h.dataset.c = String(c);
        el.append(h);
      }
    }
  } else if (existing.length) {
    existing.forEach(n => n.remove());
  }
}

function drawCord(hook, opacity) {
  cordCtx.save();
  cordCtx.globalAlpha = clamp(opacity, 0, 1);
  cordCtx.lineCap = 'round';
  cordCtx.strokeStyle = 'rgba(24,14,6,.72)';
  cordCtx.lineWidth = hook.width + 2.4;
  cordCtx.beginPath(); cordCtx.moveTo(hook.x, hook.y); cordCtx.lineTo(hook.endX, hook.endY); cordCtx.stroke();
  cordCtx.strokeStyle = '#e4b254';
  cordCtx.lineWidth = hook.width;
  cordCtx.beginPath(); cordCtx.moveTo(hook.x, hook.y); cordCtx.lineTo(hook.endX, hook.endY); cordCtx.stroke();
  cordCtx.strokeStyle = '#fff5ca';
  cordCtx.lineWidth = Math.max(0.8, hook.width * 0.42);
  cordCtx.beginPath(); cordCtx.moveTo(hook.x, hook.y); cordCtx.lineTo(hook.endX, hook.endY); cordCtx.stroke();
  cordCtx.fillStyle = 'rgba(24,14,6,.72)';
  cordCtx.beginPath(); cordCtx.arc(hook.x, hook.y, hook.radius + 1.2, 0, Math.PI * 2); cordCtx.fill();
  cordCtx.fillStyle = '#e4b254';
  cordCtx.beginPath(); cordCtx.arc(hook.x, hook.y, hook.radius, 0, Math.PI * 2); cordCtx.fill();
  cordCtx.fillStyle = '#fff5ca';
  cordCtx.beginPath(); cordCtx.arc(hook.x - hook.radius * 0.22, hook.y - hook.radius * 0.22, Math.max(0.8, hook.radius * 0.42), 0, Math.PI * 2); cordCtx.fill();
  cordCtx.strokeStyle = '#e4b254';
  cordCtx.lineWidth = 1.5;
  cordCtx.beginPath(); cordCtx.arc(hook.endX, hook.endY, Math.max(1.5, hook.radius * 0.72), 0, Math.PI * 2); cordCtx.stroke();
  cordCtx.restore();
}

function renderSceneFrame(ms) {
  const now = Date.now();
  const scale = boardScale();
  cordCtx.clearRect(0, 0, 720, 1280);

  const entries = layerOrderEntries();
  const aliveKeys = new Set();
  const orderedEls = [];

  for (const entry of entries) {
    if (entry.key === 'tree') {
      const hidden = state.project.treeHidden === true;
      const mode3d = isTree3d();
      const src = treeSrc();
      const tf = treeTransform();
      if (hidden || (!mode3d && !src) || !tf) {
        disposeTree3d();
        continue;
      }
      aliveKeys.add('tree');
      const el = ensureLayerEl('tree', false);
      const img = el.querySelector(':scope > .main-media');
      const opacity = clamp(num(state.project.treeOpacity, 100), 0, 100) / 100;
      const filter = buildFilter(state.project.treeFilter, scale);
      let host3d = el.querySelector(':scope > .tree3d-host');
      if (mode3d) {
        img.hidden = true;
        img.style.display = 'none';
        if (!host3d) {
          host3d = document.createElement('div');
          host3d.className = 'tree3d-host';
          el.prepend(host3d);
        }
        host3d.hidden = false;
        host3d.style.opacity = opacity;
        host3d.style.filter = filter;
        syncTree3dRuntime(host3d);
      } else {
        disposeTree3d();
        if (host3d) host3d.remove();
        img.hidden = false;
        img.style.display = '';
        const url = resolveAssetUrl(src);
        if (img.dataset.src !== url) { img.dataset.src = url; img.src = url; }
        img.style.opacity = opacity;
        img.style.filter = filter;
      }
      const locked = state.project.treeLocked === true;
      const selected = state.selected === 'tree' && !state.preview && !state.hand;
      el.classList.toggle('selected', selected);
      el.style.pointerEvents = (state.preview || state.hand) ? 'none' : 'auto';
      el.style.cursor = locked ? 'default' : 'move';
      el.style.left = (tf.cx / 720 * 100) + '%';
      el.style.top = (tf.cy / 1280 * 100) + '%';
      el.style.width = (tf.w / 720 * 100) + '%';
      el.style.height = (tf.h / 1280 * 100) + '%';
      el.style.transform = `translate(-50%,-50%) rotate(${tf.rotDeg}deg)`;
      syncHandles(el, selected && !locked);
      orderedEls.push(el);
      continue;
    }

    const raw = entry.object;
    if (raw.hidden === true || (raw.type === 'heartjar' && raw.enabled === false)) continue;
    if (isLiveAttachedOn3dTree(raw, now)) continue;
    const vis = liveVisual(raw, now);
    if (!vis) continue;

    const isVideo = raw.type === 'media' && raw.mediaKind === 'video';
    aliveKeys.add(entry.key);
    const el = ensureLayerEl(entry.key, isVideo);
    const main = el.querySelector(':scope > .main-media');

    const [w, h] = objectDimensions(vis);
    const opacity = clamp(num(vis.opacity, 100), 0, 100) / 100;
    const rot = num(vis.rot, 0);

    if (vis._hanger) drawCord(vis._hanger, opacity);

    const src = objectVisualSrc(vis);
    const url = resolveAssetUrl(src);
    if (url) {
      main.hidden = false;
      if (main.dataset.src !== url) {
        main.dataset.src = url;
        main.src = url;
        if (isVideo) main.play().catch(() => {});
      }
    } else {
      main.hidden = true;
    }

    // Ball fallback & inner gift image & LIVE avatar/caption
    let fb = el.querySelector(':scope > .ball-fallback');
    if (vis.type === 'ball' && !url) {
      if (!fb) { fb = document.createElement('div'); fb.className = 'ball-fallback'; el.prepend(fb); }
    } else if (fb) fb.remove();

    let inner = el.querySelector(':scope > .ball-inner');
    if (vis.type === 'ball' && vis.src) {
      const innerUrl = resolveAssetUrl(vis.src);
      if (!inner) { inner = document.createElement('img'); inner.className = 'ball-inner'; inner.draggable = false; el.append(inner); }
      if (inner.dataset.src !== innerUrl) { inner.dataset.src = innerUrl; inner.src = innerUrl; }
      inner.style.opacity = opacity;
      inner.style.filter = buildFilter(vis, scale);
    } else if (inner) inner.remove();

    let av = el.querySelector(':scope > .live-avatar');
    if (vis.type === 'ball' && vis.live && state.project.live?.avatars === true && vis.avatar) {
      const avUrl = resolveAssetUrl(vis.avatar);
      if (!av) { av = document.createElement('img'); av.className = 'live-avatar'; av.draggable = false; el.append(av); }
      if (av.dataset.src !== avUrl) { av.dataset.src = avUrl; av.src = avUrl; }
      av.style.opacity = opacity;
      av.style.transform = `translate(-50%,-50%) rotate(${-rot}deg)`;
    } else if (av) av.remove();

    let cap = el.querySelector(':scope > .live-caption');
    if (vis.type === 'ball' && vis.live) {
      if (!cap) { cap = document.createElement('div'); cap.className = 'live-caption'; el.append(cap); }
      const sender = state.project.live?.names === true ? `${(vis.sender || '').slice(0, 18)} ` : '';
      cap.textContent = `${sender}×${num(vis.liveQty, 1)}`;
      cap.style.opacity = opacity;
      cap.style.fontSize = Math.max(7, Math.round(16 * scale)) + 'px';
      cap.style.transform = `translate(-50%,-50%) rotate(${-rot}deg)`;
    } else if (cap) cap.remove();

    let jarCap = el.querySelector(':scope > .jar-caption');
    if (vis.type === 'heartjar') {
      if (!jarCap) { jarCap = document.createElement('div'); jarCap.className = 'jar-caption'; el.append(jarCap); }
      const hearts = num(state.project.live?.heartTotal, 0) + num(state.project.live?.heartTestTotal, 0);
      jarCap.textContent = `${fmtNum(hearts)} tim`;
      jarCap.style.opacity = opacity;
      jarCap.style.fontSize = Math.max(8, Math.round(20 * scale)) + 'px';
      jarCap.style.transform = `translate(-50%,-50%) rotate(${-rot}deg)`;
    } else if (jarCap) jarCap.remove();

    const locked = raw.locked === true;
    const selected = state.selected === entry.key && !state.preview && !state.hand;
    el.classList.toggle('selected', selected);
    el.style.pointerEvents = (state.preview || state.hand) ? 'none' : 'auto';
    el.style.cursor = locked ? 'default' : 'move';
    el.style.left = (num(vis.x, 360) / 720 * 100) + '%';
    el.style.top = (num(vis.y, 680) / 1280 * 100) + '%';
    el.style.width = (w / 720 * 100) + '%';
    el.style.height = (h / 1280 * 100) + '%';
    el.style.transform = `translate(-50%,-50%) rotate(${rot}deg)`;
    main.style.opacity = opacity;
    main.style.filter = buildFilter(vis, scale);
    syncHandles(el, selected && !locked);
    orderedEls.push(el);
  }

  // Remove stale DOM nodes (and cleanly pause removed videos)
  for (const [key, el] of domLayers) {
    if (!aliveKeys.has(key)) {
      const vid = el.querySelector('video');
      if (vid) { vid.pause(); vid.removeAttribute('src'); vid.load(); }
      el.remove();
      domLayers.delete(key);
    }
  }
  // Keep DOM z-order matching layerOrder without destroying nodes
  orderedEls.forEach((el, idx) => {
    if (sceneObjectsEl.children[idx] !== el) {
      sceneObjectsEl.insertBefore(el, sceneObjectsEl.children[idx] || null);
    }
  });

  drawParticles(ms);
}

function drawApricotBlossom(ctx, x, y, r, rot, alpha) {
  ctx.save();
  ctx.translate(x, y);
  ctx.rotate(rot);
  ctx.globalAlpha = clamp(alpha, 0, 1);
  // 5 golden apricot blossom petals (hoa mai vàng)
  ctx.fillStyle = '#ffdf5e';
  const pr = r * 0.48;
  const dist = r * 0.50;
  for (let k = 0; k < 5; k++) {
    const a = k * (Math.PI * 2 / 5);
    ctx.beginPath();
    ctx.ellipse(Math.cos(a) * dist, Math.sin(a) * dist, pr, pr * 0.78, a, 0, Math.PI * 2);
    ctx.fill();
  }
  ctx.fillStyle = '#f59f1f';
  ctx.beginPath();
  ctx.arc(0, 0, r * 0.24, 0, Math.PI * 2);
  ctx.fill();
  ctx.restore();
}

function drawParticles(ms) {
  fxCtx.clearRect(0, 0, 720, 1280);
  const p = state.project;
  const speed = clamp(num(p.fxSpeed, 100), 0, 400) / 100;
  const power = clamp(num(p.fxPower, 100), 0, 300) / 100;
  const time = ms / 1000 * speed;
  const now = Date.now();
  const tetMode = isTetSeason();
  const msFx = activeHeartEffects(now);
  const msActive = msFx.length > 0;
  const msElapsed = msActive ? Math.max(0, (now - num(p.live?.heartStormFrom, 0)) / 1000) : 0;
  const msLeft = msActive ? Math.max(0, (num(p.live?.heartStormUntil, 0) - now) / 1000) : 0;
  const msEnv = msActive ? clamp(Math.min(msElapsed / 0.55, msLeft / 0.65), 0, 1) : 0;

  for (const id of [0, 3]) {
    const msMatch = id === 0 ? msFx.includes('snow') : msFx.includes('star_twinkle');
    const liveFx = id === 0 ? msMatch : (num(p.live?.giftBurstUntil, 0) > now || msMatch);
    if (!liveFx && (!Array.isArray(p.fx) || !p.fx.includes(id))) continue;
    const baseCount = id === 0 ? (tetMode ? (msMatch ? 44 : 30) : (msMatch ? 80 : 55)) : (msMatch ? 52 : 34);
    const count = Math.min(130, Math.round(baseCount * power));
    for (let i = 0; i < count; i++) {
      const seeded = salt => {
        let v = Math.imul(i + 1, salt) >>> 0;
        const r = salt % 17 + 1;
        v = ((v << r) | (v >>> (32 - r))) >>> 0;
        return (v % 10007) / 10007;
      };
      const a = seeded(0xA341316C), b = seeded(0xC8013EA4), detail = seeded(0xAD90777D);
      if (id === 0) {
        const x = a * 720 + Math.sin(time * 0.75 + b * 9) * (tetMode ? 36 : 25);
        const y = (b * 1280 + time * (35 + detail * 75)) % 1280;
        const alpha = ((tetMode ? 150 + detail * 95 : 75 + detail * 130) / 255) * (msMatch && !(Array.isArray(p.fx) && p.fx.includes(0)) ? msEnv : 1);
        if (tetMode) {
          drawApricotBlossom(fxCtx, x, y, 5.2 + detail * 6.5, time * (0.8 + detail * 1.5) + i * 1.3, alpha);
        } else {
          fxCtx.beginPath();
          fxCtx.fillStyle = `rgba(244,252,255,${alpha})`;
          fxCtx.arc(x, y, 1.5 + detail * 4, 0, Math.PI * 2);
          fxCtx.fill();
        }
      } else {
        const alpha = Math.pow(Math.max(0, Math.sin(time * 2.1 + detail * 16)), 6) *
          (msMatch && !(Array.isArray(p.fx) && p.fx.includes(3)) && num(p.live?.giftBurstUntil, 0) <= now ? msEnv : 1);
        if (alpha < 0.01) continue;
        const x = 40 + a * 640, y = 140 + b * 1050, r = 3 + detail * 10;
        fxCtx.beginPath();
        fxCtx.fillStyle = `rgba(255,243,198,${alpha})`;
        for (let pt = 0; pt < 8; pt++) {
          const ang = pt * Math.PI / 4, len = pt % 2 ? r * 0.19 : r;
          fxCtx.lineTo(x + Math.cos(ang) * len, y + Math.sin(ang) * len);
        }
        fxCtx.closePath();
        fxCtx.fill();
      }
    }
  }

  // 2D fallback rendering for garland_sweep & star_crown when using a 2D Basic Tree
  if (msActive && !isTree3d() && p.treeHidden !== true) {
    const tf = treeTransform();
    if (tf) {
      const hasGarland = msFx.includes('garland_sweep');
      const hasCrown = msFx.includes('star_crown');
      let crownFlash = 0;

      fxCtx.save();
      fxCtx.globalCompositeOperation = 'lighter';

      if (hasGarland) {
        const cycle = 3.6;
        const u = (msElapsed % cycle) / cycle;
        const head = u * 1.24;
        const turns = 4.5;
        const samples = 150;
        const spiralAt = t => {
          const ang = -1.55 + turns * Math.PI * 2 * t;
          const rad = 0.04 + 0.42 * Math.pow(Math.max(0, 1 - t), 0.92);
          const uPos = 0.5 + rad * Math.sin(ang);
          const vPos = 0.87 - 0.77 * t + 0.016 * Math.cos(ang);
          const front = Math.cos(ang); // > 0 on front side
          return { pt: toWorld(tf, uPos, vPos), front };
        };
        for (let i = 0; i < samples; i++) {
          const t = i / (samples - 1);
          const behind = head - t;
          if (behind < -0.03 || behind > 0.40) continue;
          const trail = clamp(1 - behind / 0.40, 0, 1) * clamp((behind + 0.03) / 0.03, 0, 1);
          const lead = Math.exp(-Math.pow(behind * 22, 2));
          const { pt, front } = spiralAt(t);
          const depthAlpha = front >= 0 ? 1 : 0.34;
          const alpha = clamp((trail * 0.75 + lead) * depthAlpha * msEnv, 0, 1);
          const r = (3.5 + trail * 6.5 + lead * 11) * (tf.w / 620);
          const grad = fxCtx.createRadialGradient(pt.x, pt.y, 0, pt.x, pt.y, r);
          grad.addColorStop(0, `rgba(255,252,230,${alpha})`);
          grad.addColorStop(0.42, `rgba(255,212,112,${alpha * 0.78})`);
          grad.addColorStop(1, 'rgba(182,126,255,0)');
          fxCtx.fillStyle = grad;
          fxCtx.beginPath();
          fxCtx.arc(pt.x, pt.y, r, 0, Math.PI * 2);
          fxCtx.fill();
        }
        if (head <= 1.08) {
          const { pt } = spiralAt(clamp(head, 0, 1));
          const lr = (20 + 6 * Math.sin(ms / 60)) * (tf.w / 620);
          const lg = fxCtx.createRadialGradient(pt.x, pt.y, 0, pt.x, pt.y, lr);
          lg.addColorStop(0, `rgba(255,255,245,${0.95 * msEnv})`);
          lg.addColorStop(0.35, `rgba(255,220,115,${0.7 * msEnv})`);
          lg.addColorStop(1, 'rgba(180,120,255,0)');
          fxCtx.fillStyle = lg;
          fxCtx.beginPath();
          fxCtx.arc(pt.x, pt.y, lr, 0, Math.PI * 2);
          fxCtx.fill();
        }
        if (head > 0.94 && head < 1.24) {
          crownFlash = Math.sin(clamp((head - 0.94) / 0.30, 0, 1) * Math.PI);
        }
      }

      const halo = Math.max(hasCrown ? msEnv * (0.68 + 0.32 * Math.sin(ms / 160)) : 0, crownFlash * msEnv * 0.95);
      if (halo > 0.02) {
        const apex = toWorld(tf, 0.5, 0.08);
        const hr = (48 + 34 * halo) * (tf.w / 620);
        const hg = fxCtx.createRadialGradient(apex.x, apex.y, 0, apex.x, apex.y, hr);
        hg.addColorStop(0, `rgba(255,254,236,${halo})`);
        hg.addColorStop(0.35, `rgba(255,222,128,${halo * 0.65})`);
        hg.addColorStop(1, 'rgba(176,122,255,0)');
        fxCtx.fillStyle = hg;
        fxCtx.beginPath();
        fxCtx.arc(apex.x, apex.y, hr, 0, Math.PI * 2);
        fxCtx.fill();

        // Rotating 8-point crown star rays
        const rayR = hr * 0.85;
        const rot = ms / 900;
        fxCtx.fillStyle = `rgba(255,248,210,${halo * 0.85})`;
        fxCtx.beginPath();
        for (let pt = 0; pt < 16; pt++) {
          const ang = rot + pt * Math.PI / 8;
          const len = pt % 2 ? rayR * 0.16 : rayR;
          const rx = apex.x + Math.cos(ang) * len;
          const ry = apex.y + Math.sin(ang) * len;
          if (pt === 0) fxCtx.moveTo(rx, ry);
          else fxCtx.lineTo(rx, ry);
        }
        fxCtx.closePath();
        fxCtx.fill();
      }
      fxCtx.restore();
    }
  }
}

function renderHangPoints() {
  hangLayerEl.replaceChildren();
  const show = state.project.treeHidden !== true && state.project.live?.showHangPoints !== false && !state.preview && !state.hand;
  if (isTree3d()) {
    if (tree3dRuntime.api) tree3dRuntime.api.setShowAnchors(show);
    return;
  }
  if (!show) return;
  const tf = treeTransform();
  const pts = state.project.hangPoints;
  if (!tf || !Array.isArray(pts) || !pts.length) return;

  const used = new Set(
    (state.project.objects || [])
      .filter(o => o.live === true && o.treeAttached !== false && Number.isInteger(o.hangIndex))
      .map(o => o.hangIndex)
  );

  pts.forEach((pt, idx) => {
    const u = num(pt.u, -1), v = num(pt.v, -1);
    if (u < 0 || v < 0) return;
    const world = toWorld(tf, u, v);
    const dot = document.createElement('div');
    dot.className = 'hang-dot' + (used.has(idx) ? ' used' : '');
    dot.style.left = (world.x / 720 * 100) + '%';
    dot.style.top = (world.y / 1280 * 100) + '%';
    dot.title = `Nốt bám #${idx + 1} · Kéo để đổi vị trí trên vùng ảnh`;
    dot.onpointerdown = e => {
      if (e.button !== 0) return;
      e.stopPropagation();
      dot.classList.add('dragging');
      activeDrag = {
        type: 'hang',
        index: idx,
        dot,
        checkpointed: false,
        lastSent: 0,
      };
      viewport.setPointerCapture(e.pointerId);
    };
    hangLayerEl.append(dot);
  });
}

// 60fps animation loop for hanging physics & snow/star FX
let lastAnimFrame = 0;
let wasAnimating = false;
function animTick(ms) {
  const p = state.project;
  const now = Date.now();
  const animating =
    (Array.isArray(p.fx) && p.fx.some(id => id === 0 || id === 3)) ||
    num(p.live?.heartStormUntil, 0) > now ||
    num(p.live?.giftBurstUntil, 0) > now ||
    (p.objects || []).some(o => o.live || o.anim === 10);
  if (state.ready && (animating || wasAnimating) && ms - lastAnimFrame >= 16) {
    lastAnimFrame = ms;
    wasAnimating = animating;
    renderSceneFrame(ms);
  }
  requestAnimationFrame(animTick);
}
requestAnimationFrame(animTick);

// --- Canvas Pointer Gestures (Move, Fixed-Opposite-Corner Resize, Pan, Hang Drag) ---
let lastPatchTime = 0;

function onLayerPointerDown(e) {
  if (e.button !== 0 || state.preview || state.hand) return;
  e.stopPropagation();
  const el = e.currentTarget;
  const key = el.dataset.key;
  state.selected = key;
  renderProperties();
  renderLayerList();
  renderLibrary();

  const isTree = key === 'tree';
  const obj = isTree ? null : selectedObject();
  const locked = isTree ? state.project.treeLocked === true : obj?.locked === true;
  if (locked) {
    renderSceneFrame(performance.now());
    return;
  }

  const handle = e.target.closest('i.h');
  const corner = handle ? Number(handle.dataset.c) : null;
  const rect = board.getBoundingClientRect();
  const k = 720 / rect.width;
  const px = (e.clientX - rect.left) * k;
  const py = (e.clientY - rect.top) * k;

  if (isTree) {
    const tf = treeTransform();
    if (!tf) return;
    const corners = [
      [-tf.w / 2, -tf.h / 2], [tf.w / 2, -tf.h / 2], [tf.w / 2, tf.h / 2], [-tf.w / 2, tf.h / 2],
    ].map(([dx, dy]) => {
      const c = Math.cos(tf.rotRad), s = Math.sin(tf.rotRad);
      return [tf.cx + c * dx - s * dy, tf.cy + s * dx + c * dy];
    });
    activeDrag = {
      type: corner !== null ? 'scale' : 'move',
      target: 'tree',
      corner,
      startPtr: [px, py],
      startAmount: clamp(num(state.project.treeScale, 100), 10, 400),
      startCenter: [tf.cx, tf.cy],
      treeOffset: tf.offset,
      corners,
      checkpointed: false,
      changed: false,
    };
  } else if (obj) {
    const [w, h] = objectDimensions(obj);
    const cx = num(obj.x, 360), cy = num(obj.y, 680);
    const rotRad = num(obj.rot, 0) * Math.PI / 180;
    const corners = [
      [-w / 2, -h / 2], [w / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2],
    ].map(([dx, dy]) => {
      const c = Math.cos(rotRad), s = Math.sin(rotRad);
      return [cx + c * dx - s * dy, cy + s * dx + c * dy];
    });
    activeDrag = {
      type: corner !== null ? 'scale' : 'move',
      target: 'object',
      id: obj.id,
      corner,
      startPtr: [px, py],
      startAmount: clamp(num(obj.size, 94), 12, 1200),
      startCenter: [cx, cy],
      corners,
      checkpointed: false,
      changed: false,
    };
  }
  viewport.setPointerCapture(e.pointerId);
  renderSceneFrame(performance.now());
}

viewport.addEventListener('pointerdown', e => {
  if (state.hand || e.button === 1) {
    activeDrag = { type: 'pan', x: e.clientX, y: e.clientY, start: [...state.pan] };
    viewport.setPointerCapture(e.pointerId);
  }
});

viewport.addEventListener('pointermove', e => {
  if (!activeDrag) return;
  const d = activeDrag;
  if (d.type === 'pan') {
    state.pan = [d.start[0] + (e.clientX - d.x), d.start[1] + (e.clientY - d.y)];
    layoutBoard();
    return;
  }
  const rect = board.getBoundingClientRect();
  const k = 720 / rect.width;
  const px = (e.clientX - rect.left) * k;
  const py = (e.clientY - rect.top) * k;

  if (d.type === 'hang') {
    const tf = treeTransform();
    if (!tf) return;
    const uv = toLocal(tf, px, py);
    const now = performance.now();
    if (now - d.lastSent >= 30) {
      d.lastSent = now;
      const cp = !d.checkpointed;
      d.checkpointed = true;
      call('moveHangPoint', { index: d.index, u: uv.u, v: uv.v, checkpoint: cp })
        .then(applyGeometryPatch).catch(() => {});
    }
    return;
  }

  const dx = px - d.startPtr[0];
  const dy = py - d.startPtr[1];
  let cx = d.startCenter[0] + dx;
  let cy = d.startCenter[1] + dy;
  let amount = d.startAmount;

  if (d.type === 'scale') {
    const anchor = d.corners[(d.corner + 2) % 4];
    const diagX = d.corners[d.corner][0] - anchor[0];
    const diagY = d.corners[d.corner][1] - anchor[1];
    const lenSq = Math.max(0.001, diagX * diagX + diagY * diagY);
    const ratio = Math.max(0.001, ((diagX + dx) * diagX + (diagY + dy) * diagY) / lenSq);
    amount = d.target === 'tree'
      ? clamp(d.startAmount * ratio, 10, 400)
      : clamp(d.startAmount * ratio, 12, 1200);
    const f = amount / d.startAmount;
    cx = anchor[0] + diagX * f * 0.5;
    cy = anchor[1] + diagY * f * 0.5;
  } else if (state.snap) {
    const snapX = Math.abs(cx - 360) < 7;
    const snapY = Math.abs(cy - 640) < 7;
    if (snapX) cx = 360;
    if (snapY) cy = 640;
    board.classList.toggle('gx', snapX);
    board.classList.toggle('gy', snapY);
  }

  d.changed = true;
  const now = performance.now();
  const shouldSend = now - lastPatchTime >= 35;

  if (d.target === 'tree') {
    state.project.treeX = clamp(Math.round(cx - 360), -360, 360);
    state.project.treeY = clamp(Math.round(cy - 680 - d.treeOffset * amount / 100), -640, 640);
    state.project.treeScale = Math.round(amount);
    const tf = treeTransform();
    if (tf) byId('toast').textContent = `${Math.round(tf.w)} × ${Math.round(tf.h)} px`;
    if (shouldSend) {
      lastPatchTime = now;
      const cp = !d.checkpointed;
      d.checkpointed = true;
      call('patchTree', {
        checkpoint: cp,
        fields: { treeX: state.project.treeX, treeY: state.project.treeY, treeScale: state.project.treeScale },
      }).then(applyGeometryPatch).catch(() => {});
    }
  } else {
    const obj = (state.project.objects || []).find(o => o.id === d.id);
    if (!obj) return;
    obj.x = clamp(Math.round(cx), 0, 720);
    obj.y = clamp(Math.round(cy), 0, 1280);
    obj.size = Math.round(amount);
    const [ow, oh] = objectDimensions(obj);
    byId('toast').textContent = `${Math.round(ow)} × ${Math.round(oh)} px`;
    if (shouldSend) {
      lastPatchTime = now;
      const cp = !d.checkpointed;
      d.checkpointed = true;
      call('patchObject', {
        id: obj.id,
        checkpoint: cp,
        fields: { x: obj.x, y: obj.y, size: obj.size },
      }).then(applyGeometryPatch).catch(() => {});
    }
  }

  renderSceneFrame(now);
  renderHangPoints();
  syncSliderValues();
});

function releaseDrag() {
  if (!activeDrag) return;
  const d = activeDrag;
  activeDrag = null;
  board.classList.remove('gx', 'gy');
  byId('toast').textContent = '';

  if (d.type === 'hang') {
    d.dot?.classList.remove('dragging');
  } else if (d.changed) {
    const cp = !d.checkpointed;
    if (d.target === 'tree') {
      call('patchTree', {
        checkpoint: cp,
        fields: { treeX: state.project.treeX, treeY: state.project.treeY, treeScale: state.project.treeScale },
      }).then(applyGeometryPatch).catch(() => {});
    } else if (d.target === 'object') {
      const obj = (state.project.objects || []).find(o => o.id === d.id);
      if (obj) {
        call('patchObject', {
          id: obj.id,
          checkpoint: cp,
          fields: { x: obj.x, y: obj.y, size: obj.size },
        }).then(applyGeometryPatch).catch(() => {});
      }
    }
  }
  if (deferredPush) {
    const next = deferredPush;
    deferredPush = null;
    applySnapshot(next);
  }
}

viewport.addEventListener('pointerup', releaseDrag);
viewport.addEventListener('pointercancel', releaseDrag);
window.addEventListener('blur', releaseDrag);

// --- Inspector Panel (Properties, Effects & Layers) ---
const TREE_BASIC = [
  ['treeScale', 'Kích thước', 10, 400, 100, '%'],
  ['treeX', 'Vị trí X', -360, 360, 0, ''],
  ['treeY', 'Vị trí Y', -640, 640, 0, ''],
  ['treeRot', 'Góc xoay', -180, 180, 0, '°'],
  ['treeOpacity', 'Độ trong suốt', 0, 100, 100, '%'],
];
const OBJ_BASIC = [
  ['size', 'Kích thước', 12, 1200, 94, 'px'],
  ['x', 'Vị trí X', 0, 720, 360, ''],
  ['y', 'Vị trí Y', 0, 1280, 680, ''],
  ['rot', 'Góc xoay', -180, 180, 0, '°'],
  ['opacity', 'Độ trong suốt', 0, 100, 100, '%'],
];
const FX_FIELDS = [
  ['light', 'Độ sáng', 0, 200, 100, '%'],
  ['sat', 'Bão hòa', 0, 200, 100, '%'],
  ['hue', 'Sắc độ', -180, 180, 0, '°'],
  ['contrast', 'Tương phản', 0, 200, 100, '%'],
  ['glow', 'Phát sáng', 0, 40, 0, ''],
];

function currentFieldSpecs() {
  if (state.inspectorTab === 'fx') return FX_FIELDS;
  return state.selected === 'tree' ? TREE_BASIC : OBJ_BASIC;
}

function readFieldValue(key, def) {
  if (state.selected === 'tree') {
    if (state.inspectorTab === 'fx') return num(state.project.treeFilter?.[key], def);
    return num(state.project[key], def);
  }
  const obj = selectedObject();
  return obj ? num(obj[key], def) : def;
}

function syncSliderValues() {
  const specs = currentFieldSpecs();
  const rows = [...byId('fields').children];
  specs.forEach(([key, , min, max, def], idx) => {
    const row = rows[idx];
    if (!row) return;
    const val = Math.round(readFieldValue(key, def));
    const [r, n] = row.querySelectorAll('input');
    if (document.activeElement !== n) n.value = val;
    r.value = val;
    r.style.setProperty('--v', (100 * (val - min) / (max - min)) + '%');
  });
}

function renderProperties() {
  const isTree = state.selected === 'tree';
  const obj = isTree ? null : selectedObject();
  const hasSel = isTree || !!obj;
  const locked = isTree ? state.project.treeLocked === true : obj?.locked === true;
  const off = !hasSel || locked;

  byId('props').classList.toggle('active', state.inspectorTab === 'props');
  byId('fx').classList.toggle('active', state.inspectorTab === 'fx');
  byId('panel-kind').textContent = state.inspectorTab === 'props' ? 'Biến đổi' : 'Hiệu ứng';
  byId('reset').disabled = off;

  const renameBtn = byId('rename');
  renameBtn.disabled = off;
  const thumb = renameBtn.querySelector('img');
  const titleEl = renameBtn.querySelector('b');
  if (hasSel) {
    const src = isTree ? treeSrc() : objectThumbSrc(obj);
    const url = resolveAssetUrl(src);
    thumb.hidden = !url;
    if (url) thumb.src = url;
    titleEl.textContent = isTree ? treeName() : (obj.name || 'Đối tượng');
  } else {
    thumb.hidden = true;
    titleEl.textContent = 'Chưa chọn lớp';
  }

  const fieldsEl = byId('fields');
  fieldsEl.replaceChildren();
  const specs = currentFieldSpecs();

  for (const [key, label, min, max, def, unit] of specs) {
    const row = document.createElement('div');
    row.className = 'field';
    row.innerHTML = `<span>${label}</span><input type="range"><div class="num"><input type="number">${unit}</div>`;
    const [r, n] = row.querySelectorAll('input');
    for (const input of [r, n]) {
      input.min = min; input.max = max; input.disabled = off;
      input.setAttribute('aria-label', label);
    }
    let started = false;
    let lastSent = 0;

    const commit = (rawVal, final) => {
      const val = clamp(Math.round(Number(rawVal)), min, max);
      const cp = !started;
      started = !final;
      sliderBusy = !final;

      if (isTree) {
        if (state.inspectorTab === 'fx') {
          state.project.treeFilter = { light: 100, sat: 100, hue: 0, contrast: 100, glow: 0, ...(state.project.treeFilter || {}), [key]: val };
        } else {
          state.project[key] = val;
        }
      } else if (obj) {
        obj[key] = val;
      }
      r.value = val;
      n.value = val;
      r.style.setProperty('--v', (100 * (val - min) / (max - min)) + '%');
      renderSceneFrame(performance.now());
      renderHangPoints();

      const now = performance.now();
      if (final || cp || now - lastSent >= 35) {
        lastSent = now;
        if (isTree) {
          const fields = state.inspectorTab === 'fx' ? { treeFilter: state.project.treeFilter } : { [key]: val };
          call('patchTree', { checkpoint: cp, fields }).then(applyGeometryPatch).catch(() => {});
        } else if (obj) {
          call('patchObject', { id: obj.id, checkpoint: cp, fields: { [key]: val } }).then(applyGeometryPatch).catch(() => {});
        }
      }
      if (final && deferredPush) {
        const next = deferredPush;
        deferredPush = null;
        applySnapshot(next);
      }
    };

    r.oninput = () => commit(r.value, false);
    r.onchange = () => commit(r.value, true);
    n.onchange = () => commit(n.value === '' ? def : n.value, true);
    n.onkeydown = e => { if (e.key === 'Enter') n.blur(); };
    r.ondblclick = n.ondblclick = () => { if (!off) commit(def, true); };
    fieldsEl.append(row);
  }
  syncSliderValues();

  // Contextual extra controls inside inspector <article>
  const extra = byId('extra-props');
  extra.replaceChildren();
  if (state.inspectorTab === 'fx') {
    const heading = document.createElement('div');
    heading.className = 'ws-muted';
    heading.style.marginTop = '4px';
    heading.textContent = 'Hiệu ứng toàn cảnh (đồng bộ sang OBS)';
    extra.append(heading);
    for (const [fxId, fxName] of [[0, isTetSeason() ? 'Hoa mai rơi' : 'Tuyết rơi'], [3, 'Sao lấp lánh']]) {
      const enabled = Array.isArray(state.project.fx) && state.project.fx.includes(fxId);
      const lbl = document.createElement('label');
      lbl.className = 'prop-check';
      lbl.innerHTML = `<span>${fxName}</span><input type="checkbox"${enabled ? ' checked' : ''}>`;
      lbl.querySelector('input').onchange = e => runCmd('toggleFx', { id: fxId, enabled: e.target.checked });
      extra.append(lbl);
    }
  } else if (isTree && isTree3d() && !locked) {
    const opts = state.project.tree3dOptions || {};
    const heading = document.createElement('div');
    heading.className = 'ws-muted';
    heading.style.marginTop = '4px';
    heading.textContent = isTetSeason() ? 'Tùy chỉnh cây Tết 3D (đồng bộ OBS)' : 'Tùy chỉnh cây thông 3D (đồng bộ OBS)';
    extra.append(heading);

    const add3dSlider = (fieldKey, label, defPct) => {
      const curPct = Math.round(clamp(num(opts[fieldKey], defPct / 100) * 100, 0, 300));
      const row = document.createElement('div');
      row.className = 'field';
      row.innerHTML = `<span>${label}</span><input type="range" min="0" max="300" value="${curPct}"><div class="num"><input type="number" min="0" max="300" value="${curPct}">%</div>`;
      const [sr, sn] = row.querySelectorAll('input');
      sr.style.setProperty('--v', (curPct / 3) + '%');
      let started = false;
      let lastSent = 0;
      const setVal = (v, final) => {
        const pct = clamp(Math.round(Number(v)), 0, 300);
        const val = Math.round(pct) / 100;
        const cp = !started;
        started = !final;
        sliderBusy = !final;
        state.project.tree3dOptions = { spinSpeed: 1, wind: 1, decorations: true, ...(state.project.tree3dOptions || {}), [fieldKey]: val };
        sr.value = sn.value = pct;
        sr.style.setProperty('--v', (pct / 3) + '%');
        applyTree3dRuntimeSettings();
        const now = performance.now();
        if (final || cp || now - lastSent >= 40) {
          lastSent = now;
          call('patchTree3dOptions', { checkpoint: cp, fields: { [fieldKey]: val } }).catch(() => {});
        }
        if (final && deferredPush) {
          const next = deferredPush;
          deferredPush = null;
          applySnapshot(next);
        }
      };
      sr.oninput = () => setVal(sr.value, false);
      sr.onchange = () => setVal(sr.value, true);
      sn.onchange = () => setVal(sn.value === '' ? defPct : sn.value, true);
      sr.ondblclick = sn.ondblclick = () => setVal(defPct, true);
      extra.append(row);
    };
    add3dSlider('spinSpeed', 'Tốc độ xoay', 100);
    add3dSlider('wind', 'Sức gió 3D', 100);

    const decoOn = opts.decorations !== false;
    const decoLbl = document.createElement('label');
    decoLbl.className = 'prop-check';
    decoLbl.innerHTML = `<span>${isTetSeason() ? 'Đèn lồng, lì xì &amp; đồ trang trí gốc' : 'Đèn &amp; châu gốc trên cây'}</span><input type="checkbox"${decoOn ? ' checked' : ''}>`;
    decoLbl.querySelector('input').onchange = e => {
      state.project.tree3dOptions = { spinSpeed: 1, wind: 1, decorations: true, ...(state.project.tree3dOptions || {}), decorations: e.target.checked };
      applyTree3dRuntimeSettings();
      runCmd('patchTree3dOptions', { checkpoint: true, fields: { decorations: e.target.checked } });
    };
    extra.append(decoLbl);

    const rstBtn = document.createElement('button');
    rstBtn.className = 'prop-cta';
    rstBtn.innerHTML = icon('refresh-cw') + 'Đặt lại điểm bám 3D';
    rstBtn.onclick = () => {
      if (tree3dRuntime.api) tree3dRuntime.api.resetAnchors();
      runCmd('resetHangPoints3d');
    };
    extra.append(rstBtn);
  } else if (obj && !locked) {
    if (obj.live === true) {
      const attached = obj.treeAttached !== false;
      const lbl = document.createElement('label');
      lbl.className = 'prop-check';
      lbl.innerHTML = `<span>${esc(activeSeasonSpec().labels.attachTree)}</span><input type="checkbox"${attached ? ' checked' : ''}>`;
      lbl.querySelector('input').onchange = e => runCmd('patchObject', { id: obj.id, checkpoint: true, fields: { treeAttached: e.target.checked } });
      extra.append(lbl);
    } else if (obj.type === 'ball' || obj.type === 'sticker') {
      const hangingOn = obj.anim === 10;
      const lbl = document.createElement('label');
      lbl.className = 'prop-check';
      lbl.innerHTML = `<span>Treo trên dây &amp; đung đưa</span><input type="checkbox"${hangingOn ? ' checked' : ''}>`;
      lbl.querySelector('input').onchange = e => {
        const nextAnim = e.target.checked ? 10 : -1;
        obj.anim = nextAnim;
        runCmd('patchObject', { id: obj.id, checkpoint: true, fields: { anim: nextAnim } }).then(() => renderProperties());
      };
      extra.append(lbl);
      if (hangingOn) {
        const cordVal = Math.round(num(obj.cord, 65));
        const cordRow = document.createElement('div');
        cordRow.className = 'field';
        cordRow.innerHTML = `<span>Độ dài dây</span><input type="range" min="0" max="200" value="${cordVal}"><div class="num"><input type="number" min="0" max="200" value="${cordVal}">%</div>`;
        const [cr, cn] = cordRow.querySelectorAll('input');
        cr.style.setProperty('--v', (cordVal / 2) + '%');
        let cStarted = false;
        const setCord = (v, final) => {
          const val = clamp(Math.round(Number(v)), 0, 200);
          const cp = !cStarted; cStarted = !final;
          obj.cord = val; cr.value = cn.value = val;
          cr.style.setProperty('--v', (val / 2) + '%');
          renderSceneFrame(performance.now());
          call('patchObject', { id: obj.id, checkpoint: cp, fields: { cord: val } }).catch(() => {});
        };
        cr.oninput = () => setCord(cr.value, false);
        cr.onchange = () => setCord(cr.value, true);
        cn.onchange = () => setCord(cn.value === '' ? 65 : cn.value, true);
        extra.append(cordRow);
      }
    } else if (obj.type === 'media' && obj.mediaKind === 'image') {
      const btn = document.createElement('button');
      btn.className = 'primary prop-cta';
      btn.innerHTML = icon('trees') + 'Đặt ảnh này làm cây treo quà LIVE';
      btn.onclick = () => runCmd('setCustomTreeFromObject', { id: obj.id });
      extra.append(btn);
    }
  }
}

let lastLayerClick = 0, lastLayerKey = null;

function openLayerMenu(key) {
  state.selected = key;
  renderProperties();
  renderLayerList();
  const isTree = key === 'tree';
  const obj = isTree ? null : selectedObject();
  const locked = isTree ? state.project.treeLocked === true : obj?.locked === true;
  const name = isTree ? treeName() : (obj?.name || 'Đối tượng');
  if (locked) {
    modal(name, '', {
      'Mở khóa': () => isTree
        ? runCmd('patchTree', { checkpoint: true, fields: { treeLocked: false } }).then(() => renderAll())
        : runCmd('patchObject', { id: obj.id, checkpoint: true, fields: { locked: false } }).then(() => renderAll()),
    });
    return;
  }
  const actions = {
    'Đổi tên': () => promptRenameLayer(),
    'Lên trên cùng': () => runCmd('moveLayer', { target: key, direction: 'front' }),
    'Xuống dưới cùng': () => runCmd('moveLayer', { target: key, direction: 'back' }),
  };
  if (!isTree && obj) {
    actions['Nhân bản'] = () => runCmd('duplicateObject', { id: obj.id });
    actions['Xóa lớp'] = () => runCmd('deleteObject', { id: obj.id });
  }
  modal(name, '', actions);
}

function promptRenameLayer() {
  const isTree = state.selected === 'tree';
  const obj = isTree ? null : selectedObject();
  if (!isTree && !obj) return;
  const locked = isTree ? state.project.treeLocked === true : obj.locked === true;
  if (locked) return;
  const current = isTree ? treeName() : (obj.name || '');
  modal('Đổi tên lớp', '', {
    'Áp dụng': val => {
      if (!val) return;
      if (isTree) {
        state.project.treeName = val;
        runCmd('patchTree', { checkpoint: true, fields: { treeName: val } }).then(() => renderAll());
      } else {
        obj.name = val;
        runCmd('patchObject', { id: obj.id, checkpoint: true, fields: { name: val } }).then(() => renderAll());
      }
    },
  }, current);
}

function renderLayerList() {
  const list = byId('list');
  list.replaceChildren();
  const ordered = layerOrderEntries(); // back -> front
  const topDown = [...ordered].reverse(); // front -> back

  for (const entry of topDown) {
    const isTree = entry.key === 'tree';
    const obj = entry.object;
    const hidden = isTree ? state.project.treeHidden === true : obj.hidden === true;
    const locked = isTree ? state.project.treeLocked === true : obj.locked === true;
    const name = isTree ? treeName() : (obj.name || 'Đối tượng');
    const thumbUrl = resolveAssetUrl(isTree ? treeSrc() : objectThumbSrc(obj));

    const row = document.createElement('div');
    row.className = 'layer' + (state.selected === entry.key ? ' chosen' : '');
    row.draggable = !locked;
    row.innerHTML =
      `<button class="eye-btn" title="${hidden ? 'Hiện lớp' : 'Ẩn lớp'}">${icon(hidden ? 'eye-off' : 'eye')}</button>` +
      `<img draggable="false" alt="">` +
      `<span title="${esc(name)}">${esc(name)}</span>` +
      (isTree && isTree3d() ? '<span class="badge-mini">3D</span>' : '') +
      (obj?.live ? '<span class="badge-mini">LIVE</span>' : '') +
      `<button class="lock-btn" title="${locked ? 'Mở khóa' : 'Khóa lớp'}">${icon(locked ? 'lock' : 'lock-open')}</button>` +
      `<button class="more-btn" title="Tùy chọn">${icon('ellipsis')}</button>`;
    const img = row.querySelector('img');
    if (thumbUrl) img.src = thumbUrl;
    else img.style.visibility = 'hidden';

    row.onclick = e => {
      const btn = e.target.closest('button');
      if (btn?.classList.contains('more-btn')) return openLayerMenu(entry.key);
      if (btn?.classList.contains('eye-btn')) {
        if (isTree) {
          state.project.treeHidden = !hidden;
          runCmd('patchTree', { checkpoint: true, fields: { treeHidden: !hidden } }).then(() => renderAll());
        } else {
          obj.hidden = !hidden;
          runCmd('patchObject', { id: obj.id, checkpoint: true, fields: { hidden: !hidden } }).then(() => renderAll());
        }
        return;
      }
      if (btn?.classList.contains('lock-btn')) {
        if (isTree) {
          state.project.treeLocked = !locked;
          runCmd('patchTree', { checkpoint: true, fields: { treeLocked: !locked } }).then(() => renderAll());
        } else {
          obj.locked = !locked;
          runCmd('patchObject', { id: obj.id, checkpoint: true, fields: { locked: !locked } }).then(() => renderAll());
        }
        return;
      }
      if (!btn && lastLayerKey === entry.key && Date.now() - lastLayerClick < 380) {
        lastLayerClick = 0;
        promptRenameLayer();
        return;
      }
      lastLayerKey = btn ? null : entry.key;
      lastLayerClick = Date.now();
      state.selected = entry.key;
      state.preview = false;
      state.hand = false;
      renderAll();
    };
    row.oncontextmenu = e => { e.preventDefault(); openLayerMenu(entry.key); };
    row.ondragstart = e => e.dataTransfer.setData('application/fgs-layer', entry.key);
    row.ondragover = e => { e.preventDefault(); row.classList.add('drag-over'); };
    row.ondragleave = () => row.classList.remove('drag-over');
    row.ondrop = e => {
      e.preventDefault();
      row.classList.remove('drag-over');
      const fromKey = e.dataTransfer.getData('application/fgs-layer');
      if (fromKey && fromKey !== entry.key) runCmd('reorderLayer', { from: fromKey, to: entry.key });
    };
    list.append(row);
  }

  const selIdx = ordered.findIndex(e => e.key === state.selected);
  const selObj = selectedObject();
  const isTree = state.selected === 'tree';
  const locked = isTree ? state.project.treeLocked === true : selObj?.locked === true;
  const addBtn = byId('add');
  if (addBtn) addBtn.innerHTML = icon('plus') + 'Thêm lớp';
  byId('copy').disabled = !selObj || locked;
  byId('del').disabled = !selObj || locked;
  byId('up').disabled = selIdx < 0 || selIdx >= ordered.length - 1;
  byId('down').disabled = selIdx <= 0;
}

// --- LIVE & OBS Workspaces ---
function workspaceSignature() {
  if (state.page === 'live') {
    return JSON.stringify({
      p: 'live', tab: state.liveTab, season: state.activeSeason,
      live: state.project.live, hangLen: (state.project.hangPoints || []).length,
      tiktok: state.tiktok,
    });
  }
  if (state.page === 'obs') {
    return JSON.stringify({ p: 'obs', obs: state.obs });
  }
  return '';
}

function renderWorkspaceIfChanged(force = false) {
  if (state.page === 'decor') return;
  const sig = workspaceSignature();
  if (!force && sig === lastWsSig) return;
  if (!force && byId('workspace').contains(document.activeElement) && document.activeElement.matches('input,select')) return;
  lastWsSig = sig;
  const ws = byId('workspace');
  if (state.page === 'live') renderLiveWorkspace(ws);
  else if (state.page === 'obs') renderObsWorkspace(ws);
}

function liveToggleHtml(key, label, checked) {
  return `<label class="switch"><span>${label}</span><input type="checkbox" data-live-bool="${key}"${checked ? ' checked' : ''}><span class="track"></span></label>`;
}

function liveNumHtml(key, label, val, min, max, suffix = '', disabled = false) {
  return `<div class="ws-row"><span>${label}</span><div class="ws-row-wrap"><input class="ws-input" type="number" data-live-num="${key}" value="${Math.round(num(val, 0))}" min="${min}" max="${max}"${disabled ? ' disabled' : ''}>${suffix ? `<span class="ws-muted">${suffix}</span>` : ''}</div></div>`;
}

function renderLiveWorkspace(ws) {
  const cfg = state.project.live || {};
  const tt = state.tiktok;
  const spec = activeSeasonSpec();
  const hangCount = (state.project.hangPoints || []).length;
  const badgeCls = tt.connected ? 'ok' : tt.connecting ? 'warn' : '';
  const badgeText = tt.connected
    ? `Đang LIVE · ${fmtNum(tt.viewerCount)} xem`
    : tt.connecting
    ? 'Đang kết nối…'
    : 'Chưa kết nối';
  const activeUser = draftTtUsername !== null ? draftTtUsername : (tt.username || '');
  const activeSignUrl = draftTtSignUrl !== null ? draftTtSignUrl : (tt.signUrl || 'https://api.eulerstream.com');
  const activeTargetIdc = draftTtTargetIdc !== null ? draftTtTargetIdc : (tt.ttTargetIdc || 'useast5');
  const engineVer = tt.connectorVersion || '2.6.0';
  const isBusy = tt.connected || tt.connecting;

  let body = '';
  if (state.liveTab === 'overview') {
    const latest = (cfg.history || [])[0];
    const recentChips = Array.isArray(tt.recentUsernames) && tt.recentUsernames.length
      ? `<div class="tt-chips"><span class="ws-muted">Gần đây:</span>${tt.recentUsernames.map(u => `<button type="button" class="tt-chip" data-tt-pick="${esc(u)}">@${esc(u)}</button>`).join('')}</div>`
      : '';
    body = `
      <div class="ws-card">
        <div class="ws-row">
          <h3>${icon('radio')} Kết nối TikTok LIVE trực tiếp (Realtime)</h3>
          ${tt.roomId ? `<span class="ws-muted">Room #${esc(tt.roomId)}</span>` : ''}
        </div>
        <div class="tt-connect-row">
          <div class="tt-input-wrap">
            <span class="tt-at">@</span>
            <input id="tt-username" type="text" placeholder="Nhập TikTok username (vd: kenh_live_cua_ban)" value="${esc(activeUser)}" ${tt.connected ? 'disabled' : ''}>
          </div>
          ${isBusy
            ? `<button id="tt-disconnect-btn" class="btn-danger">${icon('x')} Ngắt kết nối</button>`
            : `<button id="tt-connect-btn" class="primary">${icon('radio')} Kết nối LIVE</button>`}
        </div>
        ${recentChips}
        <div class="ws-muted"${tt.connected ? ' style="color:#89f3c2"' : ''}>${esc(tt.status || 'Nhập @username kênh đang phát TikTok LIVE để nhận quà & tim realtime.')}</div>
        ${tt.error ? `<div class="tt-err">${esc(tt.error)}</div>` : ''}
        <details>
          <summary>Cài đặt nâng cao (API Key · Session Cookie · bảo mật DPAPI)</summary>
          <div style="display:flex;flex-direction:column;gap:6px;margin-top:6px">
            <div class="ws-muted">Động cơ kết nối: <b>zerodytrash/TikTok-Live-Connector v${esc(engineVer)}</b> · Khóa: <b>${tt.hasApiKey ? 'Đã lưu API Key (DPAPI)' : 'Miễn phí công khai'}</b></div>
            <div class="ws-row-wrap">
              <input id="tt-apikey" class="tt-text-input" style="flex:1" type="password" placeholder="${tt.hasApiKey ? 'Nhập API Key mới để thay đổi…' : 'Nhập EulerStream API Key (tùy chọn)…'}" value="${esc(draftTtApiKey)}">
              ${tt.hasApiKey ? '<button id="tt-clear-key" type="button">Xóa Key</button>' : ''}
            </div>
            <input id="tt-signurl" class="tt-text-input" type="text" placeholder="https://api.eulerstream.com" value="${esc(activeSignUrl)}">
            <div class="ws-muted">Cookie phiên TikTok (tùy chọn · chỉ dùng cho phòng giới hạn): <b>${tt.hasSession ? 'Đã lưu sessionId (DPAPI)' : 'Chưa đặt'}</b></div>
            <div class="ws-row-wrap">
              <input id="tt-sessionid" class="tt-text-input" style="flex:1" type="password" placeholder="${tt.hasSession ? 'Nhập sessionId mới để thay đổi…' : 'TikTok sessionId (tùy chọn)…'}" value="${esc(draftTtSessionId)}">
              <input id="tt-idc" class="tt-text-input" style="width:110px" type="text" placeholder="useast5" title="tt-target-idc" value="${esc(activeTargetIdc)}">
              ${tt.hasSession ? '<button id="tt-clear-session" type="button">Xóa Cookie</button>' : ''}
            </div>
          </div>
        </details>
        <div class="ws-grid-2" style="margin-top:2px">
          ${liveToggleHtml('enabled', 'Nhận sự kiện LIVE', cfg.enabled !== false)}
          ${liveToggleHtml('auto', 'Tự treo quà lên cây', cfg.auto !== false)}
        </div>
      </div>
      <div class="ws-metrics">
        <div class="ws-card"><div class="ws-metric-lbl">${icon('sparkles')} Quà đã nhận</div><div class="ws-metric-val">${fmtNum(cfg.realCount)}</div></div>
        <div class="ws-card"><div class="ws-metric-lbl">${icon('grid')} Tổng xu</div><div class="ws-metric-val">${fmtNum(cfg.realCoins)}</div></div>
        <div class="ws-card"><div class="ws-metric-lbl">${icon('star')} Lượt tim</div><div class="ws-metric-val">${fmtNum(cfg.heartTotal)}</div></div>
      </div>
      <div class="ws-card">
        <h3>${icon('sparkles')} Kiểm thử quà &amp; hiệu ứng ngay</h3>
        <div class="ws-muted">Xem trước quà treo, combo và hiệu ứng mốc tim trực tiếp trên khung 9:16 và OBS (tách biệt với số liệu LIVE thật).</div>
        <div class="sim-grid">
          <button class="primary" id="sim-gift-1">${icon('sparkles')} Quà ×1</button>
          <button id="sim-gift-5">${icon('layers')} Combo ×5</button>
          <button id="sim-likes">${icon('star')} +1.000 tim</button>
        </div>
        <div class="ws-row-wrap">
          <button id="sim-heart-fx">${icon('wand-sparkles')} Thử hiệu ứng mốc tim</button>
          <span class="hist-pill test">THỬ</span>
          <span class="ws-muted">${fmtNum(cfg.testCount)} quà · ${fmtNum(cfg.testCoins)} xu · ${fmtNum(cfg.heartTestTotal)} tim</span>
          <button id="clear-test" style="margin-left:auto">${icon('trash-2')} Xóa dữ liệu thử</button>
        </div>
      </div>
      <div class="ws-card">
        <div class="ws-row">
          <h3>${icon('layers')} Sự kiện gần nhất</h3>
          <button id="go-history">Xem lịch sử</button>
        </div>
        ${latest ? historyRowHtml(latest) : '<div class="ws-muted">Chưa có quà được treo. Sự kiện mới sẽ xuất hiện tại đây.</div>'}
      </div>`;
  } else if (state.liveTab === 'config') {
    const mode = cfg.mode || 'group';
    const fxMode = cfg.heartEffectMode === 'cycle' ? 'cycle' : 'all';
    const selectedHeartFx = new Set(Array.isArray(cfg.heartEffects) ? cfg.heartEffects : ['snow', 'garland_sweep']);
    const heartFxHtml = heartFxList().map(fx => {
      const checked = selectedHeartFx.has(fx.id);
      return `<label class="fx-opt${checked ? ' on' : ''}">
        <input type="checkbox" data-heart-fx="${fx.id}"${checked ? ' checked' : ''}>
        <div class="fx-opt-body">
          <span class="fx-opt-title">${esc(fx.label)}</span>
          <span class="fx-opt-hint">${esc(fx.hint)}</span>
        </div>
      </label>`;
    }).join('');
    const maxHint = isTree3d()
      ? 'Đang dùng điểm bám 3D tự động dọc cành cây 3D (ẩn trên OBS). Đặt tối đa = 0 để không giới hạn.'
      : `Đang có ${hangCount} nốt bám trên ảnh (ẩn trên OBS). Đặt tối đa = 0 để không giới hạn.`;
    body = `
      <div class="ws-grid-2">
        <div class="ws-card">
          <h3>${icon('sparkles')} Treo quà tự động</h3>
          ${liveToggleHtml('enabled', 'Nhận sự kiện', cfg.enabled !== false)}
          ${liveToggleHtml('auto', 'Tự treo quà', cfg.auto !== false)}
          <div class="ws-muted">Cách gộp quà</div>
          <select class="ws-select" data-live-str="mode">
            <option value="group"${mode === 'group' ? ' selected' : ''}>Người tặng + loại quà</option>
            <option value="user"${mode === 'user' ? ' selected' : ''}>Theo người tặng</option>
            <option value="each"${mode === 'each' ? ' selected' : ''}>Mỗi lượt quà</option>
          </select>
          ${liveToggleHtml('names', 'Hiện tên người tặng', cfg.names !== false)}
          ${liveToggleHtml('avatars', 'Hiện avatar', cfg.avatars !== false)}
        </div>
        <div class="ws-card">
          <h3>${icon('grid')} Số lượng &amp; Điểm bám</h3>
          ${liveNumHtml('max', 'Tối đa quà LIVE (0 = ∞)', cfg.max, 0, 100)}
          ${liveNumHtml('userSlots', 'Quà / người', cfg.userSlots, 0, 5)}
          ${liveNumHtml('minCoins', 'Giá trị tối thiểu', cfg.minCoins, 0, 1000000, 'xu')}
          ${liveToggleHtml('showHangPoints', 'Hiện nốt bám trên xem trước', cfg.showHangPoints !== false)}
          <div class="ws-muted">${maxHint}</div>
          <button id="reset-hang-pts">${icon('refresh-cw')} ${isTree3d() ? 'Đặt lại điểm bám 3D' : 'Tự rải lại nốt bám'}</button>
        </div>
        <div class="ws-card ws-span-2">
          <div class="ws-row">
            <h3>${icon('star')} Mốc tim &amp; Hiệu ứng (PRO)</h3>
            <button id="test-heart-fx" class="primary">${icon('wand-sparkles')} Thử hiệu ứng mốc tim</button>
          </div>
          <div class="ws-grid-2">
            <div style="display:flex;flex-direction:column;gap:8px">
              ${liveNumHtml('heartMilestone', 'Mốc kích hoạt', cfg.heartMilestone, 1, 1000000, 'tim')}
              ${liveNumHtml('heartBurstDuration', 'Thời gian hiệu ứng', cfg.heartBurstDuration, 5, 30, 'giây')}
              <div class="ws-muted">Chế độ kích hoạt hiệu ứng</div>
              <select class="ws-select" data-live-str="heartEffectMode">
                <option value="all"${fxMode === 'all' ? ' selected' : ''}>Chạy tất cả hiệu ứng đã chọn cùng lúc</option>
                <option value="cycle"${fxMode === 'cycle' ? ' selected' : ''}>Xoay vòng từng hiệu ứng qua mỗi mốc</option>
              </select>
              <div class="ws-muted">Tự động chạy ngay khi đạt bội số mốc tim (không bắt buộc đặt Hũ sao) và đồng bộ trực tiếp sang OBS.</div>
            </div>
            <div class="fx-opt-list">${heartFxHtml}</div>
          </div>
        </div>
        <div class="ws-card">
          <h3>${icon('expand')} Kích thước quà</h3>
          ${liveNumHtml('globalScale', 'Kích thước chung', cfg.globalScale, 40, 200, '%')}
          ${liveNumHtml('maxGiftSize', 'Cỡ tối đa', cfg.maxGiftSize, 60, 300, 'px')}
          ${liveToggleHtml('tier', 'Tăng cỡ theo giá trị quà', cfg.tier !== false)}
        </div>
        <div class="ws-card">
          <h3>${icon('refresh-cw')} Thời gian &amp; Quà dưới sàn</h3>
          ${liveToggleHtml('decay', 'Thu nhỏ và hết hạn', cfg.decay === true)}
          ${liveNumHtml('ttl', 'Hiển thị trong', cfg.ttl, 5, 3600, 'giây', cfg.decay !== true)}
          ${liveToggleHtml('drop', 'Hạ xuống sàn sau 60 giây', cfg.drop === true)}
          ${liveNumHtml('dropScale', 'Cỡ quà dưới sàn', cfg.dropScale, 20, 100, '%', cfg.drop !== true)}
        </div>
        <div class="ws-card">
          <h3>${icon('magnet')} Dây treo &amp; Đung đưa</h3>
          ${liveNumHtml('cord', 'Độ dài dây', cfg.cord, 0, 200, '%')}
          ${liveToggleHtml('swing', 'Đung đưa quà trên cây', cfg.swing !== false)}
          ${liveNumHtml('swingSpeed', 'Tốc độ', cfg.swingSpeed, 0, 300, '%', cfg.swing === false)}
          ${liveNumHtml('swingIntensity', 'Biên độ', cfg.swingIntensity, 0, 200, '%', cfg.swing === false)}
        </div>
        <div class="ws-card">
          <h3>${icon('sparkles')} Hiệu ứng quà tặng (xu)</h3>
          ${liveToggleHtml('fx100', 'Bùng sao quà từ 100 xu', cfg.fx100 !== false)}
          ${liveToggleHtml('fx1000', 'Bùng sao quà trên 1.000 xu', cfg.fx1000 !== false)}
          <div class="ws-muted">Tự động bắn hiệu ứng sao lấp lánh 3,5 giây khi người xem tặng quà đạt ngưỡng xu.</div>
        </div>
      </div>`;
  } else {
    const rows = cfg.history || [];
    const totalRecv = Object.values(tt.counts || {}).reduce((a, b) => a + b, 0);
    body = `
      <div class="ws-card">
        <h3>${icon('layers')} Lịch sử treo quà (${rows.length})</h3>
        ${rows.length ? rows.map(historyRowHtml).join('') : '<div class="ws-muted">Chưa có sự kiện nào trong phiên này.</div>'}
      </div>
      <div class="ws-card">
        <h3>${icon('trash-2')} Dọn cảnh LIVE</h3>
        <div class="ws-muted">Xóa toàn bộ quà LIVE khỏi cây, vẫn giữ nguyên trang trí thủ công và tổng tim.</div>
        <div><button id="clear-all-live" class="btn-danger">${icon('trash-2')} Dọn quà LIVE</button></div>
      </div>
      <div class="ws-card">
        <details>
          <summary>Chẩn đoán dịch vụ TikTok LIVE · zerodytrash v${esc(engineVer)} (Xử lý: ${tt.accepted} · Bỏ trùng: ${tt.ignored} · Quá tải: ${tt.dropped})</summary>
          <div class="ws-muted" style="margin:6px 0">Kênh: @${esc(tt.username || '—')} · Room: ${esc(tt.roomId || '—')} · Sự kiện nhận: ${totalRecv}</div>
          <div class="lps-code">${esc(JSON.stringify({ connected: tt.connected, status: tt.status, counts: tt.counts, recent: (tt.recent || []).slice(0, 8) }, null, 2))}</div>
        </details>
      </div>`;
  }

  ws.innerHTML = `
    <div class="ws-head">
      <div class="ws-head-text">
        <h2>${icon('radio')} Sự kiện LIVE</h2>
        <span class="ws-sub">${esc(spec.labels.liveSubtitle)}</span>
      </div>
      <span class="ws-badge ${badgeCls}">${badgeText}</span>
    </div>
    <div class="ws-tabs">
      <button class="${state.liveTab === 'overview' ? 'active' : ''}" data-ltab="overview">${icon('grid')} Tổng quan</button>
      <button class="${state.liveTab === 'config' ? 'active' : ''}" data-ltab="config">${icon('sliders-horizontal')} Cấu hình</button>
      <button class="${state.liveTab === 'history' ? 'active' : ''}" data-ltab="history">${icon('layers')} Lịch sử</button>
    </div>
    <div class="ws-scroll">${body}</div>`;

  ws.querySelectorAll('[data-ltab]').forEach(btn => {
    btn.onclick = () => { state.liveTab = btn.dataset.ltab; renderWorkspaceIfChanged(true); };
  });

  const userInput = ws.querySelector('#tt-username');
  const keyInput = ws.querySelector('#tt-apikey');
  const signInput = ws.querySelector('#tt-signurl');
  const sessInput = ws.querySelector('#tt-sessionid');
  const idcInput = ws.querySelector('#tt-idc');
  if (userInput) {
    userInput.oninput = e => { draftTtUsername = e.target.value; };
    userInput.onkeydown = e => { if (e.key === 'Enter') ws.querySelector('#tt-connect-btn')?.click(); };
  }
  if (keyInput) keyInput.oninput = e => { draftTtApiKey = e.target.value; };
  if (signInput) signInput.oninput = e => { draftTtSignUrl = e.target.value; };
  if (sessInput) sessInput.oninput = e => { draftTtSessionId = e.target.value; };
  if (idcInput) idcInput.oninput = e => { draftTtTargetIdc = e.target.value; };
  const connBtn = ws.querySelector('#tt-connect-btn');
  if (connBtn) {
    connBtn.onclick = () => {
      const username = (userInput?.value ?? draftTtUsername ?? '').trim().replace(/^@+/, '');
      draftTtUsername = username;
      if (userInput) userInput.value = username;
      const apiKey = (keyInput?.value ?? draftTtApiKey ?? '').trim();
      const signUrl = (signInput?.value ?? draftTtSignUrl ?? '').trim();
      const sessionId = (sessInput?.value ?? draftTtSessionId ?? '').trim();
      const ttTargetIdc = (idcInput?.value ?? draftTtTargetIdc ?? '').trim();
      draftTtApiKey = '';
      draftTtSessionId = '';
      runCmd('tiktokConnect', {
        username,
        apiKey: apiKey || undefined,
        signUrl: signUrl || undefined,
        sessionId: sessionId || undefined,
        ttTargetIdc: ttTargetIdc || undefined,
      });
    };
  }
  const discBtn = ws.querySelector('#tt-disconnect-btn');
  if (discBtn) discBtn.onclick = () => runCmd('tiktokDisconnect');
  const clrKeyBtn = ws.querySelector('#tt-clear-key');
  if (clrKeyBtn) {
    clrKeyBtn.onclick = () => {
      draftTtApiKey = '';
      const username = (userInput?.value ?? tt.username ?? '').trim().replace(/^@+/, '');
      if (username) runCmd('tiktokConnect', { username, clearApiKey: true });
      else toast('Nhập @username rồi nhấn Kết nối để áp dụng xóa API Key.');
    };
  }
  const clrSessBtn = ws.querySelector('#tt-clear-session');
  if (clrSessBtn) {
    clrSessBtn.onclick = () => {
      draftTtSessionId = '';
      const username = (userInput?.value ?? tt.username ?? '').trim().replace(/^@+/, '');
      if (username) runCmd('tiktokConnect', { username, clearSession: true });
      else toast('Nhập @username rồi nhấn Kết nối để áp dụng xóa Cookie.');
    };
  }
  ws.querySelectorAll('[data-tt-pick]').forEach(btn => {
    btn.onclick = () => {
      draftTtUsername = btn.dataset.ttPick;
      if (userInput) userInput.value = draftTtUsername;
      if (!isBusy) runCmd('tiktokConnect', { username: draftTtUsername });
    };
  });

  ws.querySelectorAll('[data-live-bool]').forEach(inp => {
    inp.onchange = () => runCmd('patchLive', { fields: { [inp.dataset.liveBool]: inp.checked } });
  });
  ws.querySelectorAll('[data-live-num]').forEach(inp => {
    inp.onchange = () => {
      const val = clamp(Math.round(Number(inp.value) || 0), Number(inp.min), Number(inp.max));
      inp.value = val;
      runCmd('patchLive', { fields: { [inp.dataset.liveNum]: val } });
    };
  });
  ws.querySelectorAll('[data-live-str]').forEach(sel => {
    sel.onchange = () => runCmd('patchLive', { fields: { [sel.dataset.liveStr]: sel.value } });
  });
  ws.querySelectorAll('[data-heart-fx]').forEach(inp => {
    inp.onchange = () => {
      const chosen = [...ws.querySelectorAll('[data-heart-fx]:checked')].map(el => el.dataset.heartFx);
      runCmd('patchLive', { fields: { heartEffects: chosen } });
    };
  });
  const testHeartFx = ws.querySelector('#test-heart-fx') || ws.querySelector('#sim-heart-fx');
  if (testHeartFx) testHeartFx.onclick = () => runCmd('triggerHeartEffect');
  const sim1 = ws.querySelector('#sim-gift-1');
  if (sim1) sim1.onclick = () => runCmd('simulateGift', { qty: 1 });
  const sim5 = ws.querySelector('#sim-gift-5');
  if (sim5) sim5.onclick = () => runCmd('simulateGift', { qty: 5 });
  const simL = ws.querySelector('#sim-likes');
  if (simL) simL.onclick = () => runCmd('simulateLikes', { count: 1000 });
  const clrT = ws.querySelector('#clear-test');
  if (clrT) clrT.onclick = () => runCmd('clearLive', { testOnly: true });
  const clrAll = ws.querySelector('#clear-all-live');
  if (clrAll) clrAll.onclick = () => runCmd('clearLive', { testOnly: false });
  const goH = ws.querySelector('#go-history');
  if (goH) goH.onclick = () => { state.liveTab = 'history'; renderWorkspaceIfChanged(true); };
  const rstH = ws.querySelector('#reset-hang-pts');
  if (rstH) rstH.onclick = () => {
    if (isTree3d()) {
      if (tree3dRuntime.api) tree3dRuntime.api.resetAnchors();
      runCmd('resetHangPoints3d');
    } else {
      runCmd('resetHangPoints');
    }
  };
}

function historyRowHtml(row) {
  const isTest = row.test === true;
  return `<div class="hist-row">
    <span class="hist-pill ${isTest ? 'test' : 'live'}">${isTest ? 'THỬ' : 'LIVE'}</span>
    <div class="hist-info">
      <span class="hist-user">${esc(row.user || 'Người xem')}</span>
      <span class="hist-meta">${esc(row.gift || 'Quà tặng')} ×${fmtNum(row.qty)} · ${fmtNum(row.coins)} xu</span>
    </div>
  </div>`;
}

function renderObsWorkspace(ws) {
  const o = state.obs;
  const scenesHtml = o.connected
    ? (o.scenes.length
      ? o.scenes.map((sc, idx) => {
          const sel = o.selected && ((o.selected.uuid && sc.uuid === o.selected.uuid) || sc.name === o.selected.name);
          return `<button class="scene-btn ${sel ? 'active' : ''}" data-scene-idx="${idx}">${sel ? icon('check') : icon('layers')} ${esc(sc.name)}</button>`;
        }).join('')
      : '<div class="ws-muted">Bộ Scene hiện tại chưa có Scene nào.</div>')
    : `<div class="ws-muted">Trong OBS Studio: <b>Công cụ → Cài đặt máy chủ WebSocket → Bật máy chủ</b>.<br>App tự đọc cổng (mặc định 4455) &amp; mật khẩu từ cấu hình OBS trên máy này và tự kết nối lại mỗi 2 giây.</div>`;

  ws.innerHTML = `
    <div class="ws-head">
      <div class="ws-head-text">
        <h2>${icon('settings')} Kết nối OBS Studio</h2>
        <span class="ws-sub">Chọn Scene đích nhận lớp phủ trong suốt 720×1280 từ Festival Gift Studio.</span>
      </div>
      <span class="ws-badge ${o.connected ? 'ok' : ''}">${o.connected ? 'Đã kết nối' : 'Chờ OBS'}</span>
    </div>
    <div class="ws-scroll">
      <div class="ws-card">
        <div class="ws-row">
          <div><b>${esc(o.message)}</b></div>
          <button id="obs-refresh">${icon('refresh-cw')} Tải lại</button>
        </div>
        <div class="ws-muted">${o.selected ? `Scene đã lưu: <b style="color:#e0c9ff">${esc(o.selected.name)}</b>` : 'Chưa chọn Scene đích.'}</div>
        <div class="ws-muted" style="color:${o.sourceReady ? '#89f3c2' : '#bcb8d5'}">${esc(o.sourceStatus)}</div>
        <div class="ws-row-wrap" style="margin-top:4px">
          <button id="obs-publish" class="primary"${o.selectedAvailable && o.hasOutput ? '' : ' disabled'}>${icon('radio')} Đưa Source vào OBS / đặt lại khung</button>
          <button id="export-png">${icon('download')} Xuất PNG (1080×1920)</button>
        </div>
        <div class="ws-muted">Source nền trong suốt · tự đồng bộ trang trí &amp; quà LIVE · không làm đổi Scene đang phát.</div>
      </div>
      <div class="ws-card">
        <div class="ws-row">
          <h3>${icon('layers')} Danh sách Scene OBS</h3>
          ${o.connected ? `<span class="ws-muted">Bộ: ${esc(o.collection)} · Đang phát: ${esc(o.program)}</span>` : ''}
        </div>
        <div class="scene-list">${scenesHtml}</div>
      </div>
    </div>`;

  ws.querySelector('#obs-refresh').onclick = () => runCmd('obsRefresh');
  ws.querySelector('#obs-publish').onclick = () => runCmd('obsPublishSource');
  ws.querySelector('#export-png').onclick = () => exportTransparentPng();
  ws.querySelectorAll('[data-scene-idx]').forEach(btn => {
    btn.onclick = () => {
      const sc = o.scenes[Number(btn.dataset.sceneIdx)];
      if (sc) runCmd('obsSelect', sc);
    };
  });
}

// --- Transparent PNG Export (1080 × 1920, excludes #space backdrop & hang points) ---
async function loadExportImg(src) {
  if (!src) return null;
  const img = new Image();
  if (src.startsWith('https://')) img.crossOrigin = 'anonymous';
  img.src = resolveAssetUrl(src);
  try { await img.decode(); return img; } catch { return null; }
}

async function exportTransparentPng() {
  try {
    toast('Đang dựng ảnh PNG trong suốt 1080×1920…');
    const c = document.createElement('canvas');
    c.width = 1080; c.height = 1920;
    const ctx = c.getContext('2d');
    const sx = 1080 / 720; // 1.5
    const now = Date.now();

    const drawFitted = (img, x, y, w, h, rotDeg, opacity, filter) => {
      if (!img) return;
      const iw = img.naturalWidth || img.width;
      const ih = img.naturalHeight || img.height;
      if (!iw || !ih) return;
      const sc = Math.min(w / iw, h / ih);
      ctx.save();
      ctx.translate(x * sx, y * sx);
      ctx.rotate(rotDeg * Math.PI / 180);
      ctx.globalAlpha = clamp(opacity, 0, 1);
      if (filter && filter !== 'none') ctx.filter = filter;
      ctx.drawImage(img, -iw * sc * sx / 2, -ih * sc * sx / 2, iw * sc * sx, ih * sc * sx);
      ctx.restore();
    };

    for (const entry of layerOrderEntries()) {
      if (entry.key === 'tree') {
        if (state.project.treeHidden === true) continue;
        const tf = treeTransform();
        let img = null;
        if (isTree3d() && tree3dRuntime.api) {
          const prevShow = state.project.live?.showHangPoints !== false && !state.preview && !state.hand;
          tree3dRuntime.api.setShowAnchors(false);
          const dataUrl = tree3dRuntime.api.captureDataUrl();
          tree3dRuntime.api.setShowAnchors(prevShow);
          img = await loadExportImg(dataUrl);
        } else {
          img = await loadExportImg(treeSrc());
        }
        if (tf && img) {
          drawFitted(img, tf.cx, tf.cy, tf.w, tf.h, tf.rotDeg,
            clamp(num(state.project.treeOpacity, 100), 0, 100) / 100,
            buildFilter(state.project.treeFilter, sx));
        }
        continue;
      }
      const raw = entry.object;
      if (raw.hidden === true || (raw.type === 'heartjar' && raw.enabled === false)) continue;
      if (isLiveAttachedOn3dTree(raw, now)) continue;
      const vis = liveVisual(raw, now);
      if (!vis) continue;
      const [w, h] = objectDimensions(vis);
      const opacity = clamp(num(vis.opacity, 100), 0, 100) / 100;
      const filter = buildFilter(vis, sx);
      const mainImg = await loadExportImg(objectVisualSrc(vis));
      drawFitted(mainImg, num(vis.x, 360), num(vis.y, 680), w, h, num(vis.rot, 0), opacity, filter);
      if (vis.type === 'ball' && vis.src) {
        const innerImg = await loadExportImg(vis.src);
        drawFitted(innerImg, num(vis.x, 360), num(vis.y, 680), w * 0.64, h * 0.64, num(vis.rot, 0), opacity, filter);
      }
    }
    const dataUrl = c.toDataURL('image/png');
    await runCmd('savePng', { dataUrl, suggestedName: state.project.name || 'festival-scene' });
  } catch (err) {
    toast('Không thể xuất PNG: ' + (err?.message || 'kiểm tra tài nguyên'));
  }
}

// --- Master Render ---
function renderAll() {
  updateVaultGate();
  renderHeaderStatus();
  byId('preview').classList.toggle('active', state.preview);
  byId('hand').classList.toggle('active', state.hand);
  byId('pointer').classList.toggle('active', !state.hand && !state.preview);
  const showHang = state.project.live?.showHangPoints !== false;
  state.snap = showHang;
  byId('snap').classList.toggle('active', showHang);

  if (!state.ready) return;
  layoutBoard();
  renderSceneFrame(performance.now());
  renderHangPoints();
  if (state.page === 'decor') {
    renderLibrary();
    renderProperties();
    renderLayerList();
  } else {
    renderWorkspaceIfChanged(true);
  }
}

// --- Wire UI Controls ---
byId('update-btn').onclick = () => {
  showUpdateModal();
  if (state.update?.state === 'idle' || state.update?.state === 'upToDate' || state.update?.state === 'error') {
    runCmd('updateCheck');
  }
};
byId('tet-palette').onchange = e => {
  const val = e.target.value;
  state.tetPalette = (val === '1' || val === '2') ? val : '0';
  saveTetPalette(state.tetPalette);
  applySeasonTheme();
};
byId('project').onclick = () => {
  modal('Tên dự án', '', {
    'Áp dụng': val => { if (val) runCmd('renameProject', { name: val }); },
  }, state.project.name || 'Giáng sinh 2026');
};
byId('undo').onclick = () => runCmd('undo');
byId('redo').onclick = () => runCmd('redo');
byId('open').onclick = () => runCmd('openProject');
byId('save').onclick = () => runCmd('saveProject');
byId('full').onclick = () => fire('winFullscreen');
byId('win-min').onclick = () => fire('winMinimize');
byId('win-max').onclick = () => fire('winMaximize');
byId('win-close').onclick = () => fire('winClose');

// Frameless header drag & double-click maximize
const titlebar = byId('titlebar');
titlebar.addEventListener('pointerdown', e => {
  if (e.button !== 0) return;
  if (e.target.closest('button, select, input, label, option')) return;
  fire('winDrag');
});
titlebar.addEventListener('dblclick', e => {
  if (e.target.closest('button, select, input, label, option')) return;
  fire('winMaximize');
});
document.querySelectorAll('.win-resize').forEach(el => {
  el.addEventListener('pointerdown', e => {
    if (e.button !== 0) return;
    fire('winResize', { dir: el.dataset.dir });
  });
});

// Navigation tabs
function setPage(p) {
  if (state.page === p) return;
  state.page = p;
  lastWsSig = '';
  renderAll();
  requestAnimationFrame(() => layoutBoard());
}
byId('decor').onclick = () => setPage('decor');
byId('live').onclick = () => setPage('live');
byId('obs').onclick = () => setPage('obs');

// Library controls
byId('tree-subtabs').querySelectorAll('button[data-tsub]').forEach(btn => {
  btn.onclick = () => {
    state.treeSubTab = btn.dataset.tsub;
    state.assetPage = 0;
    renderLibrary();
  };
});
byId('query').oninput = e => { state.query = e.target.value; state.assetPage = 0; renderLibrary(); };
byId('favorites').onclick = () => { state.onlyFav = !state.onlyFav; state.assetPage = 0; renderLibrary(); };
byId('prev').onclick = () => { state.assetPage--; renderLibrary(); };
byId('next').onclick = () => { state.assetPage++; renderLibrary(); };
byId('upload').onclick = () => runCmd('importMedia');
byId('jar').onclick = () => runCmd('addObject', {
  object: { type: 'heartjar', name: 'Hũ sao', x: 510, y: 1030, size: 200, enabled: true },
});
byId('gift-sort').onchange = e => { state.giftSort = Number(e.target.value); state.assetPage = 0; renderLibrary(); };
byId('replace-gift').onchange = e => { state.replaceGift = e.target.checked; };
byId('refresh-vault').onclick = () => runCmd('vaultRefresh');

// Stage toolbar
function fitStage() { state.zoom = 1; state.pan = [0, 0]; layoutBoard(); }
function toggleFocus() { byId('app').classList.toggle('focus'); fitStage(); }
byId('preview').onclick = () => { state.preview = !state.preview; state.hand = false; renderAll(); };
byId('layers').onclick = () => {
  if (state.page !== 'decor') setPage('decor');
  state.preview = false; state.hand = false; renderAll();
  byId('list').animate([{ background: '#776aff60' }, { background: 'transparent' }], 500);
  byId('add').focus();
};
byId('snap').onclick = () => {
  const next = state.project.live?.showHangPoints === false;
  state.snap = next;
  runCmd('patchLive', { fields: { showHangPoints: next } });
};
byId('expand').onclick = toggleFocus;
byId('hand').onclick = () => { state.hand = true; renderAll(); };
byId('pointer').onclick = () => { state.hand = false; state.preview = false; renderAll(); };
byId('minus').onclick = () => { state.zoom = clamp(state.zoom - 0.1, 0.25, 4); layoutBoard(); };
byId('plus').onclick = () => { state.zoom = clamp(state.zoom + 0.1, 0.25, 4); layoutBoard(); };
byId('fit').onclick = fitStage;
byId('stage').addEventListener('wheel', e => e.preventDefault(), { passive: false });

// Inspector controls
byId('props').onclick = () => { state.inspectorTab = 'props'; renderProperties(); };
byId('fx').onclick = () => { state.inspectorTab = 'fx'; renderProperties(); };
byId('rename').onclick = promptRenameLayer;
byId('reset').onclick = () => {
  if (!state.selected) return;
  runCmd('resetTransform', { target: state.selected, mode: state.inspectorTab === 'fx' ? 'effects' : 'basic' });
};
byId('add').onclick = () => runCmd('importMedia');
byId('copy').onclick = () => { const o = selectedObject(); if (o) runCmd('duplicateObject', { id: o.id }); };
byId('up').onclick = () => { if (state.selected) runCmd('moveLayer', { target: state.selected, direction: 'up' }); };
byId('down').onclick = () => { if (state.selected) runCmd('moveLayer', { target: state.selected, direction: 'down' }); };
byId('del').onclick = () => { const o = selectedObject(); if (o && !o.locked) runCmd('deleteObject', { id: o.id }); };

// Keyboard shortcuts
window.addEventListener('keydown', e => {
  if (byId('modal').open || byId('update-modal')?.open || e.target.matches('input, select, textarea')) return;
  if (e.ctrlKey || e.metaKey) {
    const k = e.key.toLowerCase();
    if (k === 'z') { e.preventDefault(); runCmd(e.shiftKey ? 'redo' : 'undo'); return; }
    if (k === 'y') { e.preventDefault(); runCmd('redo'); return; }
    if (k === 's') { e.preventDefault(); runCmd('saveProject'); return; }
    if (k === 'o') { e.preventDefault(); runCmd('openProject'); return; }
    if (k === 'd') { e.preventDefault(); byId('copy').click(); return; }
  }
  if (e.key === 'Delete') { byId('del').click(); return; }
  if (e.key === 'F2') { promptRenameLayer(); return; }
  if (e.key === 'Escape') {
    if (byId('app').classList.contains('focus')) toggleFocus();
    state.hand = false; state.preview = false; renderAll();
    return;
  }
  if (e.key.startsWith('Arrow') && state.page === 'decor' && state.selected) {
    const step = e.shiftKey ? 10 : 1;
    const dx = e.key === 'ArrowLeft' ? -step : e.key === 'ArrowRight' ? step : 0;
    const dy = e.key === 'ArrowUp' ? -step : e.key === 'ArrowDown' ? step : 0;
    if (dx || dy) {
      e.preventDefault();
      if (state.selected === 'tree' && state.project.treeLocked !== true) {
        state.project.treeX = clamp(Math.round(num(state.project.treeX, 0) + dx), -360, 360);
        state.project.treeY = clamp(Math.round(num(state.project.treeY, 0) + dy), -640, 640);
        renderSceneFrame(performance.now()); renderHangPoints(); syncSliderValues();
        call('patchTree', { checkpoint: true, fields: { treeX: state.project.treeX, treeY: state.project.treeY } }).then(applyGeometryPatch).catch(() => {});
      } else {
        const obj = selectedObject();
        if (obj && !obj.locked) {
          obj.x = clamp(Math.round(num(obj.x, 360) + dx), 0, 720);
          obj.y = clamp(Math.round(num(obj.y, 680) + dy), 0, 1280);
          renderSceneFrame(performance.now()); syncSliderValues();
          call('patchObject', { id: obj.id, checkpoint: true, fields: { x: obj.x, y: obj.y } }).then(applyGeometryPatch).catch(() => {});
        }
      }
    }
  }
});

new ResizeObserver(() => layoutBoard()).observe(byId('stage'));

// Bootstrap from Rust backend
call('bootstrap').then(snap => {
  applySnapshot(snap);
}).catch(err => toast('Lỗi khởi tạo: ' + err.message));
