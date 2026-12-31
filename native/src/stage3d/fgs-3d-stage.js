/**
 * Festival Gift Studio — Unified 3D Stage Engine & Dual-Tier Auto-Anchor Mapper (`fgs-3d-stage.js`)
 *
 * Shared between Studio (WebView2) and OBS Browser Source (`overlay.html`).
 * - Strictly 1 single WebGL2 renderer/context for Tree 3D + up to 6 simultaneous Lion Dance instances.
 * - Supports true Z-buffer compositing (Tree + adjacent Lions) AND exact `layerOrder` multi-pass compositing.
 * - Dual-tier Automatic Hang-Point Mapping:
 *     Tier 1: Branch-aware stratified farthest-point sampling from Eteru `userData.paths` + real-time wind deformation (`deformed(branchId, t)`).
 *     Tier 2: Generic geometry vertex sampling fallback for arbitrary externally-imported `.fgs3d` trees.
 */
(function (root) {
  'use strict';

  const STAGE_W = 720;
  const STAGE_H = 1280;
  const STAGE_ASPECT = STAGE_W / STAGE_H; // 0.5625
  const BASE_WORLD_HALF_X = 3.35; // world X spans [-3.35, +3.35] so 6.1u trees fit comfortably on 9:16
  const BASE_HALF_Y = BASE_WORLD_HALF_X / STAGE_ASPECT; // ~5.9556
  const BASE_TARGET_Y = 1.72;

  const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
  const num = (v, d) => (typeof v === 'number' && Number.isFinite(v) ? v : d);

  function getRegistry() {
    const reg = root.__FGS_3D_V2__ || (root.__FGS_3D_V2__ = {});
    if (!reg.modules) reg.modules = Object.create(null);
    if (typeof reg.register !== 'function') {
      reg.register = function (id, mod) { this.modules[id] = mod; };
    }
    if (typeof reg.get !== 'function') {
      reg.get = function (id) { return this.modules[id] || null; };
    }
    return reg;
  }

  /**
   * Computes orthographic camera parameters for the 720x1280 9:16 stage.
   */
  function computeCameraParams(viewOpts = {}) {
    const yawDeg = clamp(num(viewOpts.yawDeg, 0), -180, 180);
    const pitchDeg = clamp(num(viewOpts.pitchDeg, 7), -65, 85);
    const zoom = clamp(num(viewOpts.zoom, 1), 0.45, 3.5);
    const halfY = BASE_HALF_Y / zoom;
    const halfX = halfY * STAGE_ASPECT;
    const yawRad = (yawDeg * Math.PI) / 180;
    const pitchRad = (pitchDeg * Math.PI) / 180;
    return {
      targetX: 0,
      targetY: BASE_TARGET_Y,
      targetZ: 0,
      halfX,
      halfY,
      yawRad,
      pitchRad,
      distance: 14,
      zoom,
    };
  }

  /**
   * Stratified Farthest-Point Sampling in screen/canopy coordinates so hang points
   * cover every branch evenly regardless of asymmetric tree silhouette (Huyền chi, Hoành long, Ngũ phúc, Thác hoa).
   */
  function selectWellSpacedCandidates(candidates, maxCount) {
    if (!Array.isArray(candidates) || candidates.length === 0) return [];
    const target = Math.max(1, Math.min(maxCount, candidates.length));

    // Normalize candidate X/Y bounds for uniform aspect-aware spacing
    let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
    for (const c of candidates) {
      if (c.x < minX) minX = c.x;
      if (c.x > maxX) maxX = c.x;
      if (c.y < minY) minY = c.y;
      if (c.y > maxY) maxY = c.y;
    }
    const spanX = Math.max(0.001, maxX - minX);
    const spanY = Math.max(0.001, maxY - minY);

    // Deterministic start: pick highest-scoring candidate near upper-middle front canopy
    let firstIdx = 0;
    let bestInit = -Infinity;
    for (let i = 0; i < candidates.length; i++) {
      const c = candidates[i];
      const ny = (c.y - minY) / spanY;
      const nx = (c.x - minX) / spanX;
      const s = c.score - Math.abs(ny - 0.62) * 0.45 - Math.abs(nx - 0.5) * 0.35;
      if (s > bestInit) {
        bestInit = s;
        firstIdx = i;
      }
    }

    const chosen = [candidates[firstIdx]];
    const used = new Uint8Array(candidates.length);
    used[firstIdx] = 1;

    // Track minimum normalized distance from every candidate to the chosen set
    const minDist = new Float32Array(candidates.length);
    for (let i = 0; i < candidates.length; i++) {
      if (i === firstIdx) {
        minDist[i] = 0;
        continue;
      }
      const dx = (candidates[i].x - candidates[firstIdx].x) / spanX;
      const dy = (candidates[i].y - candidates[firstIdx].y) / spanY;
      const dz = (candidates[i].z - candidates[firstIdx].z) / Math.max(spanX, 1);
      minDist[i] = Math.hypot(dx, dy * 1.15, dz * 0.25);
    }

    while (chosen.length < target) {
      let pick = -1;
      let bestVal = -Infinity;
      for (let i = 0; i < candidates.length; i++) {
        if (used[i]) continue;
        // Balance spatial spread (dominant) with front-facing / canopy quality score
        const val = minDist[i] * 1.0 + candidates[i].score * 0.08;
        if (val > bestVal) {
          bestVal = val;
          pick = i;
        }
      }
      if (pick < 0) break;
      used[pick] = 1;
      const picked = candidates[pick];
      chosen.push(picked);
      for (let i = 0; i < candidates.length; i++) {
        if (used[i]) continue;
        const dx = (candidates[i].x - picked.x) / spanX;
        const dy = (candidates[i].y - picked.y) / spanY;
        const dz = (candidates[i].z - picked.z) / Math.max(spanX, 1);
        const d = Math.hypot(dx, dy * 1.15, dz * 0.25);
        if (d < minDist[i]) minDist[i] = d;
      }
    }

    // Sort deterministically top-to-bottom, left-to-right so hangIndex slots feel orderly
    chosen.sort((a, b) => {
      const bandA = Math.round(((maxY - a.y) / spanY) * 6);
      const bandB = Math.round(((maxY - b.y) / spanY) * 6);
      if (bandA !== bandB) return bandA - bandB;
      return a.x - b.x;
    });

    return chosen.map((c, slot) => ({
      slot,
      branchId: c.branchId ?? -1,
      t: c.t ?? 0,
      restPos: { x: c.x, y: c.y, z: c.z },
    }));
  }

  /**
   * Tier 1 Auto-Anchor: inspects Eteru tree `paths` (CatmullRomCurve3 branches).
   * Selects strong outer/mid branches (level 1..3), excluding roots and ground trunk.
   */
  function computeAutoAnchorsFromPaths(paths, bounds, maxCount = 50) {
    if (!Array.isArray(paths) || paths.length === 0) return [];
    const minY = bounds ? num(bounds.min?.y, 0) : 0;
    const maxY = bounds ? num(bounds.max?.y, 3.6) : 3.6;
    const height = Math.max(0.5, maxY - minY);
    const minZ = bounds ? num(bounds.min?.z, -2) : -2;
    const maxZ = bounds ? num(bounds.max?.z, 2) : 2;
    const depth = Math.max(0.5, maxZ - minZ);
    const midZ = (minZ + maxZ) * 0.5;

    const candidates = [];
    for (const b of paths) {
      if (!b || !b.path || typeof b.path.getPoint !== 'function') continue;
      // Use primary arms (1), forks (2), and secondary twigs (3); skip roots (-1), trunk (0), tiny tips (4)
      if (b.level < 1 || b.level > 3) continue;
      const samples = b.level === 1 ? [0.42, 0.62, 0.80, 0.93] : b.level === 2 ? [0.45, 0.72, 0.92] : [0.65, 0.92];
      for (const t of samples) {
        const pt = b.path.getPoint(t);
        if (!pt) continue;
        const normY = (pt.y - minY) / height;
        // Keep gifts comfortably inside the flowering canopy (above trunk base, below extreme crown tip)
        if (normY < 0.24 || normY > 0.95) continue;
        const frontness = (pt.z - midZ) / (depth * 0.5);
        // Prefer front/side-facing branches so hanging gifts are clearly visible to viewers
        if (frontness < -0.58) continue;
        const levelBias = b.level === 2 ? 0.35 : b.level === 1 ? 0.25 : 0.15;
        const score = frontness * 0.55 + levelBias + (1 - Math.abs(normY - 0.58)) * 0.25;
        candidates.push({
          x: pt.x,
          y: pt.y,
          z: pt.z,
          branchId: b.id,
          t,
          score,
        });
      }
    }
    return selectWellSpacedCandidates(candidates, maxCount);
  }

  /**
   * Tier 2 Auto-Anchor fallback: samples vertices/instances from any Three.js Object3D tree
   * when an externally imported `.fgs3d` tree does not expose `userData.paths`.
   */
  function computeAutoAnchorsFromGeometry(THREE, group, maxCount = 50) {
    if (!group || typeof group.traverse !== 'function') return [];
    group.updateMatrixWorld(true);
    const box = new THREE.Box3().setFromObject(group);
    if (box.isEmpty()) return [];

    const height = Math.max(0.5, box.max.y - box.min.y);
    const depth = Math.max(0.5, box.max.z - box.min.z);
    const midZ = (box.min.z + box.max.z) * 0.5;
    const invRoot = new THREE.Matrix4().copy(group.matrixWorld).invert();
    const v = new THREE.Vector3();
    const m = new THREE.Matrix4();
    const candidates = [];

    group.traverse((obj) => {
      if (!obj.visible) return;
      if (obj.isInstancedMesh && obj.count > 0) {
        const step = Math.max(1, Math.floor(obj.count / 240));
        for (let i = 0; i < obj.count; i += step) {
          obj.getMatrixAt(i, m);
          v.setFromMatrixPosition(m).applyMatrix4(obj.matrixWorld).applyMatrix4(invRoot);
          const normY = (v.y - box.min.y) / height;
          if (normY < 0.25 || normY > 0.94) continue;
          const frontness = (v.z - midZ) / (depth * 0.5);
          if (frontness < -0.45) continue;
          candidates.push({ x: v.x, y: v.y, z: v.z, branchId: -1, t: 0, score: frontness * 0.6 + 0.2 });
        }
      } else if (obj.isMesh && obj.geometry?.attributes?.position) {
        const pos = obj.geometry.attributes.position;
        const step = Math.max(1, Math.floor(pos.count / 320));
        for (let i = 0; i < pos.count; i += step) {
          v.fromBufferAttribute(pos, i).applyMatrix4(obj.matrixWorld).applyMatrix4(invRoot);
          const normY = (v.y - box.min.y) / height;
          if (normY < 0.26 || normY > 0.94) continue;
          const frontness = (v.z - midZ) / (depth * 0.5);
          if (frontness < -0.45) continue;
          candidates.push({ x: v.x, y: v.y, z: v.z, branchId: -1, t: 0, score: frontness * 0.5 });
        }
      }
    });

    return selectWellSpacedCandidates(candidates, maxCount);
  }

  function computeAutoAnchors(THREE, provider, maxCount = 50) {
    if (!provider) return [];
    if (Array.isArray(provider.paths) && provider.paths.length > 0) {
      const fromPaths = computeAutoAnchorsFromPaths(provider.paths, provider.bounds, maxCount);
      if (fromPaths.length >= 6) return fromPaths;
    }
    return computeAutoAnchorsFromGeometry(THREE, provider.group, maxCount);
  }

  /**
   * Creates the Unified 3D Stage controller managing 1 shared WebGL2 context,
   * 0 or 1 active 3D Tree (with Auto-Anchors), and 0..6 simultaneous 3D Lion Dance instances.
   */
  function createStage(THREE, options = {}) {
    const maxDpr = clamp(num(options.maxDpr, 1.5), 1, 2);
    const canvas = document.createElement('canvas');
    canvas.width = STAGE_W;
    canvas.height = STAGE_H;

    const renderer = new THREE.WebGLRenderer({
      canvas,
      antialias: true,
      alpha: true,
      preserveDrawingBuffer: true,
      powerPreference: 'high-performance',
    });
    renderer.setClearColor(0x000000, 0);
    renderer.setPixelRatio(Math.min(maxDpr, typeof window !== 'undefined' ? window.devicePixelRatio || 1 : 1));
    renderer.setSize(STAGE_W, STAGE_H, false);

    const scene = new THREE.Scene();
    const camera = new THREE.OrthographicCamera(-BASE_WORLD_HALF_X, BASE_WORLD_HALF_X, BASE_HALF_Y, -BASE_HALF_Y, 0.01, 60);

    // Tree root wrapper (positioned/scaled by project treeX/treeY/treeScale/treeRot)
    const treePivot = new THREE.Group();
    treePivot.name = 'FGS_TreePivot';
    scene.add(treePivot);

    // Lions root wrapper (shares exact 3D world space + Z-buffer with treePivot)
    const lionsPivot = new THREE.Group();
    lionsPivot.name = 'FGS_LionsPivot';
    scene.add(lionsPivot);

    // Optional heart-milestone 3D garland sweep ribbon around the tree
    let garlandMesh = null;
    let garlandPoints = null;

    let treeState = {
      key: null,
      moduleId: null,
      instance: null,
      anchors: [],
      anchorProvider: null,
      customOffsets: {},
      treeX: 0,
      treeY: 0,
      treeScale: 100,
      treeRot: 0,
      viewOpts: { yawDeg: 0, pitchDeg: 7, zoom: 1 },
      milestone: { effects: [], startedAt: 0, untilAt: 0, seq: 0 },
    };

    /** @type {Map<number, { id: number, moduleId: string, instance: any }>} */
    const lions = new Map();

    let elapsed = 0;
    let lastNow = typeof performance !== 'undefined' ? performance.now() : 0;

    function updateCamera() {
      const cp = computeCameraParams(treeState.viewOpts);
      camera.left = -cp.halfX;
      camera.right = cp.halfX;
      camera.top = cp.halfY;
      camera.bottom = -cp.halfY;
      camera.up.set(0, Math.cos(cp.pitchRad), -Math.sin(cp.pitchRad));
      camera.position
        .set(
          Math.sin(cp.yawRad) * Math.cos(cp.pitchRad),
          Math.sin(cp.pitchRad),
          Math.cos(cp.yawRad) * Math.cos(cp.pitchRad),
        )
        .multiplyScalar(cp.distance)
        .add(new THREE.Vector3(cp.targetX, cp.targetY, cp.targetZ));
      camera.lookAt(cp.targetX, cp.targetY, cp.targetZ);
      camera.updateProjectionMatrix();
      camera.updateMatrixWorld(true);
      return cp;
    }

    function applyTreeTransform() {
      const cp = updateCamera();
      const scale = clamp(num(treeState.treeScale, 100), 10, 400) / 100;
      const worldPerPxX = (2 * cp.halfX) / STAGE_W;
      const worldPerPxY = (2 * cp.halfY) / STAGE_H;
      const dx = num(treeState.treeX, 0) * worldPerPxX;
      const dy = -num(treeState.treeY, 0) * worldPerPxY;
      treePivot.position.set(dx, dy, 0);
      treePivot.scale.setScalar(scale);
      treePivot.rotation.set(0, 0, (-num(treeState.treeRot, 0) * Math.PI) / 180);
      treePivot.updateMatrixWorld(true);
    }

    function rebuildAutoAnchors() {
      if (!treeState.instance) {
        treeState.anchors = [];
        treeState.anchorProvider = null;
        return;
      }
      const provider = typeof treeState.instance.getAnchorProvider === 'function'
        ? treeState.instance.getAnchorProvider()
        : { group: treeState.instance.group };
      treeState.anchorProvider = provider;
      treeState.anchors = computeAutoAnchors(THREE, provider, 50);
    }

    function ensureGarland() {
      if (garlandPoints) return;
      const count = 96;
      const geo = new THREE.BufferGeometry();
      const pos = new Float32Array(count * 3);
      const col = new Float32Array(count * 3);
      geo.setAttribute('position', new THREE.BufferAttribute(pos, 3));
      geo.setAttribute('color', new THREE.BufferAttribute(col, 3));
      const mat = new THREE.PointsMaterial({
        size: 10,
        sizeAttenuation: false,
        vertexColors: true,
        transparent: true,
        opacity: 0.92,
        blending: THREE.AdditiveBlending,
        depthWrite: false,
      });
      garlandPoints = new THREE.Points(geo, mat);
      garlandPoints.name = 'FGS_GarlandSweep';
      garlandPoints.visible = false;
      treePivot.add(garlandPoints);
      garlandMesh = { geo, mat, count };
    }

    function updateGarland(nowMs) {
      const ms = treeState.milestone;
      const active = ms && ms.untilAt > nowMs && Array.isArray(ms.effects) && ms.effects.includes('garland_sweep');
      if (!active || !treeState.instance) {
        if (garlandPoints) garlandPoints.visible = false;
        return;
      }
      ensureGarland();
      garlandPoints.visible = true;
      const pos = garlandMesh.geo.attributes.position;
      const col = garlandMesh.geo.attributes.color;
      const elapsedS = Math.max(0, (nowMs - ms.startedAt) / 1000);
      const leftS = Math.max(0, (ms.untilAt - nowMs) / 1000);
      const env = clamp(Math.min(elapsedS / 0.5, leftS / 0.6), 0, 1);
      const head = ((elapsedS % 3.2) / 3.2) * 1.25;
      const turns = 4.2;
      for (let i = 0; i < garlandMesh.count; i++) {
        const u = i / (garlandMesh.count - 1);
        const behind = head - u;
        const glow = behind >= -0.04 && behind <= 0.38
          ? clamp(1 - behind / 0.38, 0, 1) * clamp((behind + 0.04) / 0.04, 0, 1)
          : 0;
        const ang = u * Math.PI * 2 * turns + elapsedS * 1.3;
        const r = 0.45 + 2.35 * Math.sin(Math.PI * Math.pow(u, 0.78));
        const y = 0.35 + u * 3.25;
        pos.setXYZ(i, Math.cos(ang) * r, y, Math.sin(ang) * r * 0.75);
        const inten = glow * env;
        col.setXYZ(i, inten * 1.0, inten * 0.86, inten * 0.35);
      }
      pos.needsUpdate = true;
      col.needsUpdate = true;
    }

    function disposeTree() {
      if (treeState.instance) {
        treePivot.remove(treeState.instance.group);
        try { treeState.instance.dispose(); } catch {}
        treeState.instance = null;
      }
      treeState.key = null;
      treeState.moduleId = null;
      treeState.anchors = [];
      treeState.anchorProvider = null;
    }

    /**
     * Mounts or updates the active 3D tree.
     * `spec = { key, moduleId, defaults, options, transform, customOffsets, milestone }`
     */
    function syncTree(spec) {
      if (!spec || spec.hidden) {
        disposeTree();
        return false;
      }
      const mod = getRegistry().get(spec.moduleId);
      if (!mod || typeof mod.create !== 'function') return false;

      const mergedCfg = { ...(spec.defaults || {}), ...(spec.options || {}) };
      if (treeState.key !== spec.key || treeState.moduleId !== spec.moduleId || !treeState.instance) {
        disposeTree();
        const inst = mod.create(THREE, mergedCfg);
        treePivot.add(inst.group);
        treeState.key = spec.key;
        treeState.moduleId = spec.moduleId;
        treeState.instance = inst;
        rebuildAutoAnchors();
      } else {
        const rebuilt = treeState.instance.setConfig(mergedCfg);
        if (rebuilt) rebuildAutoAnchors();
      }

      if (spec.options?.bloomSeq && spec.options.bloomSeq !== treeState.lastBloomSeq) {
        treeState.lastBloomSeq = spec.options.bloomSeq;
        treeState.instance.triggerBloom?.();
      }

      treeState.treeX = num(spec.transform?.treeX, 0);
      treeState.treeY = num(spec.transform?.treeY, 0);
      treeState.treeScale = num(spec.transform?.treeScale, 100);
      treeState.treeRot = num(spec.transform?.treeRot, 0);
      treeState.viewOpts = {
        yawDeg: num(spec.options?.viewYaw, 0),
        pitchDeg: num(spec.options?.viewPitch, 7),
        zoom: num(spec.options?.viewZoom, 1),
      };
      treeState.customOffsets = spec.customOffsets && typeof spec.customOffsets === 'object' ? spec.customOffsets : {};
      treeState.milestone = spec.milestone || { effects: [], startedAt: 0, untilAt: 0, seq: 0 };
      applyTreeTransform();
      return true;
    }

    /**
     * Synchronizes all active Lion Dance 3D objects (`lionSpecs`: array of project objects with `type === 'lion3d'`)
     * plus live command map (`lionRuntime`: `{ [lionId]: LiveLionCmd }`).
     */
    function syncLions(lionSpecs = [], lionRuntime = {}, nowMs = Date.now()) {
      const wantedIds = new Set();
      for (const spec of lionSpecs) {
        if (!spec || !Number.isInteger(spec.id)) continue;
        wantedIds.add(spec.id);
        const modId = spec.moduleId || 'lan-eteru-v4';
        let entry = lions.get(spec.id);
        if (!entry || entry.moduleId !== modId) {
          if (entry) {
            lionsPivot.remove(entry.instance.group);
            try { entry.instance.dispose(); } catch {}
            lions.delete(spec.id);
          }
          const mod = getRegistry().get(modId);
          if (!mod || typeof mod.create !== 'function') continue;
          const inst = mod.create(THREE, spec);
          lionsPivot.add(inst.group);
          entry = { id: spec.id, moduleId: modId, instance: inst };
          lions.set(spec.id, entry);
        }
        entry.instance.setConfig(spec);
        const cmd = lionRuntime?.[String(spec.id)];
        if (cmd) entry.instance.applyLiveCommand(cmd, nowMs);
      }

      for (const [id, entry] of lions.entries()) {
        if (!wantedIds.has(id)) {
          lionsPivot.remove(entry.instance.group);
          try { entry.instance.dispose(); } catch {}
          lions.delete(id);
        }
      }
    }

    /**
     * Advances simulation clocks for tree + all lions once per animation frame.
     */
    function step(nowMs = performance.now()) {
      const dt = lastNow > 0 ? clamp((nowMs - lastNow) / 1000, 0, 0.1) : 0.016;
      lastNow = nowMs;
      elapsed += dt;

      if (treeState.instance) {
        // Optional festive spin boost during heart milestone
        const spinBoost =
          treeState.milestone?.untilAt > nowMs &&
          Array.isArray(treeState.milestone.effects) &&
          treeState.milestone.effects.includes('festive_spin');
        if (spinBoost) {
          treePivot.rotation.y = Math.sin(elapsed * 1.4) * 0.16;
        } else {
          treePivot.rotation.y = 0;
        }
        treeState.instance.update(dt, elapsed);
        updateGarland(nowMs);
      }
      for (const entry of lions.values()) {
        entry.instance.update(dt, elapsed);
      }
      applyTreeTransform();
    }

    /**
     * Renders a specific subset of 3D elements (`includeTree`, `lionIds` Set or null for all)
     * using the SINGLE shared WebGL2 renderer, and returns the WebGL canvas.
     */
    function renderPass(includeTree, lionIdSet) {
      treePivot.visible = !!includeTree && !!treeState.instance;
      for (const [id, entry] of lions.entries()) {
        entry.instance.group.visible = lionIdSet ? lionIdSet.has(id) : true;
      }
      renderer.clear();
      renderer.render(scene, camera);
      return canvas;
    }

    /**
     * Projects every auto-mapped 3D anchor (with live wind deformation + custom offsets)
     * into exact 720x1280 stage coordinates `{ slot, x, y, depth, local }`.
     */
    function getProjectedAnchors(maxAnchors = 50) {
      if (!treeState.instance || !treeState.anchors.length) return [];
      treePivot.updateMatrixWorld(true);
      const prov = treeState.anchorProvider;
      const limit = maxAnchors > 0 ? Math.min(maxAnchors, treeState.anchors.length) : treeState.anchors.length;
      const out = [];
      const tmp = new THREE.Vector3();

      for (let i = 0; i < limit; i++) {
        const a = treeState.anchors[i];
        if (prov?.deformed && a.branchId >= 0) {
          const p = prov.deformed(a.branchId, a.t);
          tmp.set(p.x, p.y, p.z);
        } else {
          tmp.set(a.restPos.x, a.restPos.y, a.restPos.z);
        }
        const off = treeState.customOffsets[String(a.slot)];
        if (off && typeof off === 'object') {
          tmp.x += num(off.dx, 0);
          tmp.y += num(off.dy, 0);
          tmp.z += num(off.dz, 0);
        }
        // Transform from tree local space -> world space -> 720x1280 screen space
        const localCopy = { x: tmp.x, y: tmp.y, z: tmp.z };
        tmp.applyMatrix4(treePivot.matrixWorld);
        const projected = tmp.clone().project(camera);
        const sx = (projected.x * 0.5 + 0.5) * STAGE_W;
        const sy = (0.5 - projected.y * 0.5) * STAGE_H;
        out.push({
          slot: a.slot,
          x: sx,
          y: sy,
          depth: projected.z,
          local: localCopy,
        });
      }
      return out;
    }

    /**
     * Converts a 2D pixel drag delta on the 720x1280 stage into local 3D tree anchor offset `{ dx, dy, dz }`.
     */
    function screenDeltaToTreeLocalDelta(dxPx, dyPx) {
      const cp = computeCameraParams(treeState.viewOpts);
      const scale = Math.max(0.1, clamp(num(treeState.treeScale, 100), 10, 400) / 100);
      const worldDx = (dxPx * (2 * cp.halfX)) / STAGE_W;
      const worldDy = (-dyPx * (2 * cp.halfY)) / STAGE_H;
      const right = new THREE.Vector3(1, 0, 0).applyQuaternion(camera.quaternion);
      const up = new THREE.Vector3(0, 1, 0).applyQuaternion(camera.quaternion);
      const worldVec = right.multiplyScalar(worldDx).addScaledVector(up, worldDy);
      // Undo treePivot rotation & scale
      const invQ = treePivot.quaternion.clone().invert();
      worldVec.applyQuaternion(invQ).divideScalar(scale);
      return { dx: worldVec.x, dy: worldVec.y, dz: worldVec.z };
    }

    /**
     * Converts a 2D pixel drag delta on the 720x1280 stage into Lion world delta `{ dx3d, dy3d }`.
     */
    function screenDeltaToLionDelta(dxPx, dyPx) {
      const cp = computeCameraParams(treeState.viewOpts);
      return {
        dx3d: (dxPx * (2 * cp.halfX)) / STAGE_W,
        dy3d: (-dyPx * (2 * cp.halfY)) / STAGE_H,
      };
    }

    /**
     * Projects a Lion instance's approximate 3D bounding box into 720x1280 screen rectangle for hit-testing & selection box.
     */
    function getLionScreenBox(lionId) {
      const entry = lions.get(lionId);
      if (!entry) return null;
      const cfg = entry.instance.config;
      if (!cfg.LionVisible) return null;
      const s = Math.max(0.05, num(cfg.LionScale, 0.282));
      const cx = num(cfg.LionX, 0);
      const cy = num(cfg.LionY, 0);
      const cz = num(cfg.LionZ, 0);
      // Lion model sits roughly X in [-1.4, 1.4], Y in [0, 4.4], Z in [-2.0, 2.2] in local LionRoot units
      const corners = [
        [-1.4, 0, -1.8], [1.4, 0, -1.8], [-1.4, 4.5, -1.8], [1.4, 4.5, -1.8],
        [-1.4, 0, 2.1], [1.4, 0, 2.1], [-1.4, 4.5, 2.1], [1.4, 4.5, 2.1],
      ];
      let minX = Infinity, maxX = -Infinity, minY = Infinity, maxY = -Infinity;
      const v = new THREE.Vector3();
      const yaw = (num(cfg.LionYaw, 0) * Math.PI) / 180;
      const cosY = Math.cos(yaw), sinY = Math.sin(yaw);
      for (const [lx, ly, lz] of corners) {
        const rx = (lx * cosY + lz * sinY) * s + cx;
        const ry = ly * s + cy;
        const rz = (-lx * sinY + lz * cosY) * s + cz;
        v.set(rx, ry, rz).project(camera);
        const sx = (v.x * 0.5 + 0.5) * STAGE_W;
        const sy = (0.5 - v.y * 0.5) * STAGE_H;
        if (sx < minX) minX = sx;
        if (sx > maxX) maxX = sx;
        if (sy < minY) minY = sy;
        if (sy > maxY) maxY = sy;
      }
      return {
        x: (minX + maxX) * 0.5,
        y: (minY + maxY) * 0.5,
        w: Math.max(44, maxX - minX),
        h: Math.max(44, maxY - minY),
        minX, maxX, minY, maxY,
      };
    }

    function getTreeStats() {
      return treeState.instance?.getStats?.() || null;
    }

    function getLionState(lionId) {
      return lions.get(lionId)?.instance?.getState?.() || null;
    }

    function hasActiveContent() {
      return !!treeState.instance || lions.size > 0;
    }

    function dispose() {
      disposeTree();
      for (const entry of lions.values()) {
        lionsPivot.remove(entry.instance.group);
        try { entry.instance.dispose(); } catch {}
      }
      lions.clear();
      if (garlandMesh) {
        garlandMesh.geo.dispose();
        garlandMesh.mat.dispose();
        garlandMesh = null;
        garlandPoints = null;
      }
      renderer.dispose();
    }

    return {
      canvas,
      renderer,
      scene,
      camera,
      syncTree,
      syncLions,
      step,
      renderPass,
      rebuildAutoAnchors,
      getProjectedAnchors,
      screenDeltaToTreeLocalDelta,
      screenDeltaToLionDelta,
      getLionScreenBox,
      getTreeStats,
      getLionState,
      hasActiveContent,
      dispose,
    };
  }

  root.FGS3DStage = {
    STAGE_W,
    STAGE_H,
    computeCameraParams,
    selectWellSpacedCandidates,
    computeAutoAnchorsFromPaths,
    computeAutoAnchorsFromGeometry,
    computeAutoAnchors,
    createStage,
    getRegistry,
  };
})(typeof globalThis !== 'undefined' ? globalThis : window);
