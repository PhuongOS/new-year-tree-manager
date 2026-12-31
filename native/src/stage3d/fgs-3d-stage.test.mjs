import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import vm from 'node:vm';
import path from 'node:path';

const stageSrc = fs.readFileSync(
  path.resolve('native/src/stage3d/fgs-3d-stage.js'),
  'utf8',
);

function loadStage() {
  const ctx = { globalThis: {}, Math, Number, Array, Float32Array, Uint8Array, Object, Map, Set };
  ctx.globalThis = ctx;
  vm.runInNewContext(stageSrc, ctx);
  return ctx.FGS3DStage;
}

test('Tier-1 Auto-Anchor samples asymmetric branch paths cleanly without root/trunk clutter', () => {
  const S = loadStage();
  // Synthetic asymmetric tree like Huyền chi (leans heavily left)
  const paths = [];
  // Root (must be ignored)
  paths.push({
    id: 0,
    level: -1,
    path: { getPoint: (t) => ({ x: t * 1.5, y: 0.05, z: 0.2 }) },
  });
  // Trunk (must be ignored)
  paths.push({
    id: 1,
    level: 0,
    path: { getPoint: (t) => ({ x: 0.8 - t * 2.0, y: t * 2.5, z: 0 }) },
  });
  // 20 branches across levels 1..3 spanning asymmetric canopy
  for (let i = 0; i < 20; i++) {
    const level = (i % 3) + 1;
    const baseX = -2.6 + (i / 19) * 4.2;
    const baseY = 0.9 + ((i * 7) % 10) * 0.25;
    const baseZ = -0.3 + ((i % 5) - 2) * 0.35;
    paths.push({
      id: 10 + i,
      level,
      path: {
        getPoint: (t) => ({
          x: baseX + t * 0.45,
          y: baseY + t * 0.3,
          z: baseZ + t * 0.25,
        }),
      },
    });
  }

  const bounds = { min: { x: -3.0, y: 0, z: -1.5 }, max: { x: 2.0, y: 3.6, z: 1.5 } };
  const anchors = S.computeAutoAnchorsFromPaths(paths, bounds, 24);

  assert.equal(anchors.length, 24);
  // Every anchor must belong to level 1..3 branches (id >= 10), never roots/trunk
  for (const a of anchors) {
    assert.ok(a.branchId >= 10, `Unexpected root/trunk branchId ${a.branchId}`);
    assert.ok(a.restPos.y >= 0.86, `Anchor too low at y=${a.restPos.y}`);
    assert.ok(a.t >= 0.4 && a.t <= 0.95);
  }
  // Verify spatial spread: no two anchors collapse onto the exact same point
  for (let i = 0; i < anchors.length; i++) {
    for (let j = i + 1; j < anchors.length; j++) {
      const dx = anchors[i].restPos.x - anchors[j].restPos.x;
      const dy = anchors[i].restPos.y - anchors[j].restPos.y;
      assert.ok(Math.hypot(dx, dy) > 0.15, `Anchors ${i} and ${j} collided`);
    }
  }
});

test('Tier-2 Auto-Anchor fallback extracts spaced canopy points from generic mesh without paths', () => {
  const S = loadStage();
  // Minimal THREE mock for geometry fallback
  class Vector3 {
    constructor(x = 0, y = 0, z = 0) { this.x = x; this.y = y; this.z = z; }
    fromBufferAttribute(attr, i) { this.x = attr.data[i * 3]; this.y = attr.data[i * 3 + 1]; this.z = attr.data[i * 3 + 2]; return this; }
    applyMatrix4() { return this; }
  }
  class Matrix4 { copy() { return this; } invert() { return this; } }
  class Box3 {
    constructor() { this.min = new Vector3(-2, 0, -1.5); this.max = new Vector3(2, 3.8, 1.5); }
    setFromObject() { return this; }
    isEmpty() { return false; }
  }
  const pts = [];
  for (let i = 0; i < 600; i++) {
    const h = (i / 600) * 3.8;
    const r = (1 - h / 4.2) * 1.9;
    const a = i * 2.39996;
    pts.push(Math.cos(a) * r, h, Math.sin(a) * r * 0.7);
  }
  const fakeGroup = {
    matrixWorld: new Matrix4(),
    updateMatrixWorld() {},
    traverse(fn) {
      fn({
        visible: true,
        isMesh: true,
        matrixWorld: new Matrix4(),
        geometry: { attributes: { position: { count: 600, data: pts } } },
      });
    },
  };
  const anchors = S.computeAutoAnchorsFromGeometry({ Vector3, Matrix4, Box3 }, fakeGroup, 20);
  assert.equal(anchors.length, 20);
  for (const a of anchors) {
    assert.equal(a.branchId, -1);
    assert.ok(a.restPos.y >= 0.9 && a.restPos.y <= 3.7);
  }
});

test('Camera framing fits 9:16 portrait stage cleanly with positive orthographic bounds', () => {
  const S = loadStage();
  const cp = S.computeCameraParams({ yawDeg: 0, pitchDeg: 7, zoom: 1 });
  assert.ok(cp.halfX > 3.0 && cp.halfX < 3.6);
  assert.ok(Math.abs(cp.halfX / cp.halfY - 720 / 1280) < 1e-6);
  const zoomed = S.computeCameraParams({ zoom: 2 });
  assert.ok(Math.abs(zoomed.halfY * 2 - cp.halfY) < 1e-6);
});

test('getRegistry hydrates .get() even when a module pre-initialized __FGS_3D_V2__ without .get()', () => {
  const ctx = {
    globalThis: {}, Math, Number, Array, Float32Array, Uint8Array, Object, Map, Set,
    __FGS_3D_V2__: { modules: { demo: { create() {} } }, register(id, m) { this.modules[id] = m; } },
  };
  ctx.globalThis = ctx;
  vm.runInNewContext(stageSrc, ctx);
  const reg = ctx.FGS3DStage.getRegistry();
  assert.equal(typeof reg.get, 'function');
  assert.ok(reg.get('demo'));
});

test('computeTightLocalBounds excludes drifting Petals and hugs real tree geometry tightly', () => {
  const S = loadStage();
  class Vector3 {
    constructor(x = 0, y = 0, z = 0) { this.x = x; this.y = y; this.z = z; }
    set(x, y, z) { this.x = x; this.y = y; this.z = z; return this; }
    setFromMatrixPosition(m) { this.x = m.x; this.y = m.y; this.z = m.z; return this; }
    applyMatrix4() { return this; }
  }
  class Matrix4 {
    constructor(x = 0, y = 0, z = 0) { this.x = x; this.y = y; this.z = z; }
    copy() { return this; }
    invert() { return this; }
    multiplyMatrices() { return this; }
  }
  const fakeTree = {
    matrixWorld: new Matrix4(),
    updateMatrixWorld() {},
    traverse(fn) {
      // Trunk mesh: [-1.8, 1.8] x [0, 3.2]
      fn({
        name: 'Trunk',
        visible: true,
        isMesh: true,
        matrixWorld: new Matrix4(),
        geometry: { boundingBox: { min: { x: -1.8, y: 0, z: -1.2 }, max: { x: 1.8, y: 3.2, z: 1.2 }, isEmpty: () => false } },
      });
      // Flowers InstancedMesh extending slightly above trunk to y=3.5
      fn({
        name: 'Flowers',
        visible: true,
        isInstancedMesh: true,
        count: 2,
        matrixWorld: new Matrix4(),
        getMatrixAt(i, out) { out.x = i === 0 ? -2.1 : 2.0; out.y = i === 0 ? 1.2 : 3.5; out.z = 0.4; },
      });
      // Drifting Petals far away — MUST be ignored!
      fn({
        name: 'Petals',
        visible: true,
        isInstancedMesh: true,
        count: 1,
        matrixWorld: new Matrix4(),
        getMatrixAt(_i, out) { out.x = 25; out.y = -15; out.z = 0; },
      });
    },
  };
  const b = S.computeTightLocalBounds({ Vector3, Matrix4 }, fakeTree);
  assert.ok(b.min.x > -2.3 && b.max.x < 2.2, `Petals leaked into X bounds: ${b.min.x}..${b.max.x}`);
  assert.ok(b.min.y >= -0.05 && b.max.y < 3.7, `Petals leaked into Y bounds: ${b.min.y}..${b.max.y}`);
  assert.ok(Math.abs(b.center.y - (b.min.y + b.max.y) * 0.5) < 1e-6);
});
