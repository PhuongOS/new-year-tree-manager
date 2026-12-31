import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import vm from 'node:vm';
import path from 'node:path';

const html = fs.readFileSync(path.resolve('native/src/output/overlay.html'), 'utf8');
const scriptMatch = html.match(/<script>([\s\S]*)<\/script>/);
assert.ok(scriptMatch, 'overlay.html must contain inline script');
const overlayJs = scriptMatch[1];

function bootOverlay({ catalog, state }) {
  const drawOps = [];
  const passCalls = [];
  const syncLionCalls = [];
  let stageCreatedCount = 0;

  const ctx2d = {
    clearRect: (...a) => drawOps.push(['clearRect', ...a]),
    save: () => {},
    restore: () => {},
    translate: () => {},
    rotate: () => {},
    beginPath: () => {},
    moveTo: () => {},
    lineTo: () => {},
    closePath: () => {},
    arc: () => {},
    ellipse: () => {},
    fill: () => {},
    stroke: () => {},
    fillRect: (...a) => drawOps.push(['fillRect', ...a]),
    fillText: (text, x, y) => drawOps.push(['fillText', text, Math.round(x), Math.round(y)]),
    measureText: (t) => ({ width: String(t).length * 9 }),
    drawImage: (img, ...rest) => drawOps.push(['drawImage', img?.__tag || img?.src || 'img', ...rest]),
    globalAlpha: 1,
    filter: 'none',
    fillStyle: '',
    strokeStyle: '',
    lineWidth: 1,
    lineCap: 'round',
    font: '',
    textAlign: 'center',
    textBaseline: 'middle',
  };

  const fakeCanvas = { width: 720, height: 1280, getContext: () => ctx2d };
  const fakeGlCanvas = { __tag: 'WEBGL_STAGE_CANVAS', width: 720, height: 1280 };

  const fakeStage = {
    syncTree: () => true,
    syncLions: (lions, rt) => syncLionCalls.push({ count: lions.length, rt }),
    step: () => {},
    hasActiveContent: () => true,
    renderPass: (includeTree, lionIds) => {
      passCalls.push({ includeTree, lions: [...lionIds].sort((a, b) => a - b) });
      return fakeGlCanvas;
    },
    getProjectedAnchors: () => [
      { slot: 0, x: 250, y: 420, depth: 0.1 },
      { slot: 1, x: 470, y: 510, depth: 0.2 },
    ],
    dispose: () => {},
  };

  class FakeImage {
    constructor() { this.complete = true; this.naturalWidth = 200; this.naturalHeight = 200; }
    set src(v) { this._src = v; }
    get src() { return this._src; }
  }

  let fetchCalls = 0;
  const sandbox = {
    console, Math, Number, String, Boolean, Array, Object, Map, Set, JSON, Date, Promise, Error,
    performance: { now: () => 1000 },
    URLSearchParams,
    location: { search: '?t=testtoken' },
    Image: FakeImage,
    document: {
      querySelector: () => fakeCanvas,
      head: { appendChild: (s) => { s.onload?.(); } },
      createElement: () => ({}),
    },
    requestAnimationFrame: () => 1,
    setTimeout: () => 1,
    fetch: async (url) => {
      fetchCalls++;
      if (url === 'catalog') {
        return { ok: true, status: 200, json: async () => catalog, headers: { get: () => '' } };
      }
      if (url === 'state') {
        return { ok: true, status: 200, json: async () => state, headers: { get: () => '"1"' } };
      }
      return { ok: false, status: 404, json: async () => ({}), headers: { get: () => '' } };
    },
    THREE: {},
    __FGS_3D_V2__: { modules: { 'mai-eteru-v4': { create() {} }, 'lan-eteru-v4': { create() {} } } },
    FGS3DStage: {
      createStage: () => {
        stageCreatedCount++;
        return fakeStage;
      },
    },
    window: null,
    globalThis: null,
  };
  sandbox.window = sandbox.globalThis = sandbox;

  vm.runInNewContext(overlayJs, sandbox);
  return { sandbox, drawOps, passCalls, syncLionCalls, getStageCreatedCount: () => stageCreatedCount, getFetchCalls: () => fetchCalls };
}

test('OBS overlay batches adjacent 3D tree + 3 simultaneous Lions into ONE WebGL pass using ONE context', async () => {
  const { drawOps, passCalls, syncLionCalls, getStageCreatedCount } = bootOverlay({
    catalog: {
      trees: [], stickers: [], balls: [{ src: 'ball.png' }], banners: [{ src: 'banner.png' }],
      trees3d: [{ id: 'dao-long-thang', moduleId: 'mai-eteru-v4', defaults: { TreeForm: 5 } }],
      actors3d: [{ id: 'lan-do-son', moduleId: 'lan-eteru-v4' }],
    },
    state: {
      seasonId: 'tet',
      treeMode: '3d',
      tree3dId: 'dao-long-thang',
      treeHidden: false,
      objects: [
        { id: 1, type: 'lion3d', moduleId: 'lan-eteru-v4', palette: 0, hidden: false },
        { id: 2, type: 'lion3d', moduleId: 'lan-eteru-v4', palette: 2, hidden: false },
        { id: 3, type: 'lion3d', moduleId: 'lan-eteru-v4', palette: 5, hidden: false },
        { id: 9, type: 'ball', live: true, liveQty: 5, sender: 'Minh Anh', hangIndex: 0, size: 90, treeAttached: true, born: 1000, updated: 1000 },
      ],
      layerOrder: ['tree', 'object:1', 'object:2', 'object:3', 'object:9'],
      live: { max: 24, names: true, lionRuntime: { '1': { seq: 7, clip: 31 } } },
    },
  });

  await new Promise((r) => setTimeout(r, 20));
  assert.equal(getStageCreatedCount(), 1, 'Must allocate strictly 1 WebGL context');
  assert.equal(syncLionCalls[0].count, 3, 'All 3 simultaneous Lions must sync');
  assert.equal(syncLionCalls[0].rt['1'].clip, 31, 'Live Lion runtime command forwarded');
  assert.equal(passCalls.length, 1, 'Contiguous tree + 3 lions must batch into 1 Z-buffered pass');
  assert.deepEqual(passCalls[0], { includeTree: true, lions: [1, 2, 3] });

  // Verify live gift attached to projected 3D anchor #0 (x=250, y=420) and drew crisp caption
  const cap = drawOps.find((op) => op[0] === 'fillText' && String(op[1]).includes('Minh Anh'));
  assert.ok(cap, 'Live gift caption must render sharply on 3D tree');
  assert.ok(Math.abs(cap[2] - 250) < 60, `Gift x=${cap[2]} should hang near projected anchor x=250`);
});

test('OBS overlay splits WebGL passes cleanly when a 2D banner sits between Lion layers (still 1 WebGL context)', async () => {
  const { passCalls, getStageCreatedCount } = bootOverlay({
    catalog: {
      trees: [], stickers: [], balls: [], banners: [{ src: 'banner.png' }],
      trees3d: [{ id: 'dao-long-thang', moduleId: 'mai-eteru-v4', defaults: { TreeForm: 5 } }],
      actors3d: [{ id: 'lan-do-son', moduleId: 'lan-eteru-v4' }],
    },
    state: {
      seasonId: 'tet',
      treeMode: '3d',
      tree3dId: 'dao-long-thang',
      treeHidden: false,
      objects: [
        { id: 1, type: 'lion3d', moduleId: 'lan-eteru-v4', hidden: false },
        { id: 5, type: 'banner', banner: 0, x: 360, y: 100, size: 420 },
        { id: 2, type: 'lion3d', moduleId: 'lan-eteru-v4', hidden: false },
      ],
      layerOrder: ['tree', 'object:1', 'object:5', 'object:2'],
      live: {},
    },
  });

  await new Promise((r) => setTimeout(r, 20));
  assert.equal(getStageCreatedCount(), 1, 'Must STILL use strictly 1 WebGL context');
  assert.equal(passCalls.length, 2, '2D banner splits 3D rendering into 2 passes');
  assert.deepEqual(passCalls[0], { includeTree: true, lions: [1] });
  assert.deepEqual(passCalls[1], { includeTree: false, lions: [2] });
});

test('OBS overlay never draws hang-point dots', () => {
  assert.ok(!overlayJs.includes('hang-dot'), 'OBS overlay must never render studio hang-point UI');
});
