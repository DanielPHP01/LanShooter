// Модели из Blender (client/assets/*.glb). Грузятся один раз при старте; если файлов нет или не хватает деталей —
// игра остаётся на коробках. Цвет каждой детали запечён в вершины, поэтому освещение общее (один материал на все).
import * as THREE from 'three';
import { GLTFLoader } from '../vendor/loaders/GLTFLoader.js';

const REQUIRED = [];
for (const t of [0, 1]) for (const p of ['leg', 'torso', 'head', 'arms']) REQUIRED.push(`t${t}_${p}`);
for (const w of ['wpn_pistol', 'wpn_smg', 'wpn_rifle', 'wpn_sniper']) REQUIRED.push(w);
for (const t of [0, 1]) for (let w = 0; w < 4; w++) REQUIRED.push(`vm_t${t}_arms_w${w}`);

const PARTS = new Map();
let READY = false;
export const hasModels = () => READY;
export const part = (name) => PARTS.get(name) || null;

// цвет материала -> атрибут color у каждой вершины; геометрию помечаем общей, чтобы не удалять её при выходе бойца
function bake(root) {
  root.traverse((o) => {
    if (!o.isMesh) return;
    const g = o.geometry, c = o.material.color, n = g.attributes.position.count;
    const col = new Float32Array(n * 3);
    for (let i = 0; i < n; i++) { col[i * 3] = c.r; col[i * 3 + 1] = c.g; col[i * 3 + 2] = c.b; }
    g.setAttribute('color', new THREE.BufferAttribute(col, 3));
    g.userData.shared = true;
  });
}

export async function loadModels() {
  const loader = new GLTFLoader();
  try {
    for (const file of ['actors', 'weapons']) {
      const gltf = await loader.loadAsync(`/client/assets/${file}.glb`);
      gltf.scene.children.forEach((o) => { bake(o); PARTS.set(o.name, o); });
    }
    READY = REQUIRED.every((n) => PARTS.has(n));
    if (!READY) console.warn('в моделях не хватает деталей, рисуем коробками');
  } catch (e) {
    console.warn('модели не загрузились, рисуем коробками:', e);
  }
  if (!READY) PARTS.clear();
  return READY;
}
