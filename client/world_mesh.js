// Меши карты: по одному на материал, свет запечён в цвета вершин, MeshBasicMaterial — почти бесплатно для видеокарты.
import * as THREE from 'three';
import { buildGeometry, bakeColors } from '../shared/mapgeom.js';
import { texture } from './textures.js';

export function buildWorldMeshes(map, world, scene) {
  const t0 = performance.now();
  const geom = buildGeometry(map, world, 0.5);
  const cols = bakeColors(map, world, geom);
  let k = 0;
  const meshes = [];
  for (const g of geom.groups) {
    const n = g.pos.length / 3;
    const bg = new THREE.BufferGeometry();
    bg.setAttribute('position', new THREE.Float32BufferAttribute(g.pos, 3));
    bg.setAttribute('uv', new THREE.Float32BufferAttribute(g.uv, 2));
    const c = new Float32Array(n * 3);
    for (let i = 0; i < n * 3; i++) c[i] = cols[k++] / 100;
    bg.setAttribute('color', new THREE.BufferAttribute(c, 3));
    bg.setIndex(n > 65535 ? new THREE.Uint32BufferAttribute(g.idx, 1) : new THREE.Uint16BufferAttribute(g.idx, 1));
    bg.computeBoundingSphere();
    const mat = new THREE.MeshBasicMaterial({ map: texture(g.mat), vertexColors: true });
    if (g.mat === 'water') { mat.transparent = true; mat.opacity = 0.8; }
    const mesh = new THREE.Mesh(bg, mat);
    mesh.matrixAutoUpdate = false;
    mesh.name = 'map:' + g.mat;
    scene.add(mesh);
    meshes.push(mesh);
  }
  // небо: сфера с градиентом
  const sky = new THREE.SphereGeometry(400, 16, 8);
  const sc = [];
  const p = sky.attributes.position;
  for (let i = 0; i < p.count; i++) {
    const y = p.getY(i) / 400;
    const t = Math.max(0, y);
    sc.push(0.85 - 0.4 * t, 0.9 - 0.25 * t, 0.98 - 0.05 * t);
  }
  sky.setAttribute('color', new THREE.Float32BufferAttribute(sc, 3));
  const skyMesh = new THREE.Mesh(sky, new THREE.MeshBasicMaterial({ vertexColors: true, side: THREE.BackSide, depthWrite: false, fog: false }));
  skyMesh.renderOrder = -1;
  scene.add(skyMesh);
  return { meshes, sky: skyMesh, verts: geom.verts, ms: Math.round(performance.now() - t0) };
}
