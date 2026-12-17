// Меши карты: по одному на материал. Свет запечён в цвета вершин: сервер считает его при старте и отдаёт готовый буфер.
import * as THREE from 'three';
import { buildGeometry, bakeColors, mapHash, CELL, PACK } from '../shared/mapgeom.js';
import { texture } from './textures.js';

// Заголовок /bake.bin: 'LSB1', число вершин (u32), хэш карты (u32), затем Uint16 цветов.
async function fetchBake(map, verts) {
  try {
    const r = await fetch('/bake.bin', { cache: 'no-cache' });
    if (!r.ok) return null;
    const buf = await r.arrayBuffer();
    if (new TextDecoder().decode(new Uint8Array(buf, 0, 4)) !== 'LSB1') return null;
    const dv = new DataView(buf);
    if (dv.getUint32(4, true) !== verts) return null;
    if (dv.getUint32(8, true) !== (parseInt(mapHash(map), 16) >>> 0)) return null;
    const u = new Uint16Array(buf.slice(12, 12 + verts * 6));
    const out = new Float32Array(verts * 3);
    for (let i = 0; i < out.length; i++) out[i] = u[i] / PACK;
    return out;
  } catch {
    return null;
  }
}

export async function buildWorldMeshes(map, world, scene) {
  const t0 = performance.now();
  const geom = buildGeometry(map, world, CELL);
  let cols = await fetchBake(map, geom.verts);
  const fromServer = !!cols;
  if (!cols) cols = bakeColors(map, world, geom);
  let k = 0;
  const meshes = [];
  for (const g of geom.groups) {
    const n = g.pos.length / 3;
    const bg = new THREE.BufferGeometry();
    bg.setAttribute('position', new THREE.Float32BufferAttribute(g.pos, 3));
    bg.setAttribute('uv', new THREE.Float32BufferAttribute(g.uv, 2));
    bg.setAttribute('color', new THREE.BufferAttribute(cols.subarray(k, k + n * 3), 3));
    k += n * 3;
    bg.setIndex(n > 65535 ? new THREE.Uint32BufferAttribute(g.idx, 1) : new THREE.Uint16BufferAttribute(g.idx, 1));
    bg.computeBoundingSphere();
    const mat = new THREE.MeshBasicMaterial({ map: texture(g.mat), vertexColors: true });
    if (g.mat === 'water') { mat.transparent = true; mat.opacity = 0.82; }
    const mesh = new THREE.Mesh(bg, mat);
    mesh.matrixAutoUpdate = false;
    mesh.name = 'map:' + g.mat;
    scene.add(mesh);
    meshes.push(mesh);
  }

  // небо: градиент, тёплый горизонт и ореол вокруг солнца
  const L = map.sun.dir, ll = Math.hypot(L[0], L[1], L[2]);
  const sun = [L[0] / ll, L[1] / ll, L[2] / ll];
  const sky = new THREE.SphereGeometry(400, 32, 16);
  const p = sky.attributes.position, sc = new Float32Array(p.count * 3);
  const zen = [0.34, 0.55, 0.86], hor = [0.8, 0.83, 0.84], ground = [0.36, 0.34, 0.31];
  for (let i = 0; i < p.count; i++) {
    const x = p.getX(i), y = p.getY(i), z = p.getZ(i), l = Math.hypot(x, y, z);
    const dx = x / l, dy = y / l, dz = z / l;
    let c;
    if (dy < 0) c = ground;
    else {
      const t = Math.pow(dy, 0.5);
      c = [mix(hor[0], zen[0], t), mix(hor[1], zen[1], t), mix(hor[2], zen[2], t)];
    }
    const sd = Math.max(0, dx * sun[0] + dy * sun[1] + dz * sun[2]);
    const glow = Math.pow(sd, 60) * 1.1 + Math.pow(sd, 8) * 0.14;
    sc[i * 3] = c[0] + glow; sc[i * 3 + 1] = c[1] + glow * 0.93; sc[i * 3 + 2] = c[2] + glow * 0.72;
  }
  sky.setAttribute('color', new THREE.BufferAttribute(sc, 3));
  const skyMesh = new THREE.Mesh(sky, new THREE.MeshBasicMaterial({ vertexColors: true, side: THREE.BackSide, depthWrite: false, fog: false }));
  skyMesh.renderOrder = -1;
  scene.add(skyMesh);
  return { meshes, sky: skyMesh, verts: geom.verts, ms: Math.round(performance.now() - t0), fromServer };
}

const mix = (a, b, t) => a + (b - a) * t;
