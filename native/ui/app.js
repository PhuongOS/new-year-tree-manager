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
// Network, asset and update errors may contain internal paths or implementation names.
function displayMessage(value, fallback = 'Không thể hoàn tất thao tác. Vui lòng thử lại.') {
  const message = String(value || '');
  if (/github|eteru|https?:\/\/|\.exe\b|\.js(on)?\b|\.fgspack|\.rs:\d|webgl|webview|websocket|zerodytrash|eulerstream|dpapi|sha-?256|ed25519|aes-256|api key|sessionid|cookie|node\.js|javascript|manifest|checksum|\.fgs3d|mô-đun|TypeError|ReferenceError|[A-Z]:\\/i.test(message)) return fallback;
  return message;
}

function releaseNote(line) {
  if (/5 Đào cổ thụ/i.test(line)) return 'Thêm 5 cây đào cổ thụ, 5 cây mai vàng và 8 màu Lân.';
  if (/6 con.*WebGL/i.test(line)) return 'Tối đa 6 Lân cùng biểu diễn với 35 động tác và câu đối tùy chỉnh.';
  if (/map điểm bám/i.test(line)) return 'Quà treo chuyển động theo cành cây. Bạn có thể thêm mẫu 3D riêng.';
  if (/\{sender\}/.test(line)) return 'Đặt luật cho sự kiện LIVE để Lân múa và hiện lời chúc trên OBS.';
  return displayMessage(line, '');
}

function toast(msg) {
  clearTimeout(toastTimer);
  const el = byId('toast');
  el.textContent = displayMessage(msg);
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
const UI_PREFS_KEY = 'fgs_ui_prefs_v1';
let favorites = new Set();
let savedUiPrefs = {};
try {
  const savedFav = JSON.parse(localStorage.getItem(FAVORITES_KEY) || '[]');
  if (Array.isArray(savedFav)) favorites = new Set(savedFav);
  const rawPrefs = JSON.parse(localStorage.getItem(UI_PREFS_KEY) || '{}');
  if (rawPrefs && typeof rawPrefs === 'object') savedUiPrefs = rawPrefs;
} catch {}
function saveFavorites() {
  try { localStorage.setItem(FAVORITES_KEY, JSON.stringify([...favorites])); } catch {}
}
function saveUiPrefs() {
  try {
    localStorage.setItem(UI_PREFS_KEY, JSON.stringify({
      hideSubPreview: !!state.hideSubPreview,
      treeSubTab: state.treeSubTab,
      tree3dFilter: state.tree3dFilter,
      giftSort: state.giftSort,
      replaceGift: !!state.replaceGift,
      liveTab: state.liveTab,
      configSubTab: state.configSubTab,
    }));
  } catch {}
}

const state = {
  ready: false,
  bootstrapped: false,
  rev: 0,
  version: '2.2.0',
  activeSeason: 'noel',
  season: null,
  vaultReady: false,
  license: { active: false, tier: 'pro', machineCode: '', keyMask: '', boundAt: '', apiConfigured: false, error: null },
  vaultSync: { phase: 'checking', activeSeason: null, assetVersion: '', percent: 0, downloaded: 0, total: 0, message: 'Đang kiểm tra cấu hình mùa…', source: 'github' },
  update: { state: 'idle', currentVersion: '2.3.2', latestVersion: null, mandatory: false, changelog: [], percent: 0, downloaded: 0, total: 0, message: '' },
  autosave: { enabled: true, saving: false, savedAt: 0 },
  catalog: { trees: [], trees3d: [], actors3d: [], stickers: [], banners: [], balls: [], gifts: [] },
  catalogStatus: '',
  scenarioPacks: [],
  project: { name: 'Giáng sinh 2026', seasonId: 'noel', tree: 0, treeScale: 100, treeX: 0, treeY: 0, objects: [], fx: [], live: {} },
  outputBase: '',
  undo: false,
  redo: false,
  mediaBusy: false,
  obs: { connected: false, message: 'OBS · đang tìm…', scenes: [], selected: null, selectedAvailable: false, program: '', collection: '', sourceStatus: '', sourceReady: false, hasOutput: false },
  tiktok: { connected: false, connecting: false, username: '', roomId: '', viewerCount: 0, status: 'Chưa kết nối', error: null, hasApiKey: false, hasSession: false, ttTargetIdc: 'useast5', signUrl: 'https://api.eulerstream.com', connectorVersion: '2.6.0', recentUsernames: [], counts: {}, recent: [], dropped: 0, accepted: 0, ignored: 0, last: '' },
  // UI-only state (restored from localStorage)
  page: 'decor',
  liveTab: ['overview', 'config', 'trees', 'lions', 'history'].includes(savedUiPrefs.liveTab) ? savedUiPrefs.liveTab : 'overview',
  configSubTab: ['hang', 'display', 'hearts'].includes(savedUiPrefs.configSubTab) ? savedUiPrefs.configSubTab : 'hang',
  palette: 'trees',
  treeSubTab: savedUiPrefs.treeSubTab === '3d' ? '3d' : 'basic',
  tree3dFilter: ['all', 'dao', 'mai', 'custom'].includes(savedUiPrefs.tree3dFilter) ? savedUiPrefs.tree3dFilter : 'all',
  assetPage: 0,
  onlyFav: false,
  query: '',
  giftSort: Number.isInteger(savedUiPrefs.giftSort) ? savedUiPrefs.giftSort : 0,
  replaceGift: savedUiPrefs.replaceGift !== undefined ? !!savedUiPrefs.replaceGift : true,
  selected: 'tree',
  inspectorTab: 'props',
  preview: false,
  hideSubPreview: !!savedUiPrefs.hideSubPreview,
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
let draftLicenseKey = '';
let licenseBusy = false;
let lastLicenseError = '';
let lastGateMode = '';
const ruleGiftSearch = Object.create(null);

function showLicenseModal() {
  const dlg = byId('license-modal');
  if (!dlg) return;
  renderLicenseModal();
  if (!dlg.open) dlg.showModal();
}

function renderLicenseModal() {
  const dlg = byId('license-modal');
  if (!dlg) return;
  const lic = state.license || {};
  const boundText = lic.boundAt ? new Date(lic.boundAt).toLocaleString('vi-VN') : '—';
  dlg.innerHTML = `
    <div class="update-head">
      <div class="update-head-icon">${icon('crown')}</div>
      <div style="flex:1;min-width:0">
        <h2 style="font-size:15px;margin:0">Bản quyền Festival Gift Studio</h2>
        <div class="ws-muted">${lic.active ? 'Đã kích hoạt gói Pro · Gắn cố định theo phần cứng máy này' : 'Chưa kích hoạt bản quyền'}</div>
      </div>
      <span class="ws-badge ${lic.active ? 'ok' : 'warn'}">${lic.active ? 'PRO ĐÃ KÍCH HOẠT' : 'CHƯA KÍCH HOẠT'}</span>
    </div>
    <div class="rule-box">
      <div class="rule-field">
        <span>Mã máy của thiết bị này (HWID)</span>
        <div class="lic-code-box">
          <span>${esc(lic.machineCode || 'Đang đọc…')}</span>
          <button type="button" id="lic-m-copy">${icon('copy')} Sao chép</button>
        </div>
      </div>
      ${lic.active ? `
        <div class="rule-grid-2">
          <div class="rule-field"><span>Key đang dùng</span><b style="color:#fff;font-family:Consolas,monospace;font-size:12.5px">${esc(lic.keyMask || 'FGS-PRO-****')}</b></div>
          <div class="rule-field"><span>Ngày kích hoạt</span><b style="color:#fff;font-size:12.5px">${esc(boundText)}</b></div>
        </div>
        <div class="ws-muted">Mỗi key chỉ kích hoạt cho 1 máy tính duy nhất. Bạn có thể cài lại hoặc kích hoạt lại bằng chính key này trên máy này không giới hạn.</div>
      ` : ''}
    </div>
    <div class="update-actions">
      ${lic.active ? `<button type="button" id="lic-m-deact" class="danger">${icon('lock')} Đổi key trên máy này</button>` : ''}
      <button type="button" id="lic-m-close" class="primary">Đóng</button>
    </div>`;
  dlg.querySelector('#lic-m-close').onclick = () => dlg.close();
  dlg.querySelector('#lic-m-copy').onclick = async () => {
    try {
      await navigator.clipboard.writeText(lic.machineCode || '');
      toast('Đã sao chép Mã máy.');
    } catch { toast('Không sao chép được Mã máy.'); }
  };
  const deact = dlg.querySelector('#lic-m-deact');
  if (deact) {
    deact.onclick = async () => {
      dlg.close();
      lastLicenseError = '';
      await runCmd('deactivateLicenseLocal');
    };
  }
}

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
  const notes = Array.isArray(u.changelog) ? u.changelog.map(releaseNote).filter(Boolean) : [];
  const changelogHtml = notes.length
    ? `<ul class="update-changelog">${notes.map(line => `<li>${esc(line)}</li>`).join('')}</ul>`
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
        <h2 style="font-size:15px;margin:0">Cập nhật tự động</h2>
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
    <p style="font-size:12px">${esc(displayMessage(u.message, 'Không thể cập nhật. Hãy kiểm tra kết nối và thử lại.') || 'Kiểm tra phiên bản mới.')}</p>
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
  document.body.dataset.season = season;
  document.title = isTet ? 'Festival Gift Studio · Tết' : 'Festival Gift Studio';
  if (season !== lastWinThemeSig) {
    lastWinThemeSig = season;
    fire('winTheme', { season, palette: '0' });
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
  if (obj.type === 'lion3d') {
    const actors = state.catalog?.actors3d || [];
    const byIdMatch = obj.actorId ? actors.find(a => a.id === obj.actorId) : null;
    const byPal = actors.find(a => a.defaults?.palette === num(obj.palette, 0));
    return byIdMatch?.src || byPal?.src || actors[0]?.src || '';
  }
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

function visibleLions() {
  return (state.project?.objects || []).filter(o => o.type === 'lion3d' && o.hidden !== true);
}

function needsStudio3dStage() {
  return state.ready && ((isTree3d() && state.project.treeHidden !== true) || visibleLions().length > 0);
}

function is3dLayerEntry(entry) {
  if (entry.key === 'tree') return isTree3d() && state.project.treeHidden !== true;
  return entry.object?.type === 'lion3d' && entry.object?.hidden !== true;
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

// --- Unified Single-WebGL2 3D Stage Loader & Runtime (Eteru V2 Trees + Multi-Lion + User .fgs3d) ---
let stage3dRuntimePromise = null;
const module3dPromises = new Map();
let studioStage3d = null;
let projectedAnchors3d = [];
const stage3dPassPool = [];

const LION_CLIP_LABELS_FALLBACK = [
  [25, 'Đại náo ngày Tết · 36 giây'], [31, 'Chúc Tết · 11 giây'], [13, 'Bài múa cũ · 24 giây'],
  [14, 'Quét đầu trái → phải'], [32, 'Quét đầu phải → trái'], [15, 'Gật kép'],
  [16, 'Hạ thấp, bật cao'], [17, 'Lướt nhanh sang trái'], [28, 'Lướt nhanh sang phải'],
  [18, 'Lao chéo trái'], [29, 'Lao chéo phải'], [19, 'Quay trái 180°'], [30, 'Quay phải 180°'],
  [20, 'Nhảy sang trái'], [33, 'Nhảy sang phải'], [21, 'Múa ba nhịp'],
  [22, 'Đứng hai chân'], [23, 'Mở câu đối'], [24, 'Thu câu đối'], [34, 'Lùi chéo'],
  [1, 'Chờ và chớp mắt'], [2, 'Cúi chào'], [3, 'Lắc đầu'], [4, 'Nhún múa'],
  [5, 'Tiến lên'], [6, 'Lùi lại'], [7, 'Bước trái'], [26, 'Bước phải'],
  [8, 'Quay trái 90°'], [27, 'Quay phải 90°'], [9, 'Bật thấp'], [10, 'Nhảy kép'],
  [11, 'Dò xét'], [12, 'Múa kết'], [0, 'Đứng yên'],
];

const LION_PALETTES_FALLBACK = [
  { index: 0, name: 'Đỏ son', primary: '#d11224', metal: '#ffbc32', middle: '#72061a', fur: '#fff2db' },
  { index: 1, name: 'Hoàng kim', primary: '#ffbc12', metal: '#ffe496', middle: '#e77305', fur: '#fff6dc' },
  { index: 2, name: 'Ngọc bích', primary: '#00a980', metal: '#ffd05f', middle: '#006761', fur: '#effff4' },
  { index: 3, name: 'Bạch ngọc', primary: '#fffaf0', metal: '#fbb540', middle: '#abc5e3', fur: '#eff6ff' },
  { index: 4, name: 'Hồng đào', primary: '#fe73a4', metal: '#ffce82', middle: '#ce2664', fur: '#fff2ed' },
  { index: 5, name: 'Lam bảo', primary: '#205cd4', metal: '#e2f3ff', middle: '#142f91', fur: '#ebf5ff' },
  { index: 6, name: 'Tím lan', primary: '#9045c9', metal: '#ffcd67', middle: '#571d95', fur: '#fff0fb' },
  { index: 7, name: 'Huyền kim', primary: '#272635', metal: '#ffbd42', middle: '#7e1217', fur: '#ffefd1' },
];

const LION_GREETINGS_FALLBACK = [
  'CHÚC MỪNG NĂM MỚI', 'AN KHANG THỊNH VƯỢNG', 'VẠN SỰ NHƯ Ý', 'TẤN TÀI TẤN LỘC', 'XUÂN SANG TÀI LỘC ĐẾN',
];

function getLionClipsList() {
  const mod = window.__FGS_3D_V2__?.modules?.['lan-eteru-v4'];
  if (mod && typeof mod.getClips === 'function') return mod.getClips();
  return LION_CLIP_LABELS_FALLBACK.map(([id, label]) => ({ id, label }));
}

function getLionPalettesList() {
  const mod = window.__FGS_3D_V2__?.modules?.['lan-eteru-v4'];
  if (mod && typeof mod.getPalettes === 'function') return mod.getPalettes();
  return LION_PALETTES_FALLBACK;
}

function getLionGreetingsList() {
  const mod = window.__FGS_3D_V2__?.modules?.['lan-eteru-v4'];
  if (mod && typeof mod.getGreetings === 'function') return mod.getGreetings();
  return LION_GREETINGS_FALLBACK;
}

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

function ensureStage3dRuntime() {
  if (window.THREE && window.FGS3DStage) return Promise.resolve();
  if (!stage3dRuntimePromise) {
    stage3dRuntimePromise = loadExternalScript('3d/three.min.js')
      .then(() => {
        if (!window.THREE) throw new Error('Không thể mở sân khấu 3D');
        return loadExternalScript('3d/stage.js');
      })
      .then(() => {
        if (!window.FGS3DStage) throw new Error('Không thể mở sân khấu 3D');
      })
      .catch(err => {
        stage3dRuntimePromise = null;
        throw err;
      });
  }
  return stage3dRuntimePromise;
}

function ensure3dModule(modId) {
  if (!modId) return Promise.resolve(null);
  const loaded = window.__FGS_3D_V2__?.modules?.[modId];
  if (loaded) return Promise.resolve(loaded);
  if (!module3dPromises.has(modId)) {
    const url = '3d/module/' + encodeURIComponent(modId) + '.js';
    const p = ensureStage3dRuntime()
      .then(() => loadExternalScript(url))
      .then(() => {
        const mod = window.__FGS_3D_V2__?.modules?.[modId];
        if (!mod) throw new Error('Không thể mở mẫu 3D');
        return mod;
      })
      .catch(err => {
        module3dPromises.delete(modId);
        throw err;
      });
    module3dPromises.set(modId, p);
  }
  return module3dPromises.get(modId);
}

function disposeStudio3dStage() {
  if (studioStage3d) {
    try { studioStage3d.dispose(); } catch {}
    studioStage3d = null;
  }
  projectedAnchors3d = [];
  for (const c of stage3dPassPool) c.remove();
  stage3dPassPool.length = 0;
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
    { id: 'festive_spin', label: 'Xoay lung linh & gió nhẹ', hint: 'Tăng nhịp lắc 3D & sóng gió đung đưa quà' },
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

function syncStudio3dStage(now = Date.now()) {
  if (!needsStudio3dStage()) {
    disposeStudio3dStage();
    return false;
  }
  const treeItem = isTree3d() && state.project.treeHidden !== true ? activeTree3dItem() : null;
  const lions = visibleLions();
  const needed = new Set();
  if (treeItem) needed.add(treeItem.moduleId || treeItem.id);
  for (const l of lions) needed.add(l.moduleId || 'lan-eteru-v4');

  if (!window.THREE || !window.FGS3DStage) {
    ensureStage3dRuntime()
      .then(() => Promise.all([...needed].map(m => ensure3dModule(m))))
      .then(() => { renderSceneFrame(performance.now()); renderHangPoints(); renderProperties(); })
      .catch(err => toast(err?.message || 'Không thể mở sân khấu 3D'));
    return false;
  }

  let missing = false;
  for (const m of needed) {
    if (!window.__FGS_3D_V2__?.modules?.[m]) {
      missing = true;
      ensure3dModule(m)
        .then(() => { renderSceneFrame(performance.now()); renderHangPoints(); renderProperties(); })
        .catch(err => toast(err?.message || 'Không tải được mẫu 3D'));
    }
  }

  if (!studioStage3d) {
    studioStage3d = window.FGS3DStage.createStage(window.THREE, { maxDpr: 1.5 });
  }

  if (treeItem && window.__FGS_3D_V2__?.modules?.[treeItem.moduleId || treeItem.id]) {
    const live = state.project.live || {};
    studioStage3d.syncTree({
      key: `${state.activeSeason || 'tet'}/${treeItem.id}`,
      moduleId: treeItem.moduleId || treeItem.id,
      defaults: treeItem.defaults || {},
      options: state.project.tree3dOptions || {},
      transform: {
        treeX: num(state.project.treeX, 0),
        treeY: num(state.project.treeY, 0),
        treeScale: num(state.project.treeScale, 100),
        treeRot: num(state.project.treeRot, 0),
      },
      customOffsets: state.project.hangPoints3d || {},
      milestone: {
        effects: activeHeartEffects(now),
        startedAt: num(live.heartStormFrom, 0),
        untilAt: num(live.heartStormUntil, 0),
        seq: num(live.heartStormSeq, 0),
      },
      sceneFx: live.scene3dRuntime || {},
      hidden: false,
    });
  } else {
    studioStage3d.syncTree(null);
  }
  studioStage3d.syncLions(lions, state.project.live?.lionRuntime || {}, now);
  return !missing;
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

function activeTreeBox() {
  if (isTree3d() && studioStage3d) {
    const b = studioStage3d.getTreeScreenBox?.();
    if (b) return b;
  }
  return treeTransform();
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

function hanging(rest, result, time, reference, swing = true, hookOverride = null) {
  const size = num(result.size, 94);
  const length = reference * (0.48 + clamp(num(rest.cord, 65), 0, 200) / 100);
  const base = num(rest.rot, 0) * Math.PI / 180;
  const born = num(rest.born, 0);
  const updated = Math.max(born, num(rest.updated, born));
  const id = num(rest.id, 0);
  const speed = clamp(num(rest.speed, 100), 0, 300) / 100;
  const intensity = clamp(num(rest.intensity, 100), 0, 200) / 100;
  const age = Math.max(0, time - born) / 1000;
  const phase = age * speed * 1.65 + id * 1.73;
  const kickAge = Math.max(0, time - updated) / 1000;
  let cordAngle = 0, ornamentLag = 0, cordVel = 0, springY = 0;
  if (swing) {
    const sway = Math.sin(phase) * 0.22 * intensity;
    const breeze = Math.sin(phase * 0.47 + id * 0.91) * 0.075 * intensity
      + Math.sin(phase * 1.63 + id * 2.1) * 0.025 * intensity;
    let impulse = 0, impVel = 0, impLag = 0;
    if (updated > 0 && kickAge < 4.0) {
      const d = Math.exp(-kickAge * 1.15);
      impulse = d * Math.sin(kickAge * 5.8) * 0.30 * intensity;
      impVel = d * Math.cos(kickAge * 5.8) * 0.34 * intensity;
      impLag = d * Math.sin(kickAge * 5.8 - 0.6) * 0.14 * intensity;
      if (kickAge < 1.2) springY = Math.exp(-kickAge * 3.8) * Math.sin(kickAge * 11.5) * size * 0.11;
    }
    cordAngle = clamp(sway + breeze + impulse, -0.62, 0.62);
    ornamentLag = clamp((Math.sin(phase - 0.55) - Math.sin(phase)) * 0.13 * intensity + impLag, -0.24, 0.24);
    cordVel = Math.cos(phase) * 0.22 * intensity + impVel;
  }
  const cordRot = base + cordAngle;
  const ornRot = cordRot + ornamentLag;
  const effLen = Math.max(size * 0.36, length + springY);
  const hookX = hookOverride ? hookOverride.x : num(rest.x, 360) + Math.sin(base) * length;
  const hookY = hookOverride ? hookOverride.y : num(rest.y, 680) - Math.cos(base) * length;
  const x = hookX - Math.sin(cordRot) * effLen;
  const y = hookY + Math.cos(cordRot) * effLen;
  const endX = x + Math.sin(ornRot) * size * 0.42;
  const endY = y - Math.cos(ornRot) * size * 0.42;
  const dx = endX - hookX, dy = endY - hookY;
  const dist = Math.max(1, Math.hypot(dx, dy));
  const nx = -dy / dist, ny = dx / dist;
  const flex = clamp(-cordVel * dist * 0.34, -26, 26);
  const sag = Math.sin(cordAngle) * dist * 0.10;
  const sparkle = born > 0 && age >= 0.35 && age < 1.15 ? Math.sin(((age - 0.35) / 0.8) * Math.PI) : 0;
  Object.assign(result, {
    x, y, rot: ornRot * 180 / Math.PI,
    _hanger: {
      x: hookX, y: hookY,
      cp1x: hookX + dx * 0.34 + nx * (flex * 0.85 + sag),
      cp1y: hookY + dy * 0.34 + ny * (flex * 0.85 + sag),
      cp2x: hookX + dx * 0.72 + nx * (flex * 0.42) + Math.sin(ornRot) * dist * 0.10,
      cp2y: hookY + dy * 0.72 + ny * (flex * 0.42) - Math.cos(ornRot) * dist * 0.10,
      endX, endY,
      width: clamp(size * 0.028, 1.6, 4.2),
      radius: clamp(size * 0.044, 2.8, 6.0),
      sparkle,
    },
  });
  return result;
}

function liveVisual(o, time, fallback3dIdx = 0) {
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
  const attached = o.treeAttached !== false && ((o.treeAnchor && typeof o.treeAnchor === 'object') || isTree3d());
  if (!drop && attached && (state.project.treeHidden === true || o.attachmentUnavailable === true)) return null;
  const inherited = !drop && attached ? clamp(num(state.project.treeOpacity, 100), 0, 100) / 100 : 1;
  const global = clamp(num(cfg.globalScale, 100), 20, 300) / 100;
  const maxSize = clamp(num(cfg.maxGiftSize, 260), 40, 500);
  const decayScale = cfg.decay === true && expiry > 0 ? 0.48 + 0.52 * clamp(left, 0, 1) : 1;
  const targetSize = num(o.size, 94) * decayScale;
  let grownSize = targetSize;
  if (o.liveGrowAt > 0 && time >= o.liveGrowAt && time - o.liveGrowAt < 560) {
    const p = clamp((time - o.liveGrowAt) / 560, 0, 1);
    const ease = 1 - Math.pow(1 - p, 3);
    const pop = 1 + Math.sin(p * Math.PI) * 0.18;
    const from = num(o.liveGrowFrom, num(o.size, 94)) * decayScale;
    grownSize = (from + (targetSize - from) * ease) * pop;
  }
  const effSize = o.manualSize === true ? clamp(grownSize, 16, 600) : Math.min(grownSize * global, maxSize);
  const result = { ...o, size: effSize };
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
    const sfx = cfg.scene3dRuntime || {};
    const windBoost = num(sfx.windUntil, 0) > time ? 55 : 0;
    const spinBoost = activeHeartEffects(time).includes('festive_spin') || num(sfx.spinUntil, 0) > time;
    let hookOverride = null;
    if (isTree3d() && projectedAnchors3d.length > 0) {
      const slot = Number.isInteger(o.hangIndex) ? o.hangIndex % projectedAnchors3d.length : fallback3dIdx % projectedAnchors3d.length;
      hookOverride = projectedAnchors3d[slot];
    }
    const rest = {
      ...o,
      cord: num(cfg.cord, 65),
      speed: num(cfg.swingSpeed, 100) + (spinBoost ? 45 : 0) + windBoost,
      intensity: num(cfg.swingIntensity, 100) + (spinBoost ? 40 : 0) + windBoost,
      rot: hookOverride ? 0 : num(o.rot, 0),
    };
    const refSize = o.manualSize === true ? clamp(num(o.size, 94), 16, 600) : Math.min(num(o.size, 94) * global, maxSize);
    hanging(rest, result, time, refSize, cfg.swing !== false, hookOverride);
    const born = num(o.born, 0);
    if (o.liveFlyIn === true && born > 0 && time >= born && time - born < 720) {
      const p = clamp((time - born) / 720, 0, 1);
      const u = 1 - p;
      const c1 = 1.70158, c3 = c1 + 1;
      const overshoot = 1 + c3 * Math.pow(p - 1, 3) + c1 * Math.pow(p - 1, 2);
      const tx = result.x, ty = result.y;
      const sx = 360 + ((num(o.id, 1) % 2 ? 1 : -1) * 110), sy = 1330;
      const ctrlX = (sx + tx) * 0.5 + (tx >= 360 ? -85 : 85);
      const ctrlY = Math.min(ty - 70, 740);
      result.x = u * u * sx + 2 * u * p * ctrlX + p * p * tx;
      result.y = u * u * sy + 2 * u * p * ctrlY + p * p * ty;
      result.rot += (1 - p) * (1 - p) * (tx >= 360 ? -24 : 24);
      result.size *= clamp(0.28 + 0.72 * overshoot, 0.25, 1.16);
      if (p < 0.42) {
        delete result._hanger;
      } else if (result._hanger) {
        const cp = clamp((p - 0.42) / 0.58, 0, 1);
        const hk = result._hanger;
        hk.endX = hk.x + (result.x - hk.x) * cp;
        hk.endY = hk.y + (result.y - result.size * 0.42 - hk.y) * cp;
        hk.cp1x = hk.x + (hk.endX - hk.x) * 0.35;
        hk.cp1y = hk.y + (hk.endY - hk.y) * 0.42;
        hk.cp2x = hk.x + (hk.endX - hk.x) * 0.72;
        hk.cp2y = hk.y + (hk.endY - hk.y) * 0.76;
      }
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
  if (typeof snap.vaultReady === 'boolean') state.vaultReady = snap.vaultReady;
  if (snap.license) {
    state.license = snap.license;
    if (snap.license.active) lastLicenseError = '';
    if (byId('license-modal')?.open) renderLicenseModal();
  }
  if (snap.activeSeason) state.activeSeason = snap.activeSeason;
  if (snap.season) state.season = snap.season;
  if (snap.vaultSync) state.vaultSync = snap.vaultSync;
  if (snap.autosave) state.autosave = snap.autosave;
  if (snap.update) {
    const prevUpdState = state.update?.state;
    state.update = snap.update;
    if (byId('update-modal')?.open) renderUpdateModal();
    else if (snap.update.mandatory && snap.update.state === 'available' && prevUpdState !== 'available') {
      showUpdateModal();
    }
  }
  if (snap.catalog) {
    state.catalog = snap.catalog;
    if (giftPickerRefreshHook) giftPickerRefreshHook();
  }
  if (Array.isArray(snap.scenarioPacks)) state.scenarioPacks = snap.scenarioPacks;
  if (typeof snap.catalogStatus === 'string') state.catalogStatus = displayMessage(snap.catalogStatus, 'Chưa đồng bộ được danh sách quà.');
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
      disposeStudio3dStage();
      module3dPromises.clear();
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
    disposeStudio3dStage();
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
  main.classList.toggle('hide-preview', !isDecor && state.hideSubPreview);
  lib.hidden = !isDecor;
  insp.hidden = !isDecor;
  ws.hidden = isDecor;
}

function renderVaultGate() {
  const gate = byId('vault-gate');
  const lic = state.license || {};
  const v = state.vaultSync || {};

  // 1. Hardware-bound License Gate (blocks Studio + AssetVault + OBS until valid key activated)
  if (!lic.active) {
    const errText = lastLicenseError || lic.error || '';
    const vaultHint = state.vaultReady
      ? 'Kho tài nguyên đã sẵn sàng — chỉ cần nhập Key để mở khóa ngay.'
      : (v.phase === 'downloading'
        ? `Đang tải sẵn tài nguyên nền (${clamp(num(v.percent, 0), 0, 100)}%)…`
        : 'Tài nguyên sẽ tự động mở khóa ngay sau khi kích hoạt.');

    // Avoid destroying the input element while the user is typing if we're already on the license screen
    if (lastGateMode === 'license' && gate.querySelector('#lic-key-input')) {
      const mEl = gate.querySelector('#lic-mcode-val');
      if (mEl) mEl.textContent = lic.machineCode || 'Đang đọc…';
      const errEl = gate.querySelector('#lic-err-box');
      if (errEl) {
        errEl.textContent = errText;
        errEl.hidden = !errText;
      }
      const hintEl = gate.querySelector('#lic-vault-hint');
      if (hintEl) hintEl.textContent = vaultHint;
      const btn = gate.querySelector('#lic-activate-btn');
      if (btn) {
        btn.disabled = licenseBusy;
        btn.innerHTML = licenseBusy ? `${icon('refresh-cw')} Đang xác thực với máy chủ…` : `${icon('crown')} Kích hoạt bản quyền Pro`;
      }
      return;
    }

    lastGateMode = 'license';
    gate.innerHTML = `
      <div class="ws-card gate-box">
        <div class="ws-head">
          <h2>${icon('crown')} Festival Gift Studio · Kích hoạt bản quyền Pro</h2>
          <span class="ws-badge warn">Chưa kích hoạt</span>
        </div>
        <p class="ws-muted" style="font-size:12.5px;color:var(--text-2)">
          Nhập mã Key bản quyền của bạn để kích hoạt. Hệ thống sẽ tự động gắn key với phần cứng máy tính này (mỗi key chỉ dùng cho 1 máy, có thể kích hoạt lại nhiều lần trên chính máy này).
        </p>
        <div class="rule-field">
          <span>Mã máy của bạn (tự động nhận diện)</span>
          <div class="lic-code-box">
            <span id="lic-mcode-val">${esc(lic.machineCode || 'Đang đọc…')}</span>
            <button type="button" id="lic-copy-btn">${icon('copy')} Sao chép</button>
          </div>
        </div>
        <div class="rule-field">
          <span>Nhập Key bản quyền</span>
          <input id="lic-key-input" class="lic-key-input" type="text" placeholder="FGS-PRO-XXXX-XXXX-XXXX-XXXX" value="${esc(draftLicenseKey)}" autocomplete="off" spellcheck="false">
        </div>
        <div id="lic-err-box" class="ws-error" ${errText ? '' : 'hidden'}>${esc(errText)}</div>
        <div class="ws-row-wrap" style="justify-content:space-between">
          <button type="button" id="lic-activate-btn" class="primary" style="flex:1;height:38px" ${licenseBusy ? 'disabled' : ''}>
            ${licenseBusy ? `${icon('refresh-cw')} Đang xác thực với máy chủ…` : `${icon('crown')} Kích hoạt bản quyền Pro`}
          </button>
        </div>
        <div id="lic-vault-hint" class="ws-muted">${esc(vaultHint)}</div>
      </div>`;

    const inp = gate.querySelector('#lic-key-input');
    const actBtn = gate.querySelector('#lic-activate-btn');
    const copyBtn = gate.querySelector('#lic-copy-btn');
    const doActivate = async () => {
      if (licenseBusy) return;
      const key = (inp.value || '').trim();
      draftLicenseKey = key;
      if (!key) {
        lastLicenseError = 'Vui lòng nhập mã Key bản quyền.';
        renderVaultGate();
        inp.focus();
        return;
      }
      licenseBusy = true;
      lastLicenseError = '';
      renderVaultGate();
      try {
        const res = await call('activateLicense', { key });
        licenseBusy = false;
        draftLicenseKey = '';
        lastGateMode = '';
        applySnapshot(res);
      } catch (err) {
        licenseBusy = false;
        lastLicenseError = err?.message || String(err);
        renderVaultGate();
        inp.focus();
      }
    };
    inp.oninput = e => { draftLicenseKey = e.target.value; };
    inp.onkeydown = e => { if (e.key === 'Enter') doActivate(); };
    actBtn.onclick = doActivate;
    copyBtn.onclick = async () => {
      try {
        await navigator.clipboard.writeText(state.license?.machineCode || '');
        toast('Đã sao chép Mã máy.');
      } catch { toast('Không sao chép được Mã máy.'); }
    };
    requestAnimationFrame(() => inp.focus());
    return;
  }

  // 2. License is active — show encrypted AssetVault sync progress until ready
  lastGateMode = 'vault';
  const isError = v.phase === 'error';
  const isMaint = v.phase === 'maintenance';
  const pct = clamp(num(v.percent, 0), 0, 100);
  const badgeText = isMaint ? 'Tạm ngưng' : isError ? 'Lỗi kết nối' : v.phase === 'downloading' ? `Đang tải ${pct}%` : v.phase === 'verifying' ? 'Đang xác thực' : 'Đang đồng bộ';
  const progressHtml = !isError && !isMaint
    ? `<div class="progress-bar"><div class="progress-fill" style="width:${v.phase === 'checking' ? 18 : pct}%"></div></div>`
    : '';
  gate.innerHTML = `
    <div class="ws-card gate-box">
      <div class="ws-head">
        <h2>${icon(isError || isMaint ? 'shield-alert' : 'download')} Festival Gift Studio · Thư viện trang trí</h2>
        <span class="ws-badge ${isError ? 'warn' : ''}">${esc(badgeText)}</span>
      </div>
      <p class="ws-muted" style="font-size:12.5px;color:var(--text)">${esc(displayMessage(v.message, 'Không thể tải tài nguyên. Vui lòng thử kết nối lại.') || 'Đang đồng bộ tài nguyên chủ đề…')}</p>
      ${progressHtml}
      <div class="ws-muted">Bản quyền Pro đã kích hoạt (${esc(lic.keyMask || 'PRO')}) · Đang nạp tài nguyên chủ đề…</div>
      ${(isError || isMaint) ? `<div class="ws-row-wrap"><button id="vault-retry" class="primary">${icon('refresh-cw')} Thử kết nối lại</button></div>` : ''}
    </div>`;
  const retry = gate.querySelector('#vault-retry');
  if (retry) retry.onclick = () => runCmd('vaultRefresh');
}

function renderHeaderStatus() {
  applySeasonTheme();
  updateHistoryButtons();
  const spec = activeSeasonSpec();
  byId('project').querySelector('b').textContent = state.project.name || (isTetSeason() ? 'Tết 2026' : 'Giáng sinh 2026');

  const proBadge = byId('pro-badge');
  if (proBadge) {
    const active = state.license?.active === true;
    proBadge.classList.toggle('is-pro', active);
    const sp = proBadge.querySelector('span');
    if (sp) sp.textContent = active ? 'PRO' : 'CHƯA KÍCH HOẠT';
    proBadge.title = active
      ? `Bản quyền Pro · ${state.license?.keyMask || ''} · Bấm để xem chi tiết`
      : 'Chưa kích hoạt bản quyền · Bấm để xem Mã máy';
  }

  const seasonLabel = byId('season-pill-label');
  if (seasonLabel) {
    seasonLabel.textContent = !state.license?.active
      ? 'Chờ kích hoạt'
      : state.ready
        ? (spec.labels?.displayName || 'Noel')
        : 'Đang đồng bộ…';
  }

  const asPill = byId('autosave-pill');
  const asDot = byId('autosave-dot');
  const asLbl = byId('autosave-label');
  if (asPill && asDot && asLbl) {
    const as = state.autosave || {};
    const saving = state.ready && as.saving === true;
    asPill.hidden = !state.ready;
    asPill.classList.toggle('is-saving', saving);
    asDot.className = saving ? 'dev' : 'online';
    asLbl.textContent = saving ? 'Đang tự lưu…' : 'Đã tự lưu';
    const ts = as.savedAt > 0 ? new Date(as.savedAt).toLocaleTimeString('vi-VN') : '';
    asPill.title = ts
      ? `Tự động lưu toàn bộ cài đặt lúc ${ts}`
      : 'Tự động lưu mọi cài đặt & sân khấu';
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

  const hasActors3d = (Array.isArray(state.catalog?.actors3d) && state.catalog.actors3d.length > 0) || isTetSeason();
  const cats = [
    ['trees', 'Cây'],
    ...(hasActors3d ? [['actors3d', 'Lân 3D']] : []),
    ['stickers', 'Sticker'],
    ['banners', 'Banner'],
    ['balls', spec.labels.ornamentTab || 'Châu'],
    ['gifts', 'Quà'],
  ];
  if (state.palette === 'actors3d' && !hasActors3d) state.palette = 'trees';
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
  const showTreeSub = state.palette === 'trees' && (has3dTrees || isTetSeason());
  if (!showTreeSub && state.treeSubTab === '3d') state.treeSubTab = 'basic';
  const subEl = byId('tree-subtabs');
  subEl.hidden = !showTreeSub;
  if (showTreeSub) {
    subEl.querySelectorAll('button[data-tsub]').forEach(btn => {
      btn.classList.toggle('active', btn.dataset.tsub === state.treeSubTab);
      if (btn.dataset.tsub === '3d') btn.textContent = 'Cây 3D';
    });
  }

  const isGifts = state.palette === 'gifts';
  const isActors3d = state.palette === 'actors3d';
  const isTrees3d = state.palette === 'trees' && state.treeSubTab === '3d' && showTreeSub;
  const filterEl = byId('tree3d-filters');
  if (filterEl) {
    filterEl.hidden = !isTrees3d;
    filterEl.querySelectorAll('button[data-tgrp]').forEach(b => {
      b.classList.toggle('active', b.dataset.tgrp === state.tree3dFilter);
    });
  }
  const import3dBtn = byId('import-3d');
  if (import3dBtn) {
    import3dBtn.hidden = !(isTrees3d || isActors3d);
  }
  byId('gift-controls').hidden = !isGifts;
  byId('gift-sort').value = String(state.giftSort);
  byId('replace-gift').checked = state.replaceGift;

  const rawItems = isTrees3d
    ? (state.catalog?.trees3d || [])
    : isActors3d
    ? (state.catalog?.actors3d || [])
    : (state.catalog?.[state.palette] || []);
  const q = normText(state.query);
  let rows = rawItems.map((item, index) => {
    const name = (item.vi && item.vi.length ? item.vi : item.name) || spec.labels.displayName;
    const src = item.src || '';
    const coins = num(item.coins, 0);
    const favKey = `${isTrees3d ? 'trees3d' : isActors3d ? 'actors3d' : state.palette}:${src || item.id || index}`;
    return { index, item, name, src, coins, favKey, is3d: isTrees3d, isActor3d: isActors3d };
  }).filter(r => {
    if (isTrees3d && state.tree3dFilter !== 'all') {
      if (state.tree3dFilter === 'custom') {
        if (!r.item.userImported) return false;
      } else if (r.item.group !== state.tree3dFilter) {
        return false;
      }
    }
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
    grid.innerHTML = `<span style="grid-column:1/-1;text-align:center;padding:18px 0;color:#bcb8d5">${
      isTrees3d || isActors3d ? 'Chưa có mẫu 3D phù hợp. Chọn “Thêm 3D” để mở mẫu từ máy.' : 'Không có tài nguyên phù hợp'
    }</span>`;
    return;
  }

  const active3d = isTree3d();
  const activeTreeIdx = !active3d && !state.project.customTree?.src ? (state.project.tree || 0) : -1;
  const selObj = selectedObject();

  for (const row of rows.slice(state.assetPage * perPage, state.assetPage * perPage + perPage)) {
    const isActive =
      (row.is3d && active3d && state.project.tree3dId === row.item.id) ||
      (row.isActor3d && selObj?.type === 'lion3d' && selObj.actorId === row.item.id) ||
      (state.palette === 'trees' && !row.is3d && row.index === activeTreeIdx) ||
      (state.palette === 'stickers' && selObj?.type === 'sticker' && selObj.sticker === row.index) ||
      (state.palette === 'banners' && selObj?.type === 'banner' && selObj.banner === row.index) ||
      (state.palette === 'balls' && selObj?.type === 'ball' && selObj.shape === row.index + 10) ||
      (state.palette === 'gifts' && selObj?.type === 'ball' && selObj.src && selObj.src === row.src);

    const card = document.createElement('button');
    card.className = 'card' + (isActive ? ' active' : '');
    card.title = isGifts
      ? `${row.name} (${fmtNum(row.coins)} xu)`
      : row.isActor3d
      ? `${row.name} · Bấm để thêm một Con Lân 3D mới vào sân khấu`
      : row.name;
    const imgUrl = resolveAssetUrl(row.src);
    const badge3dHtml = (row.is3d || row.isActor3d) ? '<span class="badge-3d">3D</span>' : '';
    const userBadge = row.item.userImported ? '<span class="badge-user">Tự thêm</span>' : '';
    const delUserHtml = row.item.userImported
      ? `<span class="user-del-btn" title="Xóa mẫu 3D đã thêm" data-del-u3d="${esc(row.item.id)}">${icon('trash-2')}</span>`
      : '';
    card.innerHTML =
      delUserHtml +
      `<img draggable="false" loading="lazy" alt="">` +
      `<span>${esc(row.name)}</span>` +
      badge3dHtml +
      userBadge +
      (isGifts ? `<span class="coin-tag">${fmtNum(row.coins)} xu</span>` : '') +
      `<i title="Yêu thích" class="${favorites.has(row.favKey) ? 'liked' : ''}">${icon('heart')}</i>` +
      (isActive ? `<div class="tick">${icon('check')}</div>` : '');
    if (imgUrl) card.querySelector('img').src = imgUrl;
    const delBtn = card.querySelector('[data-del-u3d]');
    if (delBtn) {
      delBtn.onclick = e => {
        e.stopPropagation();
        runCmd('deleteUser3dModule', { id: row.item.id });
      };
    }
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
  if (row.isActor3d) {
    runCmd('addLion3d', { actorId: row.item.id });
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
  const trace = () => {
    cordCtx.beginPath();
    cordCtx.moveTo(hook.x, hook.y);
    if (typeof hook.cp1x === 'number') {
      cordCtx.bezierCurveTo(hook.cp1x, hook.cp1y, hook.cp2x, hook.cp2y, hook.endX, hook.endY);
    } else {
      cordCtx.lineTo(hook.endX, hook.endY);
    }
  };
  cordCtx.save();
  cordCtx.globalAlpha = clamp(opacity, 0, 1);
  cordCtx.lineCap = 'round';
  cordCtx.strokeStyle = 'rgba(10,10,16,.58)';
  cordCtx.lineWidth = hook.width + 2.2;
  trace();
  cordCtx.stroke();
  cordCtx.strokeStyle = '#f0bf5c';
  cordCtx.lineWidth = hook.width;
  trace();
  cordCtx.stroke();
  cordCtx.strokeStyle = '#fff4cc';
  cordCtx.lineWidth = Math.max(0.7, hook.width * 0.38);
  trace();
  cordCtx.stroke();
  cordCtx.fillStyle = 'rgba(10,10,16,.62)';
  cordCtx.beginPath(); cordCtx.arc(hook.x, hook.y, hook.radius + 1.1, 0, Math.PI * 2); cordCtx.fill();
  cordCtx.fillStyle = '#f0bf5c';
  cordCtx.beginPath(); cordCtx.arc(hook.x, hook.y, hook.radius, 0, Math.PI * 2); cordCtx.fill();
  cordCtx.fillStyle = '#fff6d4';
  cordCtx.beginPath(); cordCtx.arc(hook.x - hook.radius * 0.22, hook.y - hook.radius * 0.22, Math.max(0.7, hook.radius * 0.4), 0, Math.PI * 2); cordCtx.fill();
  cordCtx.strokeStyle = '#f6d079';
  cordCtx.lineWidth = 1.4;
  cordCtx.beginPath(); cordCtx.arc(hook.endX, hook.endY, Math.max(1.8, hook.radius * 0.72), 0, Math.PI * 2); cordCtx.stroke();
  if (hook.sparkle > 0.03) {
    cordCtx.globalAlpha = clamp(opacity, 0, 1) * hook.sparkle * 0.85;
    cordCtx.strokeStyle = '#fff3c4';
    cordCtx.lineWidth = 1.6;
    cordCtx.beginPath(); cordCtx.arc(hook.x, hook.y, hook.radius * (1.4 + hook.sparkle * 2.4), 0, Math.PI * 2); cordCtx.stroke();
  }
  cordCtx.restore();
}

function getPassCanvas(passIdx) {
  while (stage3dPassPool.length <= passIdx) {
    const c = document.createElement('canvas');
    c.className = 'stage3d-pass';
    c.width = 720;
    c.height = 1280;
    stage3dPassPool.push(c);
  }
  return stage3dPassPool[passIdx];
}

function renderSceneFrame(ms) {
  const now = Date.now();
  const scale = boardScale();
  cordCtx.clearRect(0, 0, 720, 1280);

  // Advance Unified Single-WebGL2 3D Stage (Tree + up to 6 Lions on ONE WebGL context!)
  if (needsStudio3dStage()) {
    syncStudio3dStage(now);
    if (studioStage3d && studioStage3d.hasActiveContent()) {
      studioStage3d.step(ms, now);
      projectedAnchors3d = isTree3d() ? studioStage3d.getProjectedAnchors(num(state.project.live?.max, 50)) : [];
      // Update live Lion cue & progress bar in Inspector without re-rendering whole DOM
      const selObj = selectedObject();
      if (selObj?.type === 'lion3d') {
        const st = studioStage3d.getLionState(selObj.id);
        const cueEl = byId('lion-cue-text');
        const progEl = byId('lion-cue-prog');
        if (st && cueEl) cueEl.textContent = st.cue;
        if (st && progEl) progEl.value = clamp(st.progress, 0, 1);
      }
      // Keep 3D hang dots synced to live wind-swaying branch tips
      if (isTree3d() && hangLayerEl.childElementCount === projectedAnchors3d.length && projectedAnchors3d.length > 0 && activeDrag?.type !== 'hang3d') {
        for (let k = 0; k < projectedAnchors3d.length; k++) {
          const dot = hangLayerEl.children[k];
          if (dot) {
            dot.style.left = (projectedAnchors3d[k].x / 720 * 100) + '%';
            dot.style.top = (projectedAnchors3d[k].y / 1280 * 100) + '%';
          }
        }
      }
    }
  } else {
    disposeStudio3dStage();
  }

  const entries = layerOrderEntries();
  const aliveKeys = new Set();
  const orderedEls = [];
  let passIdx = 0;
  let live3dIdx = 0;

  for (let i = 0; i < entries.length; i++) {
    const entry = entries[i];

    // Batch contiguous 3D layers (3D Tree + adjacent visible Lions) into ONE shared Z-buffered pass!
    if (is3dLayerEntry(entry)) {
      let includeTree = false;
      const lionIds = new Set();
      const batchEntries = [];
      let j = i;
      while (j < entries.length && is3dLayerEntry(entries[j])) {
        batchEntries.push(entries[j]);
        if (entries[j].key === 'tree') includeTree = true;
        else if (entries[j].object?.id != null) lionIds.add(entries[j].object.id);
        j++;
      }
      i = j - 1;

      if (studioStage3d && studioStage3d.hasActiveContent()) {
        const glCanvas = studioStage3d.renderPass(includeTree, lionIds);
        const passCanvas = getPassCanvas(passIdx++);
        const pCtx = passCanvas.getContext('2d');
        pCtx.clearRect(0, 0, 720, 1280);
        pCtx.save();
        if (includeTree) {
          pCtx.globalAlpha = clamp(num(state.project.treeOpacity, 100), 0, 100) / 100;
          const tfFilter = buildFilter(state.project.treeFilter, scale);
          if (tfFilter && tfFilter !== 'none') pCtx.filter = tfFilter;
        }
        pCtx.drawImage(glCanvas, 0, 0, 720, 1280);
        pCtx.restore();
        orderedEls.push(passCanvas);
      }

      // Mount transparent interactive hit/selection overlays for Tree 3D & each Lion 3D in this batch
      for (const bEntry of batchEntries) {
        if (bEntry.key === 'tree') {
          const tf = activeTreeBox();
          if (!tf) continue;
          aliveKeys.add('tree');
          const el = ensureLayerEl('tree', false);
          const img = el.querySelector(':scope > .main-media');
          img.hidden = true;
          img.style.display = 'none';
          const locked = state.project.treeLocked === true;
          const selected = state.selected === 'tree' && !state.preview && !state.hand;
          el.classList.remove('is-lion3d');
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
        } else {
          const lion = bEntry.object;
          const box = studioStage3d ? studioStage3d.getLionScreenBox(lion.id) : { x: 360, y: 760, w: 180, h: 220 };
          if (!box) continue;
          aliveKeys.add(bEntry.key);
          const el = ensureLayerEl(bEntry.key, false);
          const img = el.querySelector(':scope > .main-media');
          img.hidden = true;
          img.style.display = 'none';
          const locked = lion.locked === true;
          const selected = state.selected === bEntry.key && !state.preview && !state.hand;
          el.classList.add('is-lion3d');
          el.classList.toggle('selected', selected);
          el.style.pointerEvents = (state.preview || state.hand) ? 'none' : 'auto';
          el.style.cursor = locked ? 'default' : 'move';
          el.style.left = (box.x / 720 * 100) + '%';
          el.style.top = (box.y / 1280 * 100) + '%';
          el.style.width = (box.w / 720 * 100) + '%';
          el.style.height = (box.h / 1280 * 100) + '%';
          el.style.transform = 'translate(-50%,-50%)';
          syncHandles(el, selected && !locked);
          orderedEls.push(el);
        }
      }
      continue;
    }

    if (entry.key === 'tree') {
      const hidden = state.project.treeHidden === true;
      const src = treeSrc();
      const tf = treeTransform();
      if (hidden || !src || !tf) continue;
      aliveKeys.add('tree');
      const el = ensureLayerEl('tree', false);
      const img = el.querySelector(':scope > .main-media');
      const opacity = clamp(num(state.project.treeOpacity, 100), 0, 100) / 100;
      const filter = buildFilter(state.project.treeFilter, scale);
      img.hidden = false;
      img.style.display = '';
      const url = resolveAssetUrl(src);
      if (img.dataset.src !== url) { img.dataset.src = url; img.src = url; }
      img.style.opacity = opacity;
      img.style.filter = filter;
      const locked = state.project.treeLocked === true;
      const selected = state.selected === 'tree' && !state.preview && !state.hand;
      el.classList.remove('is-lion3d');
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
    if (raw.type === 'lion3d' || raw.hidden === true || (raw.type === 'heartjar' && raw.enabled === false)) continue;
    const vis = liveVisual(raw, now, live3dIdx++);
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
      main.style.display = '';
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
    el.classList.remove('is-lion3d');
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

  // Remove unused pooled 3D pass canvases
  for (let k = passIdx; k < stage3dPassPool.length; k++) {
    stage3dPassPool[k].remove();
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
  const sfx = p.live?.scene3dRuntime || {};
  const sfxPetal = num(sfx.petalUntil, 0) > now;
  const sfxStar = num(sfx.starUntil, 0) > now;
  const msActive = msFx.length > 0;
  const msElapsed = msActive ? Math.max(0, (now - num(p.live?.heartStormFrom, 0)) / 1000) : 0;
  const msLeft = msActive ? Math.max(0, (num(p.live?.heartStormUntil, 0) - now) / 1000) : 0;
  const msEnv = msActive ? clamp(Math.min(msElapsed / 0.55, msLeft / 0.65), 0, 1) : 0;

  for (const id of [0, 3]) {
    const msMatch = id === 0 ? (msFx.includes('snow') || sfxPetal) : (msFx.includes('star_twinkle') || sfxStar);
    const liveFx = id === 0 ? msMatch : (num(p.live?.giftBurstUntil, 0) > now || msMatch);
    if (!liveFx && (!Array.isArray(p.fx) || !p.fx.includes(id))) continue;
    const baseCount = id === 0 ? (tetMode ? (msMatch ? 48 : 30) : (msMatch ? 80 : 55)) : (msMatch ? 52 : 34);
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
        const fxEnv = sfxPetal ? 1 : (msMatch && !(Array.isArray(p.fx) && p.fx.includes(0)) ? msEnv : 1);
        const alpha = ((tetMode ? 150 + detail * 95 : 75 + detail * 130) / 255) * fxEnv;
        if (tetMode) {
          drawApricotBlossom(fxCtx, x, y, 5.2 + detail * 6.5, time * (0.8 + detail * 1.5) + i * 1.3, alpha);
        } else {
          fxCtx.beginPath();
          fxCtx.fillStyle = `rgba(244,252,255,${alpha})`;
          fxCtx.arc(x, y, 1.5 + detail * 4, 0, Math.PI * 2);
          fxCtx.fill();
        }
      } else {
        const starEnv = sfxStar ? 1 : (msMatch && !(Array.isArray(p.fx) && p.fx.includes(3)) && num(p.live?.giftBurstUntil, 0) <= now ? msEnv : 1);
        const alpha = Math.pow(Math.max(0, Math.sin(time * 2.1 + detail * 16)), 6) * starEnv;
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
  if (!show) return;

  const used = new Set(
    (state.project.objects || [])
      .filter(o => o.live === true && o.treeAttached !== false && Number.isInteger(o.hangIndex))
      .map(o => o.hangIndex)
  );

  // Automatic wind-locked 3D anchors (projected onto 720x1280 stage, draggable in 3D!)
  if (isTree3d()) {
    if (!projectedAnchors3d.length) return;
    projectedAnchors3d.forEach(anchor => {
      const dot = document.createElement('div');
      dot.className = 'hang-dot' + (used.has(anchor.slot) ? ' used' : '');
      dot.style.left = (anchor.x / 720 * 100) + '%';
      dot.style.top = (anchor.y / 1280 * 100) + '%';
      dot.title = `Điểm bám 3D #${anchor.slot + 1} · Kéo để tinh chỉnh theo cành cây`;
      dot.onpointerdown = e => {
        if (e.button !== 0) return;
        e.stopPropagation();
        const rect = board.getBoundingClientRect();
        const k = 720 / rect.width;
        const startPtr = [(e.clientX - rect.left) * k, (e.clientY - rect.top) * k];
        const prevOff = state.project.hangPoints3d?.[String(anchor.slot)] || { dx: 0, dy: 0, dz: 0 };
        dot.classList.add('dragging');
        activeDrag = {
          type: 'hang3d',
          slot: anchor.slot,
          dot,
          startPtr,
          startOff: { dx: num(prevOff.dx, 0), dy: num(prevOff.dy, 0), dz: num(prevOff.dz, 0) },
          checkpointed: false,
          lastSent: 0,
        };
        viewport.setPointerCapture(e.pointerId);
      };
      hangLayerEl.append(dot);
    });
    return;
  }

  const tf = treeTransform();
  const pts = state.project.hangPoints;
  if (!tf || !Array.isArray(pts) || !pts.length) return;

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

// 60fps animation loop for unified 3D stage (Trees + Multi-Lion), hanging physics & snow/star FX
let lastAnimFrame = 0;
let wasAnimating = false;
function animTick(ms) {
  const p = state.project;
  const now = Date.now();
  const sfx = p.live?.scene3dRuntime || {};
  const sfxActive = num(sfx.petalUntil, 0) > now || num(sfx.starUntil, 0) > now || num(sfx.windUntil, 0) > now || num(sfx.garlandUntil, 0) > now || num(sfx.spinUntil, 0) > now;
  const animating =
    needsStudio3dStage() ||
    sfxActive ||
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

// --- Canvas Pointer Gestures (Move, Fixed-Opposite-Corner Resize, Pan, Hang Drag, 3D Lion Drag) ---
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
    const tf = activeTreeBox();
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
      is3dTree: isTree3d(),
      corner,
      startPtr: [px, py],
      startAmount: clamp(num(state.project.treeScale, 100), 10, 400),
      startTreeX: num(state.project.treeX, 0),
      startTreeY: num(state.project.treeY, 0),
      startCenter: [tf.cx, tf.cy],
      treeOffset: num(tf.offset, 0),
      corners,
      checkpointed: false,
      changed: false,
    };
  } else if (obj?.type === 'lion3d') {
    const box = studioStage3d?.getLionScreenBox(obj.id) || { x: 360, y: 760, w: 180, h: 220 };
    const corners = [
      [box.x - box.w / 2, box.y - box.h / 2],
      [box.x + box.w / 2, box.y - box.h / 2],
      [box.x + box.w / 2, box.y + box.h / 2],
      [box.x - box.w / 2, box.y + box.h / 2],
    ];
    activeDrag = {
      type: corner !== null ? 'lion3d_scale' : 'lion3d',
      target: 'lion3d',
      id: obj.id,
      corner,
      corners,
      startCenter: [box.x, box.y],
      startPtr: [px, py],
      startX3d: num(obj.x3d, 0),
      startY3d: num(obj.y3d, 0),
      startScale3d: clamp(num(obj.scale3d, 0.282), 0.08, 1.5),
      checkpointed: false,
      changed: false,
    };
  } else if (obj) {
    const visObj = liveVisual(obj, Date.now(), 0) || obj;
    const [w, h] = objectDimensions(visObj);
    const cx = num(visObj.x, num(obj.x, 360)), cy = num(visObj.y, num(obj.y, 680));
    const rotRad = num(visObj.rot, num(obj.rot, 0)) * Math.PI / 180;
    const corners = [
      [-w / 2, -h / 2], [w / 2, -h / 2], [w / 2, h / 2], [-w / 2, h / 2],
    ].map(([dx, dy]) => {
      const c = Math.cos(rotRad), s = Math.sin(rotRad);
      return [cx + c * dx - s * dy, cy + s * dx + c * dy];
    });
    const isPinnedLive = obj.live === true && obj.treeAttached !== false;
    activeDrag = {
      type: corner !== null ? 'scale' : 'move',
      target: 'object',
      id: obj.id,
      isPinnedLive,
      corner,
      startPtr: [px, py],
      startAmount: clamp(num(visObj.size, num(obj.size, 94)), 12, 1200),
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

  if (d.type === 'hang3d') {
    if (!studioStage3d) return;
    const delta = studioStage3d.screenDeltaToTreeLocalDelta(px - d.startPtr[0], py - d.startPtr[1]);
    const nextOff = {
      dx: +(d.startOff.dx + delta.dx).toFixed(3),
      dy: +(d.startOff.dy + delta.dy).toFixed(3),
      dz: +(d.startOff.dz + delta.dz).toFixed(3),
    };
    state.project.hangPoints3d = { ...(state.project.hangPoints3d || {}), [String(d.slot)]: nextOff };
    renderSceneFrame(performance.now());
    const proj = projectedAnchors3d.find(a => a.slot === d.slot);
    if (proj && d.dot) {
      d.dot.style.left = (proj.x / 720 * 100) + '%';
      d.dot.style.top = (proj.y / 1280 * 100) + '%';
    }
    const now = performance.now();
    if (now - d.lastSent >= 35) {
      d.lastSent = now;
      const cp = !d.checkpointed;
      d.checkpointed = true;
      call('moveHangPoint3d', { slot: d.slot, ...nextOff, checkpoint: cp }).catch(() => {});
    }
    return;
  }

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

  if (d.type === 'lion3d' || d.type === 'lion3d_scale') {
    const obj = (state.project.objects || []).find(o => o.id === d.id);
    if (!obj || !studioStage3d) return;
    const dx = px - d.startPtr[0];
    const dy = py - d.startPtr[1];

    if (d.type === 'lion3d_scale') {
      const anchor = d.corners[(d.corner + 2) % 4];
      const diagX = d.corners[d.corner][0] - anchor[0];
      const diagY = d.corners[d.corner][1] - anchor[1];
      const lenSq = Math.max(0.001, diagX * diagX + diagY * diagY);
      const ratio = Math.max(0.05, ((diagX + dx) * diagX + (diagY + dy) * diagY) / lenSq);
      const nextScale = +clamp(d.startScale3d * ratio, 0.08, 1.5).toFixed(3);
      const f = nextScale / Math.max(0.01, d.startScale3d);
      const newCx = anchor[0] + diagX * f * 0.5;
      const newCy = anchor[1] + diagY * f * 0.5;
      const shift = studioStage3d.screenDeltaToLionDelta(newCx - d.startCenter[0], newCy - d.startCenter[1]);
      obj.scale3d = nextScale;
      obj.x3d = +clamp(d.startX3d + shift.dx3d, -4.5, 4.5).toFixed(2);
      obj.y3d = +clamp(d.startY3d + shift.dy3d, -4.2, 6.8).toFixed(2);
      const box = studioStage3d.getLionScreenBox(obj.id);
      byId('toast').textContent = box
        ? `Lân ${Math.round(box.w)} × ${Math.round(box.h)} px · ${nextScale.toFixed(3)}`
        : `Kích thước Lân: ${nextScale.toFixed(3)}`;
    } else {
      const delta = studioStage3d.screenDeltaToLionDelta(dx, dy);
      let nextX = clamp(d.startX3d + delta.dx3d, -4.5, 4.5);
      let nextY = clamp(d.startY3d + delta.dy3d, -4.2, 6.8);
      if (state.snap) {
        const snapX = Math.abs(nextX) < 0.08;
        const snapY = Math.abs(d.startCenter[1] + dy - 640) < 7;
        if (snapX) nextX = 0;
        if (snapY) {
          const snapDelta = studioStage3d.screenDeltaToLionDelta(0, 640 - d.startCenter[1]);
          nextY = clamp(d.startY3d + snapDelta.dy3d, -4.2, 6.8);
        }
        board.classList.toggle('gx', snapX);
        board.classList.toggle('gy', snapY);
      }
      obj.x3d = +nextX.toFixed(2);
      obj.y3d = +nextY.toFixed(2);
      byId('toast').textContent = `Lân X: ${obj.x3d} · Y: ${obj.y3d}`;
    }

    d.changed = true;
    renderSceneFrame(performance.now());
    syncLionPlaceInputs(obj);
    const now = performance.now();
    if (now - lastPatchTime >= 35) {
      lastPatchTime = now;
      const cp = !d.checkpointed;
      d.checkpointed = true;
      call('patchObject', {
        id: obj.id,
        checkpoint: cp,
        fields: { x3d: obj.x3d, y3d: obj.y3d, scale3d: obj.scale3d },
      }).catch(() => {});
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
    if (d.is3dTree) {
      state.project.treeX = clamp(Math.round(d.startTreeX + (cx - d.startCenter[0])), -360, 360);
      state.project.treeY = clamp(Math.round(d.startTreeY + (cy - d.startCenter[1])), -640, 640);
      state.project.treeScale = Math.round(amount);
    } else {
      state.project.treeX = clamp(Math.round(cx - 360), -360, 360);
      state.project.treeY = clamp(Math.round(cy - 680 - d.treeOffset * amount / 100), -640, 640);
      state.project.treeScale = Math.round(amount);
    }
    const tf = activeTreeBox();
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
    const onlyResizePinned = d.type === 'scale' && d.isPinnedLive;
    if (!onlyResizePinned) {
      obj.x = clamp(Math.round(cx), 0, 720);
      obj.y = clamp(Math.round(cy), 0, 1280);
    }
    obj.size = Math.round(amount);
    if (d.type === 'scale' && obj.live === true) obj.manualSize = true;
    const [ow, oh] = objectDimensions(obj);
    byId('toast').textContent = `${Math.round(ow)} × ${Math.round(oh)} px`;
    if (shouldSend) {
      lastPatchTime = now;
      const cp = !d.checkpointed;
      d.checkpointed = true;
      const patchFields = onlyResizePinned
        ? { size: obj.size, manualSize: true }
        : { x: obj.x, y: obj.y, size: obj.size, ...(obj.manualSize ? { manualSize: true } : {}) };
      call('patchObject', {
        id: obj.id,
        checkpoint: cp,
        fields: patchFields,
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

  if (d.type === 'hang' || d.type === 'hang3d') {
    d.dot?.classList.remove('dragging');
    if (d.type === 'hang3d') {
      const off = state.project.hangPoints3d?.[String(d.slot)];
      if (off) call('moveHangPoint3d', { slot: d.slot, ...off, checkpoint: !d.checkpointed }).catch(() => {});
    }
  } else if (d.changed) {
    const cp = !d.checkpointed;
    if (d.target === 'tree') {
      call('patchTree', {
        checkpoint: cp,
        fields: { treeX: state.project.treeX, treeY: state.project.treeY, treeScale: state.project.treeScale },
      }).then(applyGeometryPatch).catch(() => {});
    } else if (d.target === 'lion3d') {
      const obj = (state.project.objects || []).find(o => o.id === d.id);
      if (obj) {
        call('patchObject', {
          id: obj.id,
          checkpoint: cp,
          fields: { x3d: obj.x3d, y3d: obj.y3d, scale3d: obj.scale3d },
        }).catch(() => {});
      }
    } else if (d.target === 'object') {
      const obj = (state.project.objects || []).find(o => o.id === d.id);
      if (obj) {
        const onlyResizePinned = d.type === 'scale' && d.isPinnedLive;
        const patchFields = onlyResizePinned
          ? { size: obj.size, manualSize: true }
          : { x: obj.x, y: obj.y, size: obj.size, ...(obj.manualSize ? { manualSize: true } : {}) };
        call('patchObject', {
          id: obj.id,
          checkpoint: cp,
          fields: patchFields,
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
  if (state.selected === 'tree') return TREE_BASIC;
  const obj = selectedObject();
  if (obj?.type === 'lion3d') return [];
  return OBJ_BASIC;
}

function syncLionPlaceInputs(obj) {
  if (!obj) return;
  const map = { x3d: [-4.5, 4.5], z3d: [-3, 4], y3d: [-4.2, 6.8], scale3d: [0.08, 1.5], yawDeg: [-180, 180] };
  for (const [k, [lo, hi]] of Object.entries(map)) {
    const r = byId('lion-r-' + k);
    const n = byId('lion-n-' + k);
    if (!r || !n) continue;
    const v = num(obj[k], 0);
    r.value = v;
    if (document.activeElement !== n) n.value = v;
    r.style.setProperty('--v', clamp(100 * (v - lo) / (hi - lo), 0, 100) + '%');
  }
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

function ruleShortcut(target) {
  const btn = document.createElement('button');
  btn.type = 'button';
  btn.innerHTML = icon('radio') + (target === 'trees' ? 'Luật LIVE cho cây 3D' : 'Luật LIVE cho Lân múa');
  btn.onclick = () => {
    state.liveTab = target;
    setPage('live');
  };
  return btn;
}

function renderProperties() {
  const isTree = state.selected === 'tree';
  const obj = isTree ? null : selectedObject();
  const hasSel = isTree || !!obj;
  const locked = isTree ? state.project.treeLocked === true : obj?.locked === true;
  const off = !hasSel || locked;

  byId('props').classList.toggle('active', state.inspectorTab === 'props');
  byId('fx').classList.toggle('active', state.inspectorTab === 'fx');
  byId('panel-kind').textContent =
    state.inspectorTab === 'fx'
      ? 'Hiệu ứng'
      : obj?.type === 'lion3d'
      ? 'Múa lân 3D'
      : isTree && isTree3d()
      ? 'Cây 3D · Biến đổi'
      : 'Biến đổi';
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
        if (key === 'size' && obj.live === true) obj.manualSize = true;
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
          const fields = key === 'size' && obj.live === true ? { size: val, manualSize: true } : { [key]: val };
          call('patchObject', { id: obj.id, checkpoint: cp, fields }).then(applyGeometryPatch).catch(() => {});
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
    const stats = studioStage3d?.getTreeStats?.();
    const statText = stats
      ? `${fmtNum(stats.tipCount)} nhánh · ${fmtNum(stats.flowerCount)} hoa · ${fmtNum(stats.budCount)} nụ`
      : 'Điểm treo tự di chuyển theo cành cây';

    const patch3d = (fields, checkpoint = false) => {
      state.project.tree3dOptions = { ...(state.project.tree3dOptions || {}), ...fields };
      syncStudio3dStage(Date.now());
      renderSceneFrame(performance.now());
      renderHangPoints();
      call('patchTree3dOptions', { checkpoint, fields }).catch(() => {});
    };

    const addTreeSlider = (container, fieldKey, label, min, max, step, defVal, suffix = '', rebuildDelay = 0) => {
      const cur = num(opts[fieldKey], defVal);
      const row = document.createElement('div');
      row.className = 'field';
      row.innerHTML = `<span>${label}</span><input type="range" min="${min}" max="${max}" step="${step}" value="${cur}"><div class="num"><input type="number" min="${min}" max="${max}" step="${step}" value="${cur}">${suffix}</div>`;
      const [sr, sn] = row.querySelectorAll('input');
      sr.style.setProperty('--v', (100 * (cur - min) / (max - min)) + '%');
      let started = false, timer = 0, lastSent = 0;
      const commit = (rawV, final) => {
        const val = clamp(step >= 1 ? Math.round(Number(rawV)) : +Number(rawV).toFixed(2), min, max);
        const cp = !started; started = !final; sliderBusy = !final;
        sr.value = sn.value = val;
        sr.style.setProperty('--v', (100 * (val - min) / (max - min)) + '%');
        if (rebuildDelay > 0 && !final) {
          clearTimeout(timer);
          timer = setTimeout(() => patch3d({ [fieldKey]: val }, cp), rebuildDelay);
        } else {
          clearTimeout(timer);
          const now = performance.now();
          if (final || cp || now - lastSent >= 40) {
            lastSent = now;
            patch3d({ [fieldKey]: val }, cp);
          }
        }
        if (final && deferredPush) { const nxt = deferredPush; deferredPush = null; applySnapshot(nxt); }
      };
      sr.oninput = () => commit(sr.value, false);
      sr.onchange = () => commit(sr.value, true);
      sn.onchange = () => commit(sn.value === '' ? defVal : sn.value, true);
      sr.ondblclick = sn.ondblclick = () => commit(defVal, true);
      container.append(row);
    };

    const secCanopy = document.createElement('details');
    secCanopy.className = 'prop-sec';
    secCanopy.open = true;
    secCanopy.innerHTML = `<summary>Cành và hoa</summary><div class="prop-stats">${esc(statText)}</div>`;
    const presetRow = document.createElement('div');
    presetRow.className = 'prop-btn-row';
    for (const [label, lv, fl] of [['Gốc', 0, 3870], ['Dày', 5, 8000], ['Rất dày', 8, 11000]]) {
      const b = document.createElement('button');
      b.textContent = label;
      if (Math.round(num(opts.BranchGrowth, 5)) === lv && Math.round(num(opts.FlowerCount, 8000)) === fl) b.className = 'active';
      b.onclick = () => {
        patch3d({ BranchGrowth: lv, FlowerCount: fl }, true);
        renderProperties();
      };
      presetRow.append(b);
    }
    secCanopy.append(presetRow);
    addTreeSlider(secCanopy, 'BranchGrowth', 'Nhánh cuối', 0, 8, 1, 5, '', 140);
    addTreeSlider(secCanopy, 'FlowerCount', 'Số bông hoa', 3870, 11000, 10, 8000, '', 160);
    const bloomBtn = document.createElement('button');
    bloomBtn.className = 'prop-cta';
    bloomBtn.innerHTML = icon('sparkles') + 'Phát hiệu ứng Hoa nở';
    bloomBtn.onclick = () => patch3d({ bloomSeq: num(opts.bloomSeq, 0) + 1 }, false);
    secCanopy.append(bloomBtn);
    extra.append(ruleShortcut('trees'), secCanopy);

    const secWind = document.createElement('details');
    secWind.className = 'prop-sec';
    secWind.innerHTML = `<summary>Gió và cánh hoa rơi</summary>`;
    for (const [k, label, def] of [['WindEnabled', 'Bật gió 3D', 1], ['PetalFallEnabled', 'Cánh hoa rơi 3D', 1]]) {
      const on = num(opts[k], def) > 0;
      const lbl = document.createElement('label');
      lbl.className = 'prop-check';
      lbl.innerHTML = `<span>${label}</span><input type="checkbox"${on ? ' checked' : ''}>`;
      lbl.querySelector('input').onchange = e => patch3d({ [k]: e.target.checked ? 1 : 0 }, true);
      secWind.append(lbl);
    }
    addTreeSlider(secWind, 'WindStrength', 'Cường độ gió', 0, 2, 0.05, 1);
    addTreeSlider(secWind, 'WindDirection', 'Hướng gió', -180, 180, 1, 15, '°');
    addTreeSlider(secWind, 'GustFrequency', 'Đợt gió / 24s', 0, 6, 1, 3);
    addTreeSlider(secWind, 'PetalDensity', 'Số cánh rơi', 0, 64, 1, 18);
    addTreeSlider(secWind, 'AnimationSpeed', 'Tốc độ', 0, 2, 0.05, 1);
    extra.append(secWind);

    const secView = document.createElement('details');
    secView.className = 'prop-sec';
    secView.innerHTML = `<summary>Góc nhìn 3D &amp; Điểm bám tự động</summary>`;
    addTreeSlider(secView, 'viewYaw', 'Xoay ngang 3D', -180, 180, 1, 0, '°');
    addTreeSlider(secView, 'viewPitch', 'Góc nghiêng 3D', -45, 60, 1, 7, '°');
    addTreeSlider(secView, 'viewZoom', 'Phóng 3D', 0.55, 2.5, 0.05, 1, '×');
    const viewBtns = document.createElement('div');
    viewBtns.className = 'prop-btn-row';
    const resetCam = document.createElement('button');
    resetCam.textContent = 'Góc gốc';
    resetCam.onclick = () => { patch3d({ viewYaw: 0, viewPitch: 7, viewZoom: 1 }, true); renderProperties(); };
    const resetAnch = document.createElement('button');
    resetAnch.innerHTML = icon('refresh-cw') + 'Tạo lại điểm bám';
    resetAnch.onclick = () => {
      studioStage3d?.rebuildAutoAnchors?.();
      runCmd('resetHangPoints3d');
    };
    viewBtns.append(resetCam, resetAnch);
    secView.append(viewBtns);
    extra.append(secView);
  } else if (obj?.type === 'lion3d' && !locked) {
    // Full Dao-Mai-Lan-V4 Lion Dance Inspector (multi-instance independent!)
    const patchLion = (fields, checkpoint = false) => {
      Object.assign(obj, fields);
      syncStudio3dStage(Date.now());
      renderSceneFrame(performance.now());
      call('patchObject', { id: obj.id, checkpoint, fields }).catch(() => {});
    };
    const triggerManual = (action, extraFields = {}) => {
      const nextSeq = num(obj.manualSeq, 0) + 1;
      patchLion({ ...extraFields, manualSeq: nextSeq, manualAction: action }, false);
    };

    const addLionSlider = (container, key, label, min, max, step, defVal, suffix = '', usePlaceId = false) => {
      const cur = num(obj[key], defVal);
      const row = document.createElement('div');
      row.className = 'field';
      row.innerHTML = `<span>${label}</span><input ${usePlaceId ? `id="lion-r-${key}"` : ''} type="range" min="${min}" max="${max}" step="${step}" value="${cur}"><div class="num"><input ${usePlaceId ? `id="lion-n-${key}"` : ''} type="number" min="${min}" max="${max}" step="${step}" value="${cur}">${suffix}</div>`;
      const [sr, sn] = row.querySelectorAll('input');
      sr.style.setProperty('--v', (100 * (cur - min) / (max - min)) + '%');
      let started = false, lastSent = 0;
      const decimals = step < 0.01 ? 3 : step < 1 ? 2 : 0;
      const commit = (rawV, final) => {
        const val = clamp(decimals ? +Number(rawV).toFixed(decimals) : Math.round(Number(rawV)), min, max);
        const cp = !started; started = !final; sliderBusy = !final;
        obj[key] = val;
        sr.value = sn.value = val;
        sr.style.setProperty('--v', (100 * (val - min) / (max - min)) + '%');
        syncStudio3dStage(Date.now());
        renderSceneFrame(performance.now());
        const now = performance.now();
        if (final || cp || now - lastSent >= 35) {
          lastSent = now;
          call('patchObject', { id: obj.id, checkpoint: cp, fields: { [key]: val } }).catch(() => {});
        }
        if (final && deferredPush) { const nxt = deferredPush; deferredPush = null; applySnapshot(nxt); }
      };
      sr.oninput = () => commit(sr.value, false);
      sr.onchange = () => commit(sr.value, true);
      sn.onchange = () => commit(sn.value === '' ? defVal : sn.value, true);
      sr.ondblclick = sn.ondblclick = () => commit(defVal, true);
      container.append(row);
    };

    // 1. Phối màu lân (8 palettes)
    const dyeSec = document.createElement('div');
    dyeSec.className = 'prop-sec';
    dyeSec.style.borderTop = 'none';
    dyeSec.style.marginTop = '0';
    dyeSec.style.paddingTop = '0';
    const palettes = getLionPalettesList();
    const curPal = num(obj.palette, 0);
    dyeSec.innerHTML = `<div class="ws-row"><span style="font-size:12px;font-weight:700">Phối màu lân</span><span class="ws-muted">${esc(palettes[curPal]?.name || '')}</span></div>`;
    const dyeGrid = document.createElement('div');
    dyeGrid.className = 'lion-dyes';
    for (const p of palettes) {
      const b = document.createElement('button');
      b.className = 'lion-dye-btn' + (p.index === curPal ? ' active' : '');
      b.innerHTML = `<i style="background:linear-gradient(135deg,${p.primary} 0 48%,${p.metal} 48% 60%,${p.middle} 60% 82%,${p.fur} 82%)"></i><span>${esc(p.name)}</span>`;
      b.onclick = () => {
        patchLion({ palette: p.index }, true);
        renderProperties();
        renderLayerList();
      };
      dyeGrid.append(b);
    }
    dyeSec.append(dyeGrid);
    extra.append(ruleShortcut('lions'), dyeSec);

    // 2. Động tác và bài múa (35 clips — exact match with user screenshot #1)
    const actSec = document.createElement('details');
    actSec.className = 'prop-sec';
    actSec.open = true;
    actSec.innerHTML = `<summary>Động tác và bài múa</summary>`;
    const clips = getLionClipsList();
    const clipSel = document.createElement('select');
    clipSel.className = 'prop-select';
    for (const c of clips) {
      const opt = new Option(c.label, String(c.id));
      if (c.id === num(obj.activeClip, 25)) opt.selected = true;
      clipSel.add(opt);
    }
    clipSel.onchange = () => triggerManual('request', { activeClip: Number(clipSel.value) });
    actSec.append(clipSel);

    const cueRow = document.createElement('div');
    cueRow.className = 'lion-cue-row';
    cueRow.innerHTML = `<progress id="lion-cue-prog" max="1" value="0"></progress><span id="lion-cue-text">Sẵn sàng</span>`;
    actSec.append(cueRow);

    const actBtns1 = document.createElement('div');
    actBtns1.className = 'prop-btn-row';
    const bReplay = document.createElement('button'); bReplay.textContent = 'Phát lại';
    bReplay.onclick = () => triggerManual('play', { activeClip: Number(clipSel.value) });
    const bPower36 = document.createElement('button'); bPower36.textContent = 'Múa 36 giây';
    bPower36.onclick = () => { clipSel.value = '25'; triggerManual('request', { activeClip: 25 }); };
    const bResetPose = document.createElement('button'); bResetPose.textContent = 'Về thế nghỉ';
    bResetPose.onclick = () => triggerManual('resetPose', { activeClip: 0 });
    actBtns1.append(bReplay, bPower36, bResetPose);
    actSec.append(actBtns1);

    const actBtns2 = document.createElement('div');
    actBtns2.className = 'prop-btn-row';
    const bReveal = document.createElement('button'); bReveal.className = 'primary'; bReveal.textContent = 'Nhả câu đối';
    bReveal.onclick = () => { clipSel.value = '31'; triggerManual('reveal', { activeClip: 31 }); };
    const bRoll = document.createElement('button'); bRoll.textContent = 'Thu lại';
    bRoll.onclick = () => triggerManual('roll');
    actBtns2.append(bReveal, bRoll);
    actSec.append(actBtns2);

    const loopLbl = document.createElement('label');
    loopLbl.className = 'prop-check';
    loopLbl.innerHTML = `<span>Lặp bài múa</span><input type="checkbox"${obj.loop !== false ? ' checked' : ''}>`;
    loopLbl.querySelector('input').onchange = e => patchLion({ loop: e.target.checked }, true);
    actSec.append(loopLbl);
    addLionSlider(actSec, 'danceSpeed', 'Tốc độ múa', 0, 1.5, 0.05, 1, '×');

    const idleWrap = document.createElement('div');
    idleWrap.className = 'ws-muted';
    idleWrap.textContent = 'Động tác nghỉ sau sự kiện LIVE:';
    const idleSel = document.createElement('select');
    idleSel.className = 'prop-select';
    for (const c of clips) {
      const opt = new Option(c.label, String(c.id));
      if (c.id === num(obj.idleClip, 1)) opt.selected = true;
      idleSel.add(opt);
    }
    idleSel.onchange = () => patchLion({ idleClip: Number(idleSel.value) }, true);
    actSec.append(idleWrap, idleSel);
    extra.append(actSec);

    // 3. Vị trí và kích thước (5 sliders — expanded full 9:16 stage range + canvas 4-corner scale)
    const placeSec = document.createElement('details');
    placeSec.className = 'prop-sec';
    placeSec.open = true;
    placeSec.innerHTML = `<summary>Vị trí và kích thước</summary><div class="prop-stats">Kéo trực tiếp Lân để đổi vị trí · kéo 4 góc trắng để phóng to/thu nhỏ</div>`;
    addLionSlider(placeSec, 'x3d', 'Vị trí ngang', -4.5, 4.5, 0.01, 1.29, '', true);
    addLionSlider(placeSec, 'z3d', 'Trước / sau', -3, 4, 0.01, 2.38, '', true);
    addLionSlider(placeSec, 'y3d', 'Độ cao', -4.2, 6.8, 0.01, 0, '', true);
    addLionSlider(placeSec, 'scale3d', 'Kích thước', 0.08, 1.5, 0.005, 0.282, '', true);
    addLionSlider(placeSec, 'yawDeg', 'Hướng mặt', -180, 180, 1, -20, '°', true);
    extra.append(placeSec);

    // 4. Câu đối tùy chỉnh riêng từng Con Lân
    const cp = {
      preset: 0, line1: 'CHÚC MỪNG NĂM MỚI', line2: '', layout: 0, fontScale: 100,
      bgColor: '#b70919', textColor: '#ffe383', holdSeconds: 3.4, holdOpen: false,
      ...(obj.couplet || {}),
    };
    const cpSec = document.createElement('details');
    cpSec.className = 'prop-sec';
    cpSec.innerHTML = `<summary>Câu đối (Lời chúc trên lụa)</summary>`;

    const presetSel = document.createElement('select');
    presetSel.className = 'prop-select';
    presetSel.add(new Option('Tự nhập lời chúc', ''));
    const greets = getLionGreetingsList();
    greets.forEach((g, idx) => presetSel.add(new Option(idx === 4 ? 'Câu đối hai vế' : g, String(idx))));
    cpSec.append(presetSel);

    const cpGrid = document.createElement('div');
    cpGrid.className = 'couplet-grid';
    const cpInputs = document.createElement('div');
    cpInputs.style.display = 'flex';
    cpInputs.style.flexDirection = 'column';
    cpInputs.style.gap = '6px';
    const ta1 = document.createElement('textarea');
    ta1.className = 'prop-textarea'; ta1.maxLength = 88; ta1.rows = 2; ta1.placeholder = 'Vế thứ nhất (vd: CHÚC MỪNG NĂM MỚI)';
    ta1.value = cp.line1 || '';
    const ta2 = document.createElement('textarea');
    ta2.className = 'prop-textarea'; ta2.maxLength = 88; ta2.rows = 2; ta2.placeholder = 'Vế thứ hai · tùy chọn (trống = 1 cột)';
    ta2.value = cp.line2 || '';
    cpInputs.append(ta1, ta2);

    const prevCanvas = document.createElement('canvas');
    prevCanvas.className = 'couplet-preview';
    cpGrid.append(cpInputs, prevCanvas);
    cpSec.append(cpGrid);

    const paintPrev = () => {
      const lanMod = window.__FGS_3D_V2__?.modules?.['lan-eteru-v4'];
      if (lanMod?.paintCoupletPreview) lanMod.paintCoupletPreview(prevCanvas, cp);
    };
    const commitCouplet = (patchObj, checkpoint = false) => {
      Object.assign(cp, patchObj);
      obj.couplet = { ...cp };
      paintPrev();
      patchLion({ couplet: obj.couplet }, checkpoint);
    };

    presetSel.onchange = () => {
      if (presetSel.value === '') return;
      const idx = Number(presetSel.value);
      const l1 = greets[idx] || greets[0];
      const l2 = idx === 4 ? 'TẾT VỀ PHÚC AN KHANG' : '';
      ta1.value = l1; ta2.value = l2;
      commitCouplet({ preset: idx, line1: l1, line2: l2 }, true);
    };
    ta1.oninput = () => { presetSel.value = ''; commitCouplet({ line1: ta1.value }, false); };
    ta1.onchange = () => commitCouplet({ line1: ta1.value }, true);
    ta2.oninput = () => { presetSel.value = ''; commitCouplet({ line2: ta2.value }, false); };
    ta2.onchange = () => commitCouplet({ line2: ta2.value }, true);

    const laySel = document.createElement('select');
    laySel.className = 'prop-select';
    [['0', 'Mỗi từ một dòng'], ['1', 'Hai từ một dòng'], ['2', 'Theo dòng tự nhập (Enter)']].forEach(([v, t]) => {
      const o = new Option(t, v); if (Number(v) === num(cp.layout, 0)) o.selected = true; laySel.add(o);
    });
    laySel.onchange = () => commitCouplet({ layout: Number(laySel.value) }, true);
    cpSec.append(laySel);

    const fontRow = document.createElement('div');
    fontRow.className = 'field';
    fontRow.innerHTML = `<span>Cỡ chữ</span><input type="range" min="60" max="110" step="1" value="${num(cp.fontScale, 100)}"><div class="num"><input type="number" min="60" max="110" value="${num(cp.fontScale, 100)}">%</div>`;
    const [fr, fn] = fontRow.querySelectorAll('input');
    fr.style.setProperty('--v', (100 * (num(cp.fontScale, 100) - 60) / 50) + '%');
    fr.oninput = () => { fn.value = fr.value; fr.style.setProperty('--v', (100 * (Number(fr.value) - 60) / 50) + '%'); commitCouplet({ fontScale: Number(fr.value) }, false); };
    fr.onchange = fn.onchange = () => { const v = clamp(Math.round(Number(fn.value)), 60, 110); fr.value = fn.value = v; commitCouplet({ fontScale: v }, true); };
    cpSec.append(fontRow);

    const holdRow = document.createElement('div');
    holdRow.className = 'field';
    holdRow.innerHTML = `<span>Thời gian mở</span><input type="range" min="1" max="15" step="0.1" value="${num(cp.holdSeconds, 3.4)}"><div class="num"><input type="number" min="1" max="15" step="0.1" value="${num(cp.holdSeconds, 3.4)}">s</div>`;
    const [hr, hn] = holdRow.querySelectorAll('input');
    hr.style.setProperty('--v', (100 * (num(cp.holdSeconds, 3.4) - 1) / 14) + '%');
    hr.oninput = () => { hn.value = hr.value; hr.style.setProperty('--v', (100 * (Number(hr.value) - 1) / 14) + '%'); commitCouplet({ holdSeconds: Number(hr.value) }, false); };
    hr.onchange = hn.onchange = () => { const v = clamp(+Number(hn.value).toFixed(1), 1, 15); hr.value = hn.value = v; commitCouplet({ holdSeconds: v }, true); };
    cpSec.append(holdRow);

    const colRow = document.createElement('div');
    colRow.className = 'prop-color-row';
    colRow.innerHTML = `<label>Màu lụa <input type="color" value="${esc(cp.bgColor)}"></label><label>Màu chữ <input type="color" value="${esc(cp.textColor)}"></label>`;
    const [cBg, cFg] = colRow.querySelectorAll('input');
    cBg.oninput = () => commitCouplet({ bgColor: cBg.value }, false);
    cBg.onchange = () => commitCouplet({ bgColor: cBg.value }, true);
    cFg.oninput = () => commitCouplet({ textColor: cFg.value }, false);
    cFg.onchange = () => commitCouplet({ textColor: cFg.value }, true);
    cpSec.append(colRow);

    const holdChk = document.createElement('label');
    holdChk.className = 'prop-check';
    holdChk.innerHTML = `<span>Giữ câu đối khi mở hết</span><input type="checkbox"${cp.holdOpen ? ' checked' : ''}>`;
    holdChk.querySelector('input').onchange = e => commitCouplet({ holdOpen: e.target.checked }, true);
    cpSec.append(holdChk);

    const prevBtns = document.createElement('div');
    prevBtns.className = 'prop-btn-row';
    const bHoldOn = document.createElement('button'); bHoldOn.className = 'primary'; bHoldOn.textContent = 'Xem & giữ trên lân';
    bHoldOn.onclick = () => { holdChk.querySelector('input').checked = true; commitCouplet({ holdOpen: true }, false); triggerManual('previewBanner', { activeClip: 31 }); };
    const bHoldOff = document.createElement('button'); bHoldOff.textContent = 'Thu lại';
    bHoldOff.onclick = () => { holdChk.querySelector('input').checked = false; commitCouplet({ holdOpen: false }, false); triggerManual('roll'); };
    prevBtns.append(bHoldOn, bHoldOff);
    cpSec.append(prevBtns);
    extra.append(cpSec);
    paintPrev();

    // 5. Chuyển động nâng cao
    const advSec = document.createElement('details');
    advSec.className = 'prop-sec';
    advSec.innerHTML = `<summary>Chuyển động nâng cao</summary>`;
    addLionSlider(advSec, 'force', 'Biên độ', 0.1, 1.2, 0.05, 1);
    addLionSlider(advSec, 'headPower', 'Biên độ đầu', 0.5, 1.4, 0.05, 1);
    addLionSlider(advSec, 'bounds', 'Phạm vi bước', 0, 2.5, 0.05, 2.1);
    addLionSlider(advSec, 'follow', 'Độ trễ râu & đuôi', 0, 1.5, 0.05, 1);
    for (const [k, lblTxt, defBool] of [
      ['power', 'Tăng lực cho bài cũ', true],
      ['enableUpright', 'Cho phép đứng hai chân', true],
      ['travelMode', 'Di chuyển trên sân', true],
      ['fabric', 'Vải chuyển động', true],
      ['faceCameraOnBanner', 'Quay mặt camera khi mở câu đối', true],
      ['rigDebug', 'Hiện xương (Debug)', false],
    ]) {
      const checked = obj[k] === undefined ? defBool : !!obj[k];
      const l = document.createElement('label');
      l.className = 'prop-check';
      l.innerHTML = `<span>${lblTxt}</span><input type="checkbox"${checked ? ' checked' : ''}>`;
      l.querySelector('input').onchange = e => patchLion({ [k]: e.target.checked }, true);
      advSec.append(l);
    }
    extra.append(advSec);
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
      (obj?.type === 'lion3d' ? '<span class="badge-mini">LÂN 3D</span>' : '') +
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
    if (state.liveTab === 'trees' || state.liveTab === 'lions') {
      return JSON.stringify([state.liveTab, ruleFilter[state.liveTab], state.project.live?.lionRules,
        state.project.live?.heartMilestone, state.tiktok.connected, state.tiktok.connecting, state.tiktok.viewerCount,
        state.project.treeMode, state.project.tree3dId, state.catalog?.gifts?.length,
        (state.project.objects || []).filter(o => o.type === 'lion3d').map(o => [o.id, o.name, o.hidden])]);
    }
    return JSON.stringify({
      p: 'live', tab: state.liveTab, sub: state.configSubTab, season: state.activeSeason,
      treeMode: state.project.treeMode,
      live: state.project.live, hangLen: (state.project.hangPoints || []).length,
      lions: (state.project.objects || []).filter(o => o.type === 'lion3d').map(o => [o.id, o.name, o.hidden]),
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
  if (!force && byId('workspace').contains(document.activeElement) && document.activeElement.matches('input,select,textarea')) return;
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

function liveRangeHtml(key, label, val, min, max, suffix = '', disabled = false) {
  const v = clamp(Math.round(num(val, min)), min, max);
  const pct = (100 * (v - min) / Math.max(1, max - min)).toFixed(1);
  return `<div class="ws-range-row">
    <span>${label}</span>
    <input type="range" data-live-range="${key}" min="${min}" max="${max}" value="${v}" style="--v:${pct}%"${disabled ? ' disabled' : ''}>
    <div class="num"><input type="number" data-live-num="${key}" min="${min}" max="${max}" value="${v}"${disabled ? ' disabled' : ''}>${suffix}</div>
  </div>`;
}

const TREE_3D_EVENT_ACTIONS = [
  ['bloom', 'Cây nở hoa'],
  ['wind_gust', 'Tăng gió mạnh'],
  ['petal_storm', 'Mưa cánh hoa rơi'],
  ['garland_sweep', 'Dây phát sáng thân cây'],
  ['festive_spin', 'Xoay lung linh 3D'],
  ['star_burst', 'Bùng sao lấp lánh'],
];

const POPULAR_GIFT_NAMES = new Set([
  'rose', 'tiktok', 'gg', 'finger heart', 'perfume', 'doughnut', 'hand heart', 'rosa',
  'heart me', 'corgi', 'money gun', 'galaxy', 'lion', 'tiktok universe', 'whale diving',
  'swan', 'confetti', 'fireworks', 'love you', 'ice cream cone', 'logo tiktok',
]);

function isPopularGift(g) {
  const n = String(g?.name || '').trim().toLowerCase();
  const vi = String(g?.vi || '').trim().toLowerCase();
  return POPULAR_GIFT_NAMES.has(n) || POPULAR_GIFT_NAMES.has(vi) || /hoa h[oồ]ng|sư tử|ngân hà|vũ trụ|corgi/i.test(vi);
}

const coupletLabels = {
  '{sender}': '[Người tặng]', '{gift}': '[Tên quà]', '{qty}': '[Số lượng]',
  '{coins}': '[Số xu]', '{hearts}': '[Tổng tim]',
};
function coupletText(text, saving = false) {
  for (const [token, label] of Object.entries(coupletLabels)) {
    text = saving ? text.replaceAll(label, token) : text.replaceAll(token, label);
  }
  return text;
}

const RULE_EVENTS = [
  ['gift_id', 'Chọn quà', 'Khi nhận một trong các quà đã chọn'],
  ['gift_coins', 'Giá trị xu', 'Khi giá trị quà nằm trong khoảng đã đặt'],
  ['gift_combo', 'Combo', 'Khi số quà liên tiếp đạt mức đã đặt'],
  ['gift_any', 'Mọi quà', 'Mỗi khi người xem tặng quà'],
  ['member_join', 'Vào phòng', 'Khi có khán giả mới vào phòng LIVE'],
  ['heart_milestone', 'Mốc tim', 'Khi đạt mốc tim'],
  ['follow', 'Theo dõi', 'Khi có người theo dõi kênh'],
  ['share', 'Chia sẻ', 'Khi người xem chia sẻ LIVE'],
  ['chat_keyword', 'Bình luận', 'Khi bình luận chứa từ khóa'],
];
const ruleFilter = { trees: { event: 'all', q: '', status: 'all' }, lions: { event: 'all', q: '', status: 'all' } };
let giftPickerRefreshHook = null;

function openGiftPickerModal(initialIds, onApply) {
  const dlg = byId('gift-picker-modal');
  if (!dlg) return;
  const picked = new Set((initialIds || []).map(String).filter(Boolean));
  let search = '';
  let coinRange = 'all';
  let sortBy = 'popular';
  let pageLimit = 60;

  const coinRanges = [
    ['all', 'Tất cả mức xu'],
    ['1-10', '1 – 10 xu'],
    ['11-99', '11 – 99 xu'],
    ['100-999', '100 – 999 xu'],
    ['1000-9999', '1k – 9.9k xu'],
    ['10000+', '≥ 10k VIP'],
  ];

  const filterGifts = () => {
    const all = Array.isArray(state.catalog?.gifts) ? state.catalog.gifts : [];
    const q = normText(search).trim();
    let list = all.filter(g => {
      const c = num(g.coins, 0);
      if (coinRange === '1-10' && (c < 1 || c > 10)) return false;
      if (coinRange === '11-99' && (c < 11 || c > 99)) return false;
      if (coinRange === '100-999' && (c < 100 || c > 999)) return false;
      if (coinRange === '1000-9999' && (c < 1000 || c > 9999)) return false;
      if (coinRange === '10000+' && c < 10000) return false;
      if (q && !normText(`${g.vi || ''} ${g.name || ''} ${g.id || ''}`).includes(q)) return false;
      return true;
    });
    if (sortBy === 'popular') {
      list = [...list].sort((a, b) => {
        const pa = picked.has(String(a.id)) ? 2 : isPopularGift(a) ? 1 : 0;
        const pb = picked.has(String(b.id)) ? 2 : isPopularGift(b) ? 1 : 0;
        if (pa !== pb) return pb - pa;
        return num(a.coins, 0) - num(b.coins, 0);
      });
    } else if (sortBy === 'asc') {
      list = [...list].sort((a, b) => num(a.coins, 0) - num(b.coins, 0));
    } else if (sortBy === 'desc') {
      list = [...list].sort((a, b) => num(b.coins, 0) - num(a.coins, 0));
    } else {
      list = [...list].sort((a, b) => String(a.vi || a.name || '').localeCompare(String(b.vi || b.name || ''), 'vi'));
    }
    return list;
  };

  const paintGrid = () => {
    const grid = dlg.querySelector('#gp-grid');
    const info = dlg.querySelector('#gp-info');
    const doneBtn = dlg.querySelector('#gp-done');
    const list = filterGifts();
    const totalAll = (state.catalog?.gifts || []).length;
    const shown = list.slice(0, pageLimit);
    if (info) info.textContent = `Đang hiện ${fmtNum(shown.length)} / ${fmtNum(list.length)} kết quả (Tổng kho: ${fmtNum(totalAll)} quà TikTok)`;
    if (doneBtn) doneBtn.textContent = `Xong (Đã chọn ${picked.size} quà)`;
    if (!grid) return;
    if (!shown.length) {
      grid.innerHTML = '<div class="ws-muted" style="grid-column:1/-1;padding:18px;text-align:center">Không tìm thấy quà phù hợp. Thử đổi từ khóa hoặc nhấn “Tải mới từ TikTok”.</div>';
      return;
    }
    let html = shown.map(g => {
      const gid = String(g.id ?? '');
      const on = picked.has(gid);
      const label = g.vi || g.name || ('Quà #' + gid);
      const img = resolveAssetUrl(g.src || '');
      return `<button type="button" class="gp-card${on ? ' picked' : ''}" data-gid="${esc(gid)}">
        ${img ? `<img src="${esc(img)}" alt="" loading="lazy">` : ''}
        <div class="gp-meta"><b>${esc(label)}</b><span>${fmtNum(g.coins)} xu</span><small>#${esc(gid)}</small></div>
      </button>`;
    }).join('');
    if (list.length > shown.length) {
      const rem = list.length - shown.length;
      html += `<button type="button" id="gp-more" class="primary" style="grid-column:1/-1;min-height:36px">Tải thêm ${Math.min(80, rem)} quà nữa (còn ${fmtNum(rem)} quà)</button>`;
    }
    grid.innerHTML = html;
    grid.querySelectorAll('.gp-card').forEach(btn => {
      btn.onclick = () => {
        const gid = btn.dataset.gid;
        if (picked.has(gid)) picked.delete(gid);
        else picked.add(gid);
        btn.classList.toggle('picked', picked.has(gid));
        if (doneBtn) doneBtn.textContent = `Xong (Đã chọn ${picked.size} quà)`;
      };
    });
    const moreBtn = grid.querySelector('#gp-more');
    if (moreBtn) {
      moreBtn.onclick = () => { pageLimit += 80; paintGrid(); };
    }
  };

  dlg.innerHTML = `
    <div class="ws-row">
      <h2>${icon('sparkles')} Kho Quà TikTok LIVE</h2>
      <button type="button" id="gp-sync" class="primary">${icon('refresh-cw')} Tải mới từ TikTok</button>
    </div>
    <div class="gp-controls">
      <div class="rules-search" style="flex:1"><i style="display:flex">${icon('search')}</i><input id="gp-search" type="search" placeholder="Tìm tên tiếng Việt, tiếng Anh hoặc mã ID quà (vd: Rose, Hoa hồng, Galaxy, 5655)…"></div>
      <select id="gp-sort" class="ws-select" style="width:155px">
        <option value="popular">Phổ biến trước</option>
        <option value="asc">Giá xu tăng dần</option>
        <option value="desc">Giá xu giảm dần</option>
        <option value="az">Tên A → Z</option>
      </select>
    </div>
    <div class="gp-coins">${coinRanges.map(([k, l]) => `<button type="button" data-cr="${k}" class="${k === coinRange ? 'active' : ''}">${l}</button>`).join('')}</div>
    <div id="gp-grid" class="gp-grid"></div>
    <div class="gp-foot">
      <span id="gp-info" class="ws-muted"></span>
      <div class="ws-row-wrap">
        <button type="button" id="gp-clear">Bỏ chọn hết</button>
        <button type="button" id="gp-cancel">Hủy</button>
        <button type="button" id="gp-done" class="primary">Xong</button>
      </div>
    </div>`;

  dlg.querySelector('#gp-search').oninput = e => { search = e.target.value; pageLimit = 60; paintGrid(); };
  dlg.querySelector('#gp-sort').onchange = e => { sortBy = e.target.value; pageLimit = 60; paintGrid(); };
  dlg.querySelectorAll('[data-cr]').forEach(btn => {
    btn.onclick = () => {
      coinRange = btn.dataset.cr;
      pageLimit = 60;
      dlg.querySelectorAll('[data-cr]').forEach(b => b.classList.toggle('active', b.dataset.cr === coinRange));
      paintGrid();
    };
  });
  dlg.querySelector('#gp-sync').onclick = () => runCmd('refreshTikTokGifts');
  dlg.querySelector('#gp-clear').onclick = () => { picked.clear(); paintGrid(); };
  dlg.querySelector('#gp-cancel').onclick = () => { giftPickerRefreshHook = null; dlg.close(); };
  dlg.querySelector('#gp-done').onclick = () => { giftPickerRefreshHook = null; dlg.close(); onApply([...picked]); };
  dlg.onclose = () => { giftPickerRefreshHook = null; };
  giftPickerRefreshHook = () => { if (dlg.open) paintGrid(); };

  paintGrid();
  if (!dlg.open) dlg.showModal();
  dlg.querySelector('#gp-search')?.focus();
}

function openRuleModal(initialRule, isTree, onSave) {
  const dlg = byId('rule-modal');
  if (!dlg) return;
  const draft = JSON.parse(JSON.stringify(initialRule));
  draft.trigger = draft.trigger || { type: 'gift_id', giftIds: [], minCoins: 100, maxCoins: 0, minCombo: 5, everyN: 1, memberFilter: '', keyword: '' };
  draft.target = draft.target || { mode: 'all', lionIds: [] };
  draft.action = draft.action || { lionEnabled: !isTree, clip: 10, repeat: 1, treeActions: isTree ? ['bloom'] : [], treeDurationSec: 8, windStrength: 2.0, petalDensity: 60, coupletOverride: { enabled: false, line1: 'CẢM ƠN\n{sender}', line2: '', holdSeconds: 4.5 } };
  draft.action.lionEnabled = !isTree;
  draft.policy = draft.policy || { interrupt: 'higher_priority', cooldownMs: 3000, returnToIdle: true };

  const lionsOnStage = (state.project.objects || []).filter(o => o.type === 'lion3d');
  const clips = getLionClipsList();
  const interruptTypes = [
    ['higher_priority', 'Ưu tiên cao cắt ngang'],
    ['queue', 'Xếp hàng chờ (tối đa 8)'],
    ['immediate', 'Diễn ngay lập tức'],
    ['drop_if_busy', 'Bỏ qua nếu Lân đang bận'],
  ];

  const renderDlg = () => {
    const trig = draft.trigger;
    const act = draft.action;
    const targ = draft.target;
    const pol = draft.policy;
    const cpOvr = act.coupletOverride || (act.coupletOverride = { enabled: false, line1: 'CẢM ƠN\n{sender}', line2: '', holdSeconds: 4.5 });
    const tType = trig.type || 'gift_id';
    const giftsCatalog = Array.isArray(state.catalog?.gifts) ? state.catalog.gifts : [];
    const giftById = new Map(giftsCatalog.map(g => [String(g.id), g]));
    const rawIds = Array.isArray(trig.giftIds) ? trig.giftIds.map(String).filter(Boolean) : [];
    const treeSet = new Set(Array.isArray(act.treeActions) ? act.treeActions : []);
    const selLionIds = new Set((targ.lionIds || []).map(Number));

    let trigHtml = '';
    if (tType === 'gift_id') {
      const tagsHtml = rawIds.length
        ? rawIds.map(gid => {
            const g = giftById.get(gid);
            const gLabel = g ? `${g.vi || g.name} (${fmtNum(g.coins)} xu)` : `#${gid}`;
            const gImg = g?.src ? resolveAssetUrl(g.src) : '';
            return `<span class="gift-tag">${gImg ? `<img src="${esc(gImg)}" alt="">` : ''}<span>${esc(gLabel)}</span><button type="button" data-rm-gid="${esc(gid)}">×</button></span>`;
          }).join('')
        : '<div class="ws-muted">Chưa chọn quà nào. Bấm nút bên dưới để chọn từ toàn bộ kho quà TikTok.</div>';
      trigHtml = `
        <div class="gift-tags">${tagsHtml}</div>
        <div class="ws-row-wrap">
          <button type="button" id="rm-pick-gifts" class="primary">${icon('sparkles')} Chọn quà từ kho TikTok (${fmtNum(giftsCatalog.length)} quà)</button>
        </div>
        <label class="rule-field">Hoặc nhập nhanh mã ID quà (ngăn bởi dấu phẩy)
          <input class="tt-text-input" id="rm-gift-ids" value="${esc(rawIds.join(', '))}" placeholder="vd: 5655, 5269, 11046">
        </label>`;
    } else if (tType === 'gift_coins') {
      trigHtml = `<div class="rule-grid-2">
        <label class="rule-field">Xu tối thiểu<input class="ws-input" type="number" min="0" id="rm-min-coins" value="${num(trig.minCoins, 1)}"></label>
        <label class="rule-field">Xu tối đa (0 = không giới hạn)<input class="ws-input" type="number" min="0" id="rm-max-coins" value="${num(trig.maxCoins, 0)}"></label>
      </div>`;
    } else if (tType === 'gift_combo') {
      trigHtml = `<label class="rule-field">Số combo tối thiểu (≥)<input class="ws-input" type="number" min="1" id="rm-min-combo" value="${num(trig.minCombo, 5)}"></label>`;
    } else if (tType === 'member_join') {
      trigHtml = `<div class="rule-grid-2">
        <label class="rule-field">Mỗi N người vào phòng (chống spam)<input class="ws-input" type="number" min="1" max="500" id="rm-every-n" value="${num(trig.everyN, 1)}"></label>
        <label class="rule-field">Lọc tên VIP (trống = tất cả)<input class="tt-text-input" id="rm-member-filter" value="${esc(trig.memberFilter || '')}" placeholder="vd: minh_anh, vip1"></label>
      </div>
      <div class="ws-muted">Khuyên đặt thời gian chờ 5–10 giây (hoặc mỗi 3–5 lượt vào) nếu phòng đông khán giả.</div>`;
    } else if (tType === 'chat_keyword') {
      trigHtml = `<label class="rule-field">Từ khóa trong bình luận<input class="tt-text-input" id="rm-keyword" value="${esc(trig.keyword || '')}" placeholder="vd: nở hoa, múa lân, chúc tết"></label>`;
    } else if (tType === 'heart_milestone') {
      trigHtml = `<div class="ws-muted">Tự động kích hoạt mỗi khi đạt bội số mốc tim hiện tại (${fmtNum(state.project.live?.heartMilestone || 10000)} tim).</div>`;
    } else {
      trigHtml = `<div class="ws-muted">${esc(RULE_EVENTS.find(([k]) => k === tType)?.[2] || '')}</div>`;
    }

    const actionHtml = isTree
      ? `<div class="rule-box">
          <div class="rule-box-title"><span>2. Hiệu ứng trên Cây 3D</span><span class="ws-muted">Đã chọn ${treeSet.size}</span></div>
          <div class="tree-fx-chips">
            ${TREE_3D_EVENT_ACTIONS.map(([fxId, fxLabel]) => `<label class="tree-fx-chip${treeSet.has(fxId) ? ' on' : ''}"><input type="checkbox" data-rm-tfx="${fxId}"${treeSet.has(fxId) ? ' checked' : ''}><span>${esc(fxLabel)}</span></label>`).join('')}
          </div>
          <div class="rule-grid-2">
            <label class="rule-field">Thời lượng (3–30 giây)<input class="ws-input" type="number" min="3" max="30" id="rm-tdur" value="${num(act.treeDurationSec, 8)}"></label>
            ${treeSet.has('wind_gust') ? `<label class="rule-field">Cường độ gió (0.8–2.5×)<input class="ws-input" type="number" min="0.8" max="2.5" step="0.1" id="rm-wind" value="${num(act.windStrength, 2.0)}"></label>` : '<div></div>'}
            ${treeSet.has('petal_storm') ? `<label class="rule-field">Mật độ cánh rơi (16–64)<input class="ws-input" type="number" min="16" max="64" step="2" id="rm-petal" value="${num(act.petalDensity, 60)}"></label>` : ''}
          </div>
        </div>`
      : `<div class="rule-box">
          <div class="rule-box-title"><span>2. Bài múa &amp; Điều khiển Con Lân 3D</span></div>
          <div class="rule-grid-2">
            <label class="rule-field">Con Lân thực hiện
              <select class="ws-select" id="rm-tmode">
                <option value="all"${(targ.mode || 'all') === 'all' ? ' selected' : ''}>Tất cả Lân đang hiện</option>
                <option value="round_robin"${targ.mode === 'round_robin' ? ' selected' : ''}>Luân phiên từng con</option>
                <option value="specific"${targ.mode === 'specific' ? ' selected' : ''}>Chọn con cụ thể</option>
              </select>
            </label>
            <label class="rule-field">Động tác / Bài múa
              <select class="ws-select" id="rm-clip">${clips.map(c => `<option value="${c.id}"${c.id === num(act.clip, 25) ? ' selected' : ''}>${esc(c.label)}</option>`).join('')}</select>
            </label>
            <label class="rule-field">Số lần diễn (1–5)<input class="ws-input" type="number" min="1" max="5" id="rm-rep" value="${num(act.repeat, 1)}"></label>
            <label class="rule-field">Khi Lân đang bận
              <select class="ws-select" id="rm-int">${interruptTypes.map(([k, l]) => `<option value="${k}"${k === (pol.interrupt || 'higher_priority') ? ' selected' : ''}>${l}</option>`).join('')}</select>
            </label>
          </div>
          ${targ.mode === 'specific' ? `<div class="rule-lions-pick">${lionsOnStage.length ? lionsOnStage.map(l => `<label><input type="checkbox" data-rm-lion="${l.id}"${selLionIds.has(l.id) ? ' checked' : ''}>${esc(l.name || 'Lân #' + l.id)}</label>`).join('') : '<span class="ws-muted">Chưa có Lân 3D trên sân khấu.</span>'}</div>` : ''}
        </div>
        <div class="rule-box">
          <label class="switch"><span>Dùng câu đối động cho luật này</span><input type="checkbox" id="rm-cp-on"${cpOvr.enabled ? ' checked' : ''}><span class="track"></span></label>
          ${cpOvr.enabled ? `<div class="rule-grid-2">
            <label class="rule-field">Vế thứ nhất<textarea class="prop-textarea" rows="2" maxlength="88" id="rm-cp1">${esc(coupletText(cpOvr.line1 ?? (tType === 'member_join' ? 'CHÀO MỪNG\n{sender}' : 'CẢM ƠN\n{sender}')))}</textarea></label>
            <label class="rule-field">Vế thứ hai (tùy chọn)<textarea class="prop-textarea" rows="2" maxlength="88" id="rm-cp2">${esc(coupletText(cpOvr.line2 || ''))}</textarea></label>
          </div>
          <label class="rule-field">Giữ câu đối (giây)<input class="ws-input" type="number" min="1" max="15" step="0.5" id="rm-cphold" value="${num(cpOvr.holdSeconds, 5)}"></label>
          <div class="ws-muted">Nhãn tự điền: ${Object.values(coupletLabels).join(' · ')}</div>` : ''}
        </div>`;

    dlg.innerHTML = `
      <div class="ws-row">
        <h2>${icon(isTree ? 'trees' : 'crown')} ${isTree ? 'Chỉnh sửa luật Cây 3D' : 'Chỉnh sửa luật Con Lân 3D'}</h2>
        <label class="switch" style="width:auto;gap:8px"><span>Bật luật</span><input type="checkbox" id="rm-enabled"${draft.enabled !== false ? ' checked' : ''}><span class="track"></span></label>
      </div>
      <div class="rule-dialog-body">
        <div class="rule-dialog-col">
          <div class="rule-box">
            <div class="rule-box-title"><span>1. Sự kiện TikTok kích hoạt</span></div>
            <label class="rule-field">Tên luật<input class="tt-text-input" id="rm-name" value="${esc(draft.name || '')}" placeholder="Đặt tên dễ nhớ…"></label>
            <label class="rule-field">Loại sự kiện
              <select class="ws-select" id="rm-type">${RULE_EVENTS.map(([k, l]) => `<option value="${k}"${k === tType ? ' selected' : ''}>${l}</option>`).join('')}</select>
            </label>
            ${trigHtml}
          </div>
          <div class="rule-box">
            <div class="rule-box-title"><span>3. Ưu tiên &amp; Chống lặp</span></div>
            <div class="rule-grid-2">
              <label class="rule-field">Độ ưu tiên (1–100)<input class="ws-input" type="number" min="1" max="100" id="rm-prio" value="${num(draft.priority, 50)}"></label>
              <label class="rule-field">Thời gian chờ (giây)<input class="ws-input" type="number" min="0" max="120" id="rm-cool" value="${Math.round(num(pol.cooldownMs, 2000) / 1000)}"></label>
            </div>
          </div>
        </div>
        <div class="rule-dialog-col">${actionHtml}</div>
      </div>
      <div class="gp-foot">
        <span class="ws-muted">Đồng bộ tức thì lên sân khấu xem trước &amp; OBS</span>
        <div class="ws-row-wrap">
          <button type="button" id="rm-cancel">Hủy</button>
          <button type="button" id="rm-save-test">${icon('wand-sparkles')} Lưu &amp; Thử ngay</button>
          <button type="button" id="rm-save" class="primary">${icon('save')} Lưu luật</button>
        </div>
      </div>`;

    const syncInputsToDraft = () => {
      draft.enabled = dlg.querySelector('#rm-enabled').checked;
      draft.name = dlg.querySelector('#rm-name').value.trim() || (RULE_EVENTS.find(([k]) => k === draft.trigger.type)?.[1] || 'Luật mới');
      draft.priority = clamp(Math.round(Number(dlg.querySelector('#rm-prio').value) || 50), 1, 100);
      draft.policy.cooldownMs = Math.max(0, Math.round(Number(dlg.querySelector('#rm-cool').value) || 0)) * 1000;
      const gIdsInp = dlg.querySelector('#rm-gift-ids');
      if (gIdsInp) draft.trigger.giftIds = gIdsInp.value.split(',').map(s => s.trim()).filter(Boolean);
      const minC = dlg.querySelector('#rm-min-coins'); if (minC) draft.trigger.minCoins = Math.max(0, Math.round(Number(minC.value) || 0));
      const maxC = dlg.querySelector('#rm-max-coins'); if (maxC) draft.trigger.maxCoins = Math.max(0, Math.round(Number(maxC.value) || 0));
      const minCb = dlg.querySelector('#rm-min-combo'); if (minCb) draft.trigger.minCombo = Math.max(1, Math.round(Number(minCb.value) || 1));
      const evN = dlg.querySelector('#rm-every-n'); if (evN) draft.trigger.everyN = clamp(Math.round(Number(evN.value) || 1), 1, 500);
      const mFilt = dlg.querySelector('#rm-member-filter'); if (mFilt) draft.trigger.memberFilter = mFilt.value.trim();
      const kw = dlg.querySelector('#rm-keyword'); if (kw) draft.trigger.keyword = kw.value.trim();
      if (isTree) {
        draft.action.treeActions = [...dlg.querySelectorAll('[data-rm-tfx]:checked')].map(el => el.dataset.rmTfx);
        const td = dlg.querySelector('#rm-tdur'); if (td) draft.action.treeDurationSec = clamp(Math.round(Number(td.value) || 8), 3, 30);
        const wsInp = dlg.querySelector('#rm-wind'); if (wsInp) draft.action.windStrength = clamp(Number(wsInp.value) || 2.0, 0.8, 2.5);
        const pdInp = dlg.querySelector('#rm-petal'); if (pdInp) draft.action.petalDensity = clamp(Math.round(Number(pdInp.value) || 60), 16, 64);
      } else {
        const tm = dlg.querySelector('#rm-tmode'); if (tm) draft.target.mode = tm.value;
        const cl = dlg.querySelector('#rm-clip'); if (cl) draft.action.clip = Number(cl.value) || 25;
        const rp = dlg.querySelector('#rm-rep'); if (rp) draft.action.repeat = clamp(Math.round(Number(rp.value) || 1), 1, 5);
        const it = dlg.querySelector('#rm-int'); if (it) draft.policy.interrupt = it.value;
        if (draft.target.mode === 'specific') {
          draft.target.lionIds = [...dlg.querySelectorAll('[data-rm-lion]:checked')].map(el => Number(el.dataset.rmLion));
        }
        const cpOn = dlg.querySelector('#rm-cp-on');
        if (cpOn) {
          draft.action.coupletOverride.enabled = cpOn.checked;
          if (cpOn.checked) {
            const c1 = dlg.querySelector('#rm-cp1'); if (c1) draft.action.coupletOverride.line1 = coupletText(c1.value, true);
            const c2 = dlg.querySelector('#rm-cp2'); if (c2) draft.action.coupletOverride.line2 = coupletText(c2.value, true);
            const ch = dlg.querySelector('#rm-cphold'); if (ch) draft.action.coupletOverride.holdSeconds = clamp(Number(ch.value) || 5, 1, 15);
          }
        }
      }
    };

    dlg.querySelector('#rm-type').onchange = e => {
      syncInputsToDraft();
      draft.trigger.type = e.target.value;
      if (draft.trigger.type === 'member_join' && !isTree && !draft.action.coupletOverride.line1) {
        draft.action.coupletOverride.line1 = 'CHÀO MỪNG\n{sender}';
      }
      renderDlg();
    };
    const pickBtn = dlg.querySelector('#rm-pick-gifts');
    if (pickBtn) {
      pickBtn.onclick = () => {
        syncInputsToDraft();
        openGiftPickerModal(draft.trigger.giftIds || [], nextIds => {
          draft.trigger.giftIds = nextIds;
          renderDlg();
        });
      };
    }
    dlg.querySelectorAll('[data-rm-gid]').forEach(btn => {
      btn.onclick = () => {
        syncInputsToDraft();
        draft.trigger.giftIds = (draft.trigger.giftIds || []).filter(x => String(x) !== btn.dataset.rmGid);
        renderDlg();
      };
    });
    dlg.querySelectorAll('[data-rm-tfx]').forEach(chk => {
      chk.onchange = () => { syncInputsToDraft(); renderDlg(); };
    });
    const tmSel = dlg.querySelector('#rm-tmode');
    if (tmSel) tmSel.onchange = () => { syncInputsToDraft(); renderDlg(); };
    const cpChk = dlg.querySelector('#rm-cp-on');
    if (cpChk) cpChk.onchange = () => { syncInputsToDraft(); renderDlg(); };

    dlg.querySelector('#rm-cancel').onclick = () => dlg.close();
    dlg.querySelector('#rm-save').onclick = () => { syncInputsToDraft(); dlg.close(); onSave(draft, false); };
    dlg.querySelector('#rm-save-test').onclick = () => { syncInputsToDraft(); dlg.close(); onSave(draft, true); };
  };

  renderDlg();
  if (!dlg.open) dlg.showModal();
}

function openScenarioModal(initialScope = 'all') {
  const dlg = byId('scenario-modal');
  if (!dlg) return;
  const packs = Array.isArray(state.scenarioPacks) ? state.scenarioPacks : [];
  let scopeTab = ['all', 'combo', 'trees', 'lions'].includes(initialScope) ? initialScope : 'all';
  let applyMode = 'replace';
  let setupStage = true;

  const paint = () => {
    const visible = packs.filter(p => {
      if (scopeTab === 'all') return true;
      if (scopeTab === 'trees') return p.scope === 'trees' || p.scope === 'combo';
      if (scopeTab === 'lions') return p.scope === 'lions' || p.scope === 'combo';
      return p.scope === scopeTab;
    });
    const scopeLabel = s => s === 'combo' ? 'Trọn bộ Cây + Lân' : s === 'trees' ? 'Cây 3D' : 'Con Lân 3D';
    const cardsHtml = visible.map(p => `
      <div class="sc-card${p.recommended ? ' rec' : ''}${p.scope === 'combo' ? ' span-2' : ''}">
        <div class="sc-card-head">
          <span class="sc-badge ${esc(p.scope)}">${scopeLabel(p.scope)}</span>
          ${p.recommended ? '<span class="sc-badge rec">★ Khuyên dùng</span>' : ''}
          <span class="ws-muted" style="margin-left:auto">${fmtNum(p.count)} luật sẵn</span>
        </div>
        <h3 class="sc-card-title">${esc(p.title)}</h3>
        <p class="sc-card-desc">${esc(p.desc)}</p>
        <div class="sc-tags">${(p.tags || []).map(t => `<span>${esc(t)}</span>`).join('')}</div>
        <div class="sc-card-foot">
          <span class="ws-muted">Tự động lưu lại sau khi áp dụng</span>
          <button type="button" class="primary" data-sc-apply="${esc(p.id)}">${icon('wand-sparkles')} Áp dụng ngay</button>
        </div>
      </div>`).join('');

    dlg.innerHTML = `
      <div class="ws-row">
        <h2>${icon('wand-sparkles')} Thư viện Kịch bản sẵn (Bấm là dùng ngay)</h2>
        <button type="button" id="sc-close">Đóng</button>
      </div>
      <div class="sc-tabs">
        <button type="button" data-sc-tab="all" class="${scopeTab === 'all' ? 'active' : ''}">Tất cả (${packs.length})</button>
        <button type="button" data-sc-tab="combo" class="${scopeTab === 'combo' ? 'active' : ''}">Trọn bộ Cây + Lân</button>
        <button type="button" data-sc-tab="trees" class="${scopeTab === 'trees' ? 'active' : ''}">Kịch bản Cây 3D</button>
        <button type="button" data-sc-tab="lions" class="${scopeTab === 'lions' ? 'active' : ''}">Kịch bản Con Lân 3D</button>
      </div>
      <div class="sc-bar">
        <div class="ws-row-wrap">
          <span class="ws-muted">Cách áp dụng:</span>
          <select id="sc-mode" class="ws-select" style="width:230px">
            <option value="replace"${applyMode === 'replace' ? ' selected' : ''}>Thay thế luật trong nhóm này (gọn)</option>
            <option value="merge"${applyMode === 'merge' ? ' selected' : ''}>Gộp thêm vào luật đang có</option>
          </select>
        </div>
        <label class="sc-check">
          <input type="checkbox" id="sc-stage"${setupStage ? ' checked' : ''}>
          <span>Tự đặt Cây 3D &amp; Lân 3D lên sân khấu nếu chưa có</span>
        </label>
      </div>
      <div class="sc-grid">${cardsHtml || '<div class="ws-muted">Không có kịch bản phù hợp.</div>'}</div>`;

    dlg.querySelector('#sc-close').onclick = () => dlg.close();
    dlg.querySelector('#sc-mode').onchange = e => { applyMode = e.target.value; };
    dlg.querySelector('#sc-stage').onchange = e => { setupStage = e.target.checked; };
    dlg.querySelectorAll('[data-sc-tab]').forEach(btn => {
      btn.onclick = () => { scopeTab = btn.dataset.scTab; paint(); };
    });
    dlg.querySelectorAll('[data-sc-apply]').forEach(btn => {
      btn.onclick = async () => {
        const packId = btn.dataset.scApply;
        dlg.close();
        await runCmd('applyScenarioPack', { packId, mode: applyMode, setupStage });
      };
    });
  };

  paint();
  if (!dlg.open) dlg.showModal();
}

function renderLiveWorkspace(ws) {
  const ruleTab = state.liveTab === 'trees' || state.liveTab === 'lions';
  const isTree = state.liveTab === 'trees';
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
  const activeSignUrl = draftTtSignUrl ?? tt.signUrl ?? '';
  const activeTargetIdc = draftTtTargetIdc !== null ? draftTtTargetIdc : (tt.ttTargetIdc || 'useast5');
  const isBusy = tt.connected || tt.connecting;

  let subNav = '';
  let body = '';
  if (state.liveTab === 'overview') {
    const latest = (cfg.history || [])[0];
    const recentChips = Array.isArray(tt.recentUsernames) && tt.recentUsernames.length
      ? `<div class="tt-chips"><span class="ws-muted">Gần đây:</span>${tt.recentUsernames.map(u => `<button type="button" class="tt-chip" data-tt-pick="${esc(u)}">@${esc(u)}</button>`).join('')}</div>`
      : '';
    body = `
      <div class="ws-card">
        <div class="ws-row">
          <h3>${icon('radio')} Kết nối TikTok LIVE</h3>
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
        <div class="ws-muted"${tt.connected ? ' style="color:var(--cyan)"' : ''}>${esc(displayMessage(tt.status, 'Không thể kết nối TikTok LIVE. Hãy kiểm tra kênh và thử lại.') || 'Nhập @username kênh đang phát TikTok LIVE để nhận quà, lượt tim và khán giả vào phòng.')}</div>
        ${tt.error ? `<div class="tt-err">${esc(tt.error)}</div>` : ''}
        <details>
          <summary>Cài đặt kết nối nâng cao</summary>
          <div style="display:flex;flex-direction:column;gap:6px;margin-top:6px">
            <div class="ws-muted">Mã kết nối: <b>${tt.hasApiKey ? 'Đã lưu' : 'Dùng mặc định'}</b></div>
            <div class="ws-row-wrap">
              <input id="tt-apikey" class="tt-text-input" style="flex:1" type="password" placeholder="${tt.hasApiKey ? 'Nhập mã kết nối mới để thay đổi…' : 'Nhập mã kết nối (tùy chọn)…'}" value="${esc(draftTtApiKey)}">
              ${tt.hasApiKey ? '<button id="tt-clear-key" type="button">Xóa mã</button>' : ''}
            </div>
            <input id="tt-signurl" class="tt-text-input" type="text" placeholder="Địa chỉ kết nối tùy chỉnh (tùy chọn)" value="${esc(activeSignUrl === 'https://api.eulerstream.com' ? '' : activeSignUrl)}">
            <div class="ws-muted">Phiên đăng nhập TikTok: <b>${tt.hasSession ? 'Đã lưu' : 'Chưa đặt'}</b></div>
            <div class="ws-row-wrap">
              <input id="tt-sessionid" class="tt-text-input" style="flex:1" type="password" placeholder="${tt.hasSession ? 'Nhập mã phiên mới để thay đổi…' : 'Mã phiên TikTok (tùy chọn)…'}" value="${esc(draftTtSessionId)}">
              <input id="tt-idc" class="tt-text-input" style="width:110px" type="text" placeholder="useast5" title="Khu vực kết nối" value="${esc(activeTargetIdc)}">
              ${tt.hasSession ? '<button id="tt-clear-session" type="button">Xóa phiên</button>' : ''}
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
        <div class="ws-row">
          <h3>${icon('sparkles')} Thử quà và kịch bản 3D nhanh</h3>
          <div class="ws-row-wrap">
            <button id="open-scenarios-ov" class="primary">${icon('wand-sparkles')} Kịch bản sẵn (Cây + Lân)</button>
            <button id="sync-tt-gifts">${icon('refresh-cw')} Đồng bộ quà (${fmtNum((state.catalog?.gifts || []).length)})</button>
            <button data-ltab="trees">${icon('trees')} Cây 3D</button>
            <button data-ltab="lions">${icon('crown')} Lân múa</button>
          </div>
        </div>
        <div class="ws-muted">Xem trước quà treo, dây mềm, combo và hiệu ứng mốc tim trực tiếp trên khung 9:16 và OBS.</div>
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
    const sub = state.configSubTab || 'hang';
    subNav = `
      <div class="cfg-subtabs">
        <button class="${sub === 'hang' ? 'active' : ''}" data-csub="hang">${icon('sparkles')} Treo quà &amp; Điểm bám</button>
        <button class="${sub === 'display' ? 'active' : ''}" data-csub="display">${icon('expand')} Kích thước &amp; Dây treo</button>
        <button class="${sub === 'hearts' ? 'active' : ''}" data-csub="hearts">${icon('star')} Mốc Tim &amp; Quà xu</button>
      </div>`;

    if (sub === 'hang') {
      const mode = cfg.mode || 'group';
      const maxHint = isTree3d()
        ? 'Đang dùng điểm bám 3D tự động dọc cành cây 3D (ẩn trên OBS). Đặt tối đa = 0 để không giới hạn.'
        : `Đang có ${hangCount} nốt bám trên ảnh (ẩn trên OBS). Đặt tối đa = 0 để không giới hạn.`;
      body = `
        <div class="ws-grid-2">
          <div class="ws-card">
            <h3>${icon('sparkles')} Treo quà tự động</h3>
            ${liveToggleHtml('enabled', 'Nhận sự kiện', cfg.enabled !== false)}
            ${liveToggleHtml('auto', 'Tự treo quà lên cây', cfg.auto !== false)}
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
        </div>`;
    } else if (sub === 'display') {
      body = `
        <div class="ws-grid-2">
          <div class="ws-card">
            <h3>${icon('expand')} Kích thước quà treo trên cây</h3>
            ${liveRangeHtml('globalScale', 'Kích thước chung', cfg.globalScale ?? 100, 20, 300, '%')}
            ${liveRangeHtml('maxGiftSize', 'Cỡ tối đa', cfg.maxGiftSize ?? 260, 40, 500, 'px')}
            ${liveToggleHtml('tier', 'Tăng cỡ theo giá trị xu quà', cfg.tier !== false)}
            <div class="ws-muted">Bạn cũng có thể bấm trực tiếp từng quà đang treo trên cây rồi kéo 4 góc hoặc thanh Kích thước để chỉnh riêng từng quà mà không tuột dây móc.</div>
          </div>
          <div class="ws-card">
            <h3>${icon('magnet')} Dây treo mềm &amp; Đung đưa</h3>
            ${liveRangeHtml('cord', 'Độ dài dây mềm', cfg.cord ?? 65, 0, 200, '%')}
            ${liveToggleHtml('swing', 'Đung đưa mềm theo gió', cfg.swing !== false)}
            ${liveRangeHtml('swingSpeed', 'Tốc độ lắc', cfg.swingSpeed ?? 100, 0, 300, '%', cfg.swing === false)}
            ${liveRangeHtml('swingIntensity', 'Độ mềm & biên độ', cfg.swingIntensity ?? 100, 0, 200, '%', cfg.swing === false)}
          </div>
          <div class="ws-card ws-span-2">
            <h3>${icon('refresh-cw')} Thời gian hiển thị &amp; Quà dưới sàn</h3>
            <div class="ws-grid-2">
              <div style="display:flex;flex-direction:column;gap:8px">
                ${liveToggleHtml('decay', 'Thu nhỏ và hết hạn', cfg.decay === true)}
                ${liveNumHtml('ttl', 'Hiển thị trong', cfg.ttl, 5, 3600, 'giây', cfg.decay !== true)}
              </div>
              <div style="display:flex;flex-direction:column;gap:8px">
                ${liveToggleHtml('drop', 'Hạ xuống sàn sau 60 giây', cfg.drop === true)}
                ${liveNumHtml('dropScale', 'Cỡ quà dưới sàn', cfg.dropScale, 20, 100, '%', cfg.drop !== true)}
              </div>
            </div>
          </div>
        </div>`;
    } else {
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
      body = `
        <div class="ws-card">
          <div class="ws-row">
            <h3>${icon('star')} Mốc tim &amp; Hiệu ứng</h3>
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
              <div class="ws-muted">Tự động chạy ngay khi đạt bội số mốc tim và đồng bộ trực tiếp sang OBS.</div>
            </div>
            <div class="fx-opt-list">${heartFxHtml}</div>
          </div>
        </div>
        <div class="ws-card">
          <h3>${icon('sparkles')} Hiệu ứng bùng sao theo giá trị xu quà</h3>
          <div class="ws-grid-2">
            ${liveToggleHtml('fx100', 'Bùng sao quà từ 100 xu', cfg.fx100 !== false)}
            ${liveToggleHtml('fx1000', 'Bùng sao quà trên 1.000 xu', cfg.fx1000 !== false)}
          </div>
        </div>`;
    }
  } else if (ruleTab) {
    const rules = Array.isArray(cfg.lionRules) ? cfg.lionRules : [];
    const rf = ruleFilter[state.liveTab];
    const tabRules = [];
    const counts = { all: 0 };
    for (const [k] of RULE_EVENTS) counts[k] = 0;
    rules.forEach((r, idx) => {
      if ((r.action?.lionEnabled === false) !== isTree) return;
      counts.all += 1;
      const t = r.trigger?.type || 'gift_id';
      if (counts[t] !== undefined) counts[t] += 1;
      tabRules.push({ r, idx });
    });

    const giftsCatalog = Array.isArray(state.catalog?.gifts) ? state.catalog.gifts : [];
    const giftById = new Map(giftsCatalog.map(g => [String(g.id), g]));
    const clips = getLionClipsList();
    const lionsOnStage = (state.project.objects || []).filter(o => o.type === 'lion3d');

    const summarizeTrigger = (r) => {
      const trig = r.trigger || {};
      const t = trig.type || 'gift_id';
      if (t === 'gift_id') {
        const ids = Array.isArray(trig.giftIds) ? trig.giftIds.map(String).filter(Boolean) : [];
        if (!ids.length) return 'Chưa chọn quà';
        const names = ids.slice(0, 2).map(id => {
          const g = giftById.get(id);
          return g ? (g.vi || g.name) : '#' + id;
        });
        return `${ids.length} quà · ${names.join(', ')}${ids.length > 2 ? '…' : ''}`;
      }
      if (t === 'gift_coins') {
        const lo = num(trig.minCoins, 0), hi = num(trig.maxCoins, 0);
        return hi > 0 ? `${fmtNum(lo)} – ${fmtNum(hi)} xu` : `≥ ${fmtNum(lo)} xu`;
      }
      if (t === 'gift_combo') return `Combo ≥ ×${num(trig.minCombo, 5)}`;
      if (t === 'member_join') {
        const n = num(trig.everyN, 1);
        const f = (trig.memberFilter || '').trim();
        return (n > 1 ? `Mỗi ${n} lượt vào` : 'Mỗi người vào') + (f ? ` · ${f}` : '');
      }
      if (t === 'chat_keyword') return trig.keyword ? `“${trig.keyword}”` : 'Chưa đặt từ khóa';
      if (t === 'heart_milestone') return `Mốc ${fmtNum(cfg.heartMilestone || 10000)} tim`;
      return RULE_EVENTS.find(([k]) => k === t)?.[1] || t;
    };

    const summarizeAction = (r) => {
      const act = r.action || {};
      if (isTree) {
        const set = new Set(Array.isArray(act.treeActions) ? act.treeActions : []);
        const names = TREE_3D_EVENT_ACTIONS.filter(([k]) => set.has(k)).map(([, l]) => l);
        return names.length ? `${names.join(' + ')} (${num(act.treeDurationSec, 8)}s)` : 'Chưa chọn hiệu ứng';
      }
      const clipLabel = clips.find(c => c.id === num(act.clip, 25))?.label || 'Múa Lân';
      const cpOn = act.coupletOverride?.enabled ? ' + Câu đối' : '';
      return `${clipLabel}${cpOn}`;
    };

    const q = normText(rf.q || '').trim();
    const filtered = tabRules.filter(({ r }) => {
      if (rf.event !== 'all' && (r.trigger?.type || 'gift_id') !== rf.event) return false;
      if (rf.status === 'on' && r.enabled === false) return false;
      if (rf.status === 'off' && r.enabled !== false) return false;
      if (q) {
        const hay = normText(`${r.name || ''} ${summarizeTrigger(r)} ${summarizeAction(r)}`);
        if (!hay.includes(q)) return false;
      }
      return true;
    });

    const pillsHtml = [
      `<button type="button" class="rules-pill${rf.event === 'all' ? ' active' : ''}" data-rf-ev="all">Tất cả<span>${counts.all}</span></button>`,
      ...RULE_EVENTS.map(([k, l]) => `<button type="button" class="rules-pill${rf.event === k ? ' active' : ''}" data-rf-ev="${k}">${l}<span>${counts[k]}</span></button>`),
    ].join('');

    const rowsHtml = filtered.length
      ? `<div class="rule-row rule-row-head"><span>Bật</span><span>Tên luật</span><span>Kích hoạt</span><span>Hành động 3D</span><span style="text-align:center">Ưu tiên</span><span style="text-align:right">Thao tác</span></div>` +
        filtered.map(({ r, idx }) => {
          const evName = RULE_EVENTS.find(([k]) => k === (r.trigger?.type || 'gift_id'))?.[1] || 'Sự kiện';
          return `<div class="rule-row${r.enabled === false ? ' disabled' : ''}">
            <label class="switch"><input type="checkbox" data-r-toggle="${idx}"${r.enabled !== false ? ' checked' : ''}><span class="track"></span></label>
            <div class="rule-cell-title"><b>${esc(r.name || evName)}</b><small>${esc(evName)} · chờ ${Math.round(num(r.policy?.cooldownMs, 2000) / 1000)}s</small></div>
            <div><span class="rule-tag ev" title="${esc(summarizeTrigger(r))}">${esc(summarizeTrigger(r))}</span></div>
            <div><span class="rule-tag act" title="${esc(summarizeAction(r))}">${esc(summarizeAction(r))}</span></div>
            <div class="rule-prio">${num(r.priority, 50)}</div>
            <div class="rule-actions">
              <button type="button" data-r-test="${esc(r.id)}" title="Chạy thử luật này">${icon('wand-sparkles')} Thử</button>
              <button type="button" class="primary" data-r-edit="${idx}" title="Chỉnh sửa chi tiết">Sửa</button>
              <button type="button" class="icon-only" data-r-dup="${idx}" title="Nhân bản">${icon('copy')}</button>
              <button type="button" class="icon-only btn-danger" data-r-del="${idx}" title="Xóa">${icon('trash-2')}</button>
            </div>
          </div>`;
        }).join('')
      : `<div class="rules-empty">${icon(isTree ? 'trees' : 'crown')}<b>Chưa có luật nào khớp bộ lọc</b><span>Nhấn “+ Thêm luật” để tạo mới (hỗ trợ đầy đủ chọn quà TikTok, xu, combo, vào phòng, tim, follow, share, chat).</span></div>`;

    const status = isTree
      ? (isTree3d() ? `Cây hiện tại: ${treeName()} · Kho quà: ${fmtNum(giftsCatalog.length)}` : 'Chưa chọn Cây 3D (mở Trang trí → Cây 3D)')
      : `Lân 3D trên sân khấu: ${lionsOnStage.filter(l => !l.hidden).length}/6 · Kho quà: ${fmtNum(giftsCatalog.length)}`;

    body = `<div class="rules-shell">
      <div class="rules-top">
        <div class="rules-search"><i style="display:flex">${icon('search')}</i><input id="rf-search" type="search" value="${esc(rf.q)}" placeholder="Tìm luật theo tên, quà TikTok hoặc hiệu ứng…"></div>
        <select id="rf-status" class="ws-select" style="width:128px">
          <option value="all"${rf.status === 'all' ? ' selected' : ''}>Mọi trạng thái</option>
          <option value="on"${rf.status === 'on' ? ' selected' : ''}>Đang bật</option>
          <option value="off"${rf.status === 'off' ? ' selected' : ''}>Đang tắt</option>
        </select>
        <button type="button" id="lr-add" class="primary">${icon('plus')} Thêm luật</button>
        <button type="button" id="lr-preset">${icon('wand-sparkles')} Kịch bản sẵn</button>
        <button type="button" id="lr-clear-q">${isTree ? 'Dừng hiệu ứng' : 'Dừng múa'}</button>
      </div>
      <div class="rules-pills">${pillsHtml}</div>
      <div class="rules-table-wrap">${rowsHtml}</div>
      <div class="rules-foot">
        <span>${esc(status)}</span>
        <button type="button" id="sync-tt-gifts-2">${icon('refresh-cw')} Tải mới quà TikTok</button>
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
        <h3>${icon('trash-2')} Dọn cảnh LIVE &amp; Đặt lại mặc định</h3>
        <div class="ws-muted">Ứng dụng luôn tự động lưu lại toàn bộ cảnh trang trí, Cây 3D, Con Lân và luật LIVE mỗi khi bạn chỉnh sửa. Bạn có thể dọn nhanh quà LIVE hoặc đưa sân khấu về mặc định tại đây.</div>
        <div class="ws-row-wrap">
          <button id="clear-all-live" class="btn-danger">${icon('trash-2')} Dọn quà LIVE</button>
          <button id="reset-workspace-btn">${icon('rotate-ccw')} Cảnh mặc định</button>
        </div>
      </div>
      <div class="ws-card">
        <details>
          <summary>Thống kê kết nối LIVE (Đã xử lý: ${tt.accepted} · Bỏ trùng: ${tt.ignored} · Quá tải: ${tt.dropped})</summary>
          <div class="ws-muted" style="margin:6px 0">Kênh: @${esc(tt.username || '—')} · Phòng: ${esc(tt.roomId || '—')} · Tổng sự kiện: ${totalRecv} (Vào phòng: ${num(tt.counts?.['tiktok.member'], 0)})</div>
        </details>
      </div>`;
  }

  ws.innerHTML = `
    <div class="ws-head">
      <div class="ws-head-text">
        <h2>${icon('radio')} Sự kiện LIVE</h2>
        <span class="ws-sub">${esc(spec.labels.liveSubtitle)}</span>
      </div>
      <button type="button" id="toggle-sub-preview" title="Ẩn/hiện khung xem trước để mở rộng toàn màn hình cài đặt">${icon('eye')} ${state.hideSubPreview ? 'Hiện xem trước' : 'Ẩn xem trước'}</button>
      <span class="ws-badge ${badgeCls}">${badgeText}</span>
    </div>
    <div class="ws-tabs">
      <button class="${state.liveTab === 'overview' ? 'active' : ''}" data-ltab="overview">${icon('grid')} Tổng quan</button>
      <button class="${state.liveTab === 'config' ? 'active' : ''}" data-ltab="config">${icon('sliders-horizontal')} Cấu hình</button>
      <button class="${isTree ? 'active' : ''}" data-ltab="trees">${icon('trees')} Cây 3D</button>
      <button class="${state.liveTab === 'lions' ? 'active' : ''}" data-ltab="lions">${icon('crown')} Lân múa</button>
      <button class="${state.liveTab === 'history' ? 'active' : ''}" data-ltab="history">${icon('layers')} Lịch sử</button>
    </div>
    ${subNav}
    ${ruleTab ? body : `<div class="ws-scroll">${body}</div>`}`;

  ws.querySelector('#toggle-sub-preview')?.addEventListener('click', () => {
    state.hideSubPreview = !state.hideSubPreview;
    saveUiPrefs();
    updateVaultGate();
    renderWorkspaceIfChanged(true);
    requestAnimationFrame(() => layoutBoard());
  });
  ws.querySelectorAll('[data-ltab]').forEach(btn => {
    btn.onclick = () => { state.liveTab = btn.dataset.ltab; saveUiPrefs(); renderWorkspaceIfChanged(true); };
  });
  ws.querySelectorAll('[data-csub]').forEach(btn => {
    btn.onclick = () => { state.liveTab = 'config'; state.configSubTab = btn.dataset.csub; saveUiPrefs(); renderWorkspaceIfChanged(true); };
  });
  ws.querySelector('#open-scenarios-ov')?.addEventListener('click', () => openScenarioModal('all'));
  ws.querySelector('#reset-workspace-btn')?.addEventListener('click', () => {
    modal('Đặt lại cảnh mặc định', 'Chọn mức đặt lại cho chủ đề hiện tại:', {
      'Đặt lại cảnh (giữ luật LIVE)': () => runCmd('resetWorkspace', { keepLiveSettings: true }),
      'Đặt lại toàn bộ': () => runCmd('resetWorkspace', { keepLiveSettings: false }),
    });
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
      else toast('Nhập @username rồi nhấn Kết nối để áp dụng xóa mã kết nối.');
    };
  }
  const clrSessBtn = ws.querySelector('#tt-clear-session');
  if (clrSessBtn) {
    clrSessBtn.onclick = () => {
      draftTtSessionId = '';
      const username = (userInput?.value ?? tt.username ?? '').trim().replace(/^@+/, '');
      if (username) runCmd('tiktokConnect', { username, clearSession: true });
      else toast('Nhập @username rồi nhấn Kết nối để áp dụng xóa phiên.');
    };
  }
  ws.querySelectorAll('[data-tt-pick]').forEach(btn => {
    btn.onclick = () => {
      draftTtUsername = btn.dataset.ttPick;
      if (userInput) userInput.value = draftTtUsername;
      if (!isBusy) runCmd('tiktokConnect', { username: draftTtUsername });
    };
  });

  ws.querySelector('#sync-tt-gifts')?.addEventListener('click', () => runCmd('refreshTikTokGifts'));
  ws.querySelector('#sync-tt-gifts-2')?.addEventListener('click', () => runCmd('refreshTikTokGifts'));

  ws.querySelectorAll('[data-live-bool]').forEach(inp => {
    inp.onchange = () => runCmd('patchLive', { fields: { [inp.dataset.liveBool]: inp.checked } });
  });
  ws.querySelectorAll('[data-live-range]').forEach(rng => {
    const key = rng.dataset.liveRange;
    const min = Number(rng.min), max = Number(rng.max);
    const numInp = rng.closest('.ws-range-row')?.querySelector('[data-live-num]');
    let lastSent = 0;
    const apply = (v, final) => {
      const val = clamp(Math.round(Number(v) || min), min, max);
      rng.value = val;
      if (numInp) numInp.value = val;
      rng.style.setProperty('--v', (100 * (val - min) / Math.max(1, max - min)) + '%');
      state.project.live = state.project.live || {};
      state.project.live[key] = val;
      sliderBusy = !final;
      renderSceneFrame(performance.now());
      const now = performance.now();
      if (final || now - lastSent >= 45) {
        lastSent = now;
        call('patchLive', { checkpoint: final, fields: { [key]: val } }).catch(() => {});
      }
      if (final && deferredPush) { const nxt = deferredPush; deferredPush = null; applySnapshot(nxt); }
    };
    rng.oninput = () => apply(rng.value, false);
    rng.onchange = () => apply(rng.value, true);
  });
  ws.querySelectorAll('[data-live-num]').forEach(inp => {
    inp.onchange = () => {
      const val = clamp(Math.round(Number(inp.value) || 0), Number(inp.min), Number(inp.max));
      inp.value = val;
      const rng = inp.closest('.ws-range-row')?.querySelector('[data-live-range]');
      if (rng) {
        rng.value = val;
        rng.style.setProperty('--v', (100 * (val - Number(rng.min)) / Math.max(1, Number(rng.max) - Number(rng.min))) + '%');
      }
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
      studioStage3d?.rebuildAutoAnchors?.();
      runCmd('resetHangPoints3d');
    } else {
      runCmd('resetHangPoints');
    }
  };

  if (!ruleTab) return;
  const rf = ruleFilter[state.liveTab];
  const cloneRules = () => JSON.parse(JSON.stringify(Array.isArray(state.project.live?.lionRules) ? state.project.live.lionRules : []));
  const saveRules = (nextRules) => runCmd('saveLionRules', { rules: nextRules });

  const rfSearch = ws.querySelector('#rf-search');
  if (rfSearch) {
    rfSearch.oninput = e => {
      rf.q = e.target.value;
      const pos = e.target.selectionStart;
      renderLiveWorkspace(ws);
      const nextInp = ws.querySelector('#rf-search');
      if (nextInp) { nextInp.focus(); nextInp.setSelectionRange(pos, pos); }
    };
  }
  const rfStatus = ws.querySelector('#rf-status');
  if (rfStatus) rfStatus.onchange = e => { rf.status = e.target.value; renderLiveWorkspace(ws); };
  ws.querySelectorAll('[data-rf-ev]').forEach(btn => {
    btn.onclick = () => { rf.event = btn.dataset.rfEv; renderLiveWorkspace(ws); };
  });

  ws.querySelector('#lr-add')?.addEventListener('click', () => {
    const defEv = rf.event !== 'all' ? rf.event : 'gift_id';
    const evLabel = RULE_EVENTS.find(([k]) => k === defEv)?.[1] || 'Sự kiện';
    const fresh = {
      id: 'rule-' + Date.now(),
      enabled: true,
      name: `${evLabel} · ${isTree ? 'Cây 3D' : 'Lân 3D'}`,
      priority: 50,
      trigger: { type: defEv, giftIds: [], minCoins: 100, maxCoins: 0, minCombo: 5, everyN: 1, memberFilter: '', keyword: '' },
      target: { mode: 'all', lionIds: [] },
      action: {
        lionEnabled: !isTree,
        clip: defEv === 'member_join' ? 2 : 10,
        repeat: 1,
        speedOverride: null,
        treeActions: isTree ? ['bloom'] : [],
        treeDurationSec: 8,
        windStrength: 2.0,
        petalDensity: 60,
        coupletOverride: { enabled: defEv === 'member_join', line1: defEv === 'member_join' ? 'CHÀO MỪNG\n{sender}' : 'CẢM ƠN\n{sender}', line2: '', holdSeconds: 4.5 },
      },
      policy: { interrupt: 'higher_priority', cooldownMs: defEv === 'member_join' ? 6000 : 3000, returnToIdle: true },
    };
    openRuleModal(fresh, isTree, async (savedRule, andTest) => {
      const next = cloneRules();
      next.unshift(savedRule);
      await saveRules(next);
      if (andTest) runCmd('testLionRule', { ruleId: savedRule.id, target: state.liveTab });
    });
  });
  ws.querySelector('#lr-preset')?.addEventListener('click', () => openScenarioModal(state.liveTab));
  ws.querySelector('#lr-clear-q')?.addEventListener('click', () => runCmd('clearLionQueue', { target: state.liveTab }));

  ws.querySelectorAll('[data-r-toggle]').forEach(chk => {
    chk.onchange = () => {
      const next = cloneRules();
      const r = next[Number(chk.dataset.rToggle)];
      if (!r) return;
      r.enabled = chk.checked;
      saveRules(next);
    };
  });
  ws.querySelectorAll('[data-r-test]').forEach(btn => {
    btn.onclick = () => runCmd('testLionRule', { ruleId: btn.dataset.rTest, target: state.liveTab });
  });
  ws.querySelectorAll('[data-r-edit]').forEach(btn => {
    btn.onclick = () => {
      const idx = Number(btn.dataset.rEdit);
      const cur = (state.project.live?.lionRules || [])[idx];
      if (!cur) return;
      openRuleModal(cur, isTree, async (savedRule, andTest) => {
        const next = cloneRules();
        const pos = next.findIndex(x => x.id === cur.id);
        if (pos >= 0) next[pos] = savedRule;
        else next.unshift(savedRule);
        await saveRules(next);
        if (andTest) runCmd('testLionRule', { ruleId: savedRule.id, target: state.liveTab });
      });
    };
  });
  ws.querySelectorAll('[data-r-dup]').forEach(btn => {
    btn.onclick = () => {
      const next = cloneRules();
      const src = next[Number(btn.dataset.rDup)];
      if (!src) return;
      const copy = JSON.parse(JSON.stringify(src));
      copy.id = 'rule-' + Date.now();
      copy.name = (copy.name || 'Luật') + ' (Bản sao)';
      next.splice(Number(btn.dataset.rDup) + 1, 0, copy);
      saveRules(next);
    };
  });
  ws.querySelectorAll('[data-r-del]').forEach(btn => {
    btn.onclick = () => {
      const next = cloneRules();
      const removed = next[Number(btn.dataset.rDel)];
      if (!removed) return;
      modal('Xóa luật', `Xóa “${removed.name}” khỏi ${isTree ? 'Cây 3D' : 'Lân múa'}?`, {
        'Xóa luật': () => saveRules(cloneRules().filter(r => r.id !== removed.id)),
      });
    };
  });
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
    : `<div class="ws-muted">Mở OBS Studio, vào <b>Công cụ</b> và bật máy chủ điều khiển từ xa. Ứng dụng sẽ tự kết nối lại sau mỗi 2 giây.</div>`;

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
          <div><b>${esc(displayMessage(o.message, 'Hãy mở OBS và bật điều khiển từ xa.'))}</b></div>
          <button id="obs-refresh">${icon('refresh-cw')} Tải lại</button>
        </div>
        <div class="ws-muted">${o.selected ? `Scene đã lưu: <b style="color:#e0c9ff">${esc(o.selected.name)}</b>` : 'Chưa chọn Scene đích.'}</div>
        <div class="ws-muted" style="color:${o.sourceReady ? '#89f3c2' : '#bcb8d5'}">${esc(displayMessage(o.sourceStatus, 'Kiểm tra nguồn trong OBS.'))}</div>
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

    const ordered = layerOrderEntries();
    let live3dIdx = 0;
    for (let i = 0; i < ordered.length; i++) {
      const entry = ordered[i];
      if (is3dLayerEntry(entry)) {
        let includeTree = false;
        const lionIds = new Set();
        let j = i;
        while (j < ordered.length && is3dLayerEntry(ordered[j])) {
          if (ordered[j].key === 'tree') includeTree = true;
          else if (ordered[j].object?.id != null) lionIds.add(ordered[j].object.id);
          j++;
        }
        i = j - 1;
        if (studioStage3d && studioStage3d.hasActiveContent()) {
          const glCanvas = studioStage3d.renderPass(includeTree, lionIds);
          ctx.save();
          if (includeTree) {
            ctx.globalAlpha = clamp(num(state.project.treeOpacity, 100), 0, 100) / 100;
            const flt = buildFilter(state.project.treeFilter, sx);
            if (flt && flt !== 'none') ctx.filter = flt;
          }
          ctx.drawImage(glCanvas, 0, 0, 1080, 1920);
          ctx.restore();
        }
        continue;
      }
      if (entry.key === 'tree') {
        if (state.project.treeHidden === true) continue;
        const tf = treeTransform();
        const img = await loadExportImg(treeSrc());
        if (tf && img) {
          drawFitted(img, tf.cx, tf.cy, tf.w, tf.h, tf.rotDeg,
            clamp(num(state.project.treeOpacity, 100), 0, 100) / 100,
            buildFilter(state.project.treeFilter, sx));
        }
        continue;
      }
      const raw = entry.object;
      if (raw.type === 'lion3d' || raw.hidden === true || (raw.type === 'heartjar' && raw.enabled === false)) continue;
      const vis = liveVisual(raw, now, live3dIdx++);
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
byId('pro-badge')?.addEventListener('click', () => showLicenseModal());
byId('update-btn').onclick = () => {
  showUpdateModal();
  if (state.update?.state === 'idle' || state.update?.state === 'upToDate' || state.update?.state === 'error') {
    runCmd('updateCheck');
  }
};
byId('project').onclick = () => {
  modal('Tên dự án', '', {
    'Áp dụng': val => { if (val) runCmd('renameProject', { name: val }); },
  }, state.project.name || 'Giáng sinh 2026');
};
byId('undo').onclick = () => runCmd('undo');
byId('redo').onclick = () => runCmd('redo');
byId('save').onclick = () => { saveUiPrefs(); runCmd('saveNow'); };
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
    saveUiPrefs();
    renderLibrary();
  };
});
byId('tree3d-filters')?.querySelectorAll('button[data-tgrp]').forEach(btn => {
  btn.onclick = () => {
    state.tree3dFilter = btn.dataset.tgrp;
    state.assetPage = 0;
    saveUiPrefs();
    renderLibrary();
  };
});
byId('import-3d')?.addEventListener('click', () => runCmd('import3dModule'));
byId('query').oninput = e => { state.query = e.target.value; state.assetPage = 0; renderLibrary(); };
byId('favorites').onclick = () => { state.onlyFav = !state.onlyFav; state.assetPage = 0; renderLibrary(); };
byId('prev').onclick = () => { state.assetPage--; renderLibrary(); };
byId('next').onclick = () => { state.assetPage++; renderLibrary(); };
byId('upload').onclick = () => runCmd('importMedia');
byId('jar').onclick = () => runCmd('addObject', {
  object: { type: 'heartjar', name: 'Hũ sao', x: 510, y: 1030, size: 200, enabled: true },
});
byId('gift-sort').value = String(state.giftSort);
byId('replace-gift').checked = state.replaceGift;
byId('gift-sort').onchange = e => { state.giftSort = Number(e.target.value); state.assetPage = 0; saveUiPrefs(); renderLibrary(); };
byId('replace-gift').onchange = e => { state.replaceGift = e.target.checked; saveUiPrefs(); };
byId('refresh-vault').onclick = () => {
  if (state.palette === 'gifts') runCmd('refreshTikTokGifts');
  else runCmd('vaultRefresh');
};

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
  if (byId('modal').open || byId('rule-modal')?.open || byId('gift-picker-modal')?.open || byId('scenario-modal')?.open || byId('license-modal')?.open || byId('update-modal')?.open || e.target.matches('input, select, textarea')) return;
  if (e.ctrlKey || e.metaKey) {
    const k = e.key.toLowerCase();
    if (k === 'z') { e.preventDefault(); runCmd(e.shiftKey ? 'redo' : 'undo'); return; }
    if (k === 'y') { e.preventDefault(); runCmd('redo'); return; }
    if (k === 's') { e.preventDefault(); saveUiPrefs(); runCmd('saveNow'); return; }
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
          if (obj.type === 'lion3d') {
            obj.x3d = +clamp(num(obj.x3d, 0) + dx * 0.03, -4.5, 4.5).toFixed(2);
            obj.y3d = +clamp(num(obj.y3d, 0) - dy * 0.03, -4.2, 6.8).toFixed(2);
            renderSceneFrame(performance.now()); syncLionPlaceInputs(obj);
            call('patchObject', { id: obj.id, checkpoint: true, fields: { x3d: obj.x3d, y3d: obj.y3d } }).catch(() => {});
          } else {
            obj.x = clamp(Math.round(num(obj.x, 360) + dx), 0, 720);
            obj.y = clamp(Math.round(num(obj.y, 680) + dy), 0, 1280);
            renderSceneFrame(performance.now()); syncSliderValues();
            call('patchObject', { id: obj.id, checkpoint: true, fields: { x: obj.x, y: obj.y } }).then(applyGeometryPatch).catch(() => {});
          }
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
