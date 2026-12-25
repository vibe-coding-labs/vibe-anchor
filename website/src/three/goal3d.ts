/**
 * Goal 闭环 3D 场景：轨道上的任务节点逐个点亮——
 * 阶段门控 → validate 连续轮次 → 证据 → achieve。
 * 未通过的门显示红色屏障；全部通过时整条轨道亮起。
 */
import * as THREE from 'three';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';
import type { SceneDef, SceneContext } from './sceneBase';

const STEPS = [
  { label: '阶段门控', detail: 'phase 全部 passed' },
  { label: 'validate', detail: '连续通过 2/2 轮' },
  { label: '证据', detail: '逐条可复核' },
  { label: 'achieve', detail: '任务完成 ✓' },
] as const;

function makeStepSprite(label: string, detail: string, color: string): THREE.Sprite {
  const c = document.createElement('canvas');
  c.width = 512;
  c.height = 128;
  const ctx = c.getContext('2d')!;
  ctx.fillStyle = 'rgba(10,16,22,0.9)';
  ctx.beginPath();
  ctx.roundRect(4, 6, 504, 116, 18);
  ctx.fill();
  ctx.strokeStyle = color;
  ctx.lineWidth = 3;
  ctx.stroke();
  ctx.fillStyle = color;
  ctx.font = 'bold 44px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
  ctx.fillText(label, 28, 62);
  ctx.fillStyle = '#93a4b8';
  ctx.font = '25px ui-monospace, Menlo, monospace';
  ctx.fillText(detail, 28, 104);
  const tex = new THREE.CanvasTexture(c);
  tex.colorSpace = THREE.SRGBColorSpace;
  const mat = new THREE.SpriteMaterial({ map: tex, transparent: true, depthWrite: false });
  const sp = new THREE.Sprite(mat);
  sp.scale.set(2.5, 0.625, 1);
  return sp;
}

export const goal3dDef: SceneDef = {
  cameraPos: [0, 2.4, 8.6],
  cameraLookAt: [0, 0.35, 0],
  fov: 42,
  background: 0x070c12,
  build(ctx: SceneContext) {
    const { scene, camera } = ctx;
    scene.add(new THREE.AmbientLight(0x8aa4c0, 0.62));
    const key = new THREE.DirectionalLight(0xffffff, 1.35);
    key.position.set(3, 8, 6);
    scene.add(key);
    const glow = new THREE.PointLight(0x38bdf8, 24, 18, 2);
    glow.position.set(0, 2.5, 3);
    scene.add(glow);

    // 轨道环
    const track = new THREE.Mesh(
      new THREE.TorusGeometry(4.8, 0.06, 14, 96),
      new THREE.MeshStandardMaterial({
        color: 0x1d3348,
        emissive: 0x123a54,
        emissiveIntensity: 0.5,
        roughness: 0.4,
        metalness: 0.5,
      }),
    );
    track.rotation.x = Math.PI / 2;
    track.position.y = -0.6;
    scene.add(track);

    // 4 个任务节点沿轨道分布
    const nodes: {
      group: THREE.Group;
      core: THREE.Mesh;
      mat: THREE.MeshStandardMaterial;
      sprite: THREE.Sprite;
      angle: number;
    }[] = [];
    const R = 4.8;
    const baseColors = [0x38bdf8, 0x38bdf8, 0xf59e0b, 0x34d399];
    for (let i = 0; i < STEPS.length; i++) {
      const angle = -Math.PI / 2 + (i - 1.5) * 0.55; // 弧形排开
      const x = Math.cos(angle) * R * 0.75;
      const z = Math.sin(angle) * R * 0.42;
      const g = new THREE.Group();
      const mat = new THREE.MeshStandardMaterial({
        color: baseColors[i],
        emissive: baseColors[i],
        emissiveIntensity: 0.25,
        roughness: 0.35,
        metalness: 0.5,
      });
      const core = new THREE.Mesh(new RoundedBoxGeometry(1.0, 1.0, 1.0, 4, 0.12), mat);
      g.add(core);
      const base = new THREE.Mesh(
        new THREE.CylinderGeometry(0.55, 0.75, 0.25, 24),
        new THREE.MeshStandardMaterial({ color: 0x18242f, roughness: 0.6 }),
      );
      base.position.y = -0.75;
      g.add(base);
      const sprite = makeStepSprite(STEPS[i].label, STEPS[i].detail, '#5f7a93');
      // 相邻节点标签上下错层，避免串到一起
      sprite.position.set(0, i % 2 === 0 ? 1.8 : 2.7, 0);
      
      g.add(sprite);
      g.position.set(x, 0.1, z);
      scene.add(g);
      nodes.push({ group: g, core, mat, sprite, angle });
    }

    // 门屏障：节点之间的红色光墙（未通过时显示）
    const gates: THREE.Mesh[] = [];
    for (let i = 0; i < 3; i++) {
      const a = nodes[i].group.position;
      const b = nodes[i + 1].group.position;
      const mid = a.clone().add(b).multiplyScalar(0.5);
      const len = a.distanceTo(b);
      const wall = new THREE.Mesh(
        new THREE.BoxGeometry(len * 0.85, 1.05, 0.04),
        new THREE.MeshBasicMaterial({ color: 0xf87171, transparent: true, opacity: 0.0 }),
      );
      wall.position.copy(mid);
      wall.position.y += 0.15;
      wall.lookAt(mid.x, mid.y + 0.15, mid.z + 1);
      scene.add(wall);
      gates.push(wall);
    }

    // 完成时的上升粒子
    const N = 60;
    const pGeo = new THREE.BufferGeometry();
    const pPos = new Float32Array(N * 3);
    for (let i = 0; i < N; i++) {
      pPos[i * 3] = (Math.random() - 0.5) * 8;
      pPos[i * 3 + 1] = Math.random() * 3 - 0.5;
      pPos[i * 3 + 2] = (Math.random() - 0.5) * 4;
    }
    pGeo.setAttribute('position', new THREE.BufferAttribute(pPos, 3));
    const sparks = new THREE.Points(
      pGeo,
      new THREE.PointsMaterial({ color: 0x34d399, size: 0.12, transparent: true, opacity: 0 }),
    );
    scene.add(sparks);

    const cycle = 12; // 每步 3 秒：step 0..3 依次点亮
    let lastStep = -1;

    return (elapsed: number, dt: number) => {
      const t = elapsed % cycle;
      const step = Math.min(3, Math.floor(t / 3));
      const stepProgress = (t % 3) / 3;

      // 相机视差
      camera.position.x += (ctx.pointer.x * 0.7 - camera.position.x) * Math.min(dt * 2.4, 1);
      camera.position.y += (2.4 + ctx.pointer.y * 0.4 - camera.position.y) * Math.min(dt * 2.4, 1);
      camera.lookAt(0, 0.35, 0);

      track.rotation.z = elapsed * 0.12;

      nodes.forEach((n, i) => {
        const lit = i <= step;
        const isCurrent = i === step;
        const targetEm = lit ? (isCurrent ? 1.0 + Math.sin(elapsed * 5) * 0.25 : 0.8) : 0.15;
        n.mat.emissiveIntensity += (targetEm - n.mat.emissiveIntensity) * Math.min(dt * 5, 1);
        const targetScale = lit ? 1 + (isCurrent ? 0.08 * Math.sin(elapsed * 4) : 0) : 0.85;
        n.core.scale.setScalar(n.core.scale.x + (targetScale - n.core.scale.x) * Math.min(dt * 6, 1));
        n.core.rotation.y = elapsed * (lit ? 0.9 : 0.25) + i;
        n.core.rotation.x = Math.sin(elapsed * 0.6 + i) * 0.25;
        n.group.position.y = 0.1 + (lit ? Math.sin(elapsed * 1.5 + i) * 0.06 : 0);
      });

      // 门：当前步之前已通过 → 绿色淡出；当前步 → 红色屏障闪烁；之后 → 隐藏
      gates.forEach((w, i) => {
        const m = w.material as THREE.MeshBasicMaterial;
        if (i < step) {
          m.color.setHex(0x34d399);
          m.opacity = 0.06;
        } else if (i === step) {
          m.color.setHex(0xf87171);
          m.opacity = 0.22 + 0.16 * Math.abs(Math.sin(elapsed * 4));
        } else {
          m.opacity = 0.0;
        }
      });

      // 全部通过（step 3 且接近结尾）→ 粒子上升
      const done = step === 3 && stepProgress > 0.25;
      const sparkMat = sparks.material as THREE.PointsMaterial;
      sparkMat.opacity += ((done ? 0.8 : 0) - sparkMat.opacity) * Math.min(dt * 3, 1);
      if (done) {
        const arr = pGeo.attributes.position.array as Float32Array;
        for (let i = 0; i < N; i++) {
          arr[i * 3 + 1] += dt * 0.5;
          if (arr[i * 3 + 1] > 3.2) arr[i * 3 + 1] = -0.5;
        }
        pGeo.attributes.position.needsUpdate = true;
      }
      glow.intensity = 18 + (done ? 18 : 0) + Math.sin(elapsed * 2) * 4;
      void lastStep;
    };
  },
};
