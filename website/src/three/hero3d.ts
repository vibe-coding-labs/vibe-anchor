/**
 * 首屏 3D 等距场景：锚点（anchor）装置 + 悬浮终端屏幕 + 数据流粒子。
 *
 * 叙事：vibe-anchor 把多个 AI 会话"锚"在中央的 tmux server 上——
 * 屏幕围绕锚点悬浮，状态在 working / idle / retrying 之间切换；
 * 数据粒子沿曲线从锚流向各屏幕，表示会话持续运行。
 *
 * 全部用基础几何 + CanvasTexture 现场绘制，不加载任何外部模型/贴图。
 */
import * as THREE from 'three';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';
import type { SceneDef, SceneContext } from './sceneBase';

const SANS =
  '-apple-system, BlinkMacSystemFont, "PingFang SC", "Segoe UI", "Helvetica Neue", sans-serif';
const MONO = '"SF Mono", "JetBrains Mono", Menlo, Consolas, "DejaVu Sans Mono", monospace';

const STATES = [
  { name: 'working', color: '#f59e0b', label: '运行中', session: 'va-vibe-anchor-2', launcher: 'claude' },
  { name: 'working', color: '#f59e0b', label: '运行中', session: 'va-kernel-1', launcher: 'cc-agent' },
  { name: 'idle', color: '#34d399', label: '等待指令', session: 'va-api-gateway-1', launcher: 'codex' },
  { name: 'retrying', color: '#a78bfa', label: 'API 重试中', session: 'va-etl-pipeline-3', launcher: 'opencode' },
  { name: 'idle', color: '#34d399', label: '等待指令', session: 'va-docs-site-1', launcher: 'claude' },
  { name: 'working', color: '#f59e0b', label: '运行中', session: 'va-agent-runner-4', launcher: 'gemini' },
];

function makeScreenCanvas(stateIdx: number): HTMLCanvasElement {
  const w = 512;
  const h = 320;
  const c = document.createElement('canvas');
  c.width = w;
  c.height = h;
  const ctx = c.getContext('2d')!;
  const st = STATES[stateIdx % STATES.length];
  // 背景
  const g = ctx.createLinearGradient(0, 0, 0, h);
  g.addColorStop(0, '#0b1219');
  g.addColorStop(1, '#070b10');
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, w, h);
  // 顶部栏
  ctx.fillStyle = '#121c27';
  ctx.fillRect(0, 0, w, 44);
  ctx.fillStyle = '#2a3b50';
  ctx.beginPath();
  ctx.arc(26, 22, 7, 0, Math.PI * 2);
  ctx.fill();
  ctx.fillStyle = '#e6edf5';
  ctx.font = `bold 18px ${SANS}`;
  ctx.fillText('vibe-anchor', 44, 29);
  ctx.fillStyle = '#7f93a8';
  ctx.font = `12px ${MONO}`;
  ctx.fillText('tmux -L va', w - 116, 28);

  // 会话行
  ctx.font = `13px ${MONO}`;
  for (let i = 0; i < 5; i++) {
    const y = 74 + i * 44;
    const s = STATES[(stateIdx + i) % STATES.length];
    ctx.fillStyle = i === 0 ? '#0f1b27' : 'transparent';
    if (i === 0) {
      ctx.beginPath();
      ctx.roundRect(14, y - 22, w - 28, 38, 8);
      ctx.fill();
    }
    ctx.fillStyle = s.color;
    ctx.beginPath();
    ctx.arc(30, y - 3, 5, 0, Math.PI * 2);
    ctx.fill();
    ctx.fillStyle = '#c9d6e4';
    ctx.fillText(s.session.padEnd(22).slice(0, 22), 46, y + 2);
    ctx.fillStyle = '#6f8399';
    ctx.fillText(s.launcher, 310, y + 2);
    ctx.fillStyle = s.color;
    ctx.fillText(s.label, 386, y + 2);
  }
  // 底部状态栏
  ctx.fillStyle = '#121c27';
  ctx.fillRect(0, h - 34, w, 34);
  ctx.fillStyle = st.color;
  ctx.beginPath();
  ctx.arc(24, h - 17, 5, 0, Math.PI * 2);
  ctx.fill();
  ctx.fillStyle = '#93a4b8';
  ctx.font = `12px ${MONO}`;
  ctx.fillText(`${st.name} · ${st.label} · ${st.session}`, 38, h - 12);
  ctx.fillStyle = '#38bdf8';
  ctx.fillText('▸ auto', w - 76, h - 12);
  return c;
}

function makeLabelCanvas(text: string, sub: string, color: string): HTMLCanvasElement {
  const c = document.createElement('canvas');
  c.width = 512;
  c.height = 96;
  const ctx = c.getContext('2d')!;
  ctx.clearRect(0, 0, 512, 96);
  ctx.fillStyle = 'rgba(10,16,22,0.82)';
  ctx.beginPath();
  ctx.roundRect(6, 12, 500, 72, 16);
  ctx.fill();
  ctx.strokeStyle = color;
  ctx.lineWidth = 2;
  ctx.stroke();
  ctx.fillStyle = color;
  ctx.beginPath();
  ctx.arc(38, 48, 8, 0, Math.PI * 2);
  ctx.fill();
  ctx.fillStyle = '#e6edf5';
  ctx.font = `bold 24px ${SANS}`;
  ctx.fillText(text, 60, 46);
  ctx.fillStyle = '#8696aa';
  ctx.font = `15px ${MONO}`;
  ctx.fillText(sub, 60, 70);
  return c;
}

export const hero3dDef: SceneDef = {
  cameraPos: [0, 2.6, 9.2],
  cameraLookAt: [0, 0.2, 0],
  fov: 42,
  background: 0x070c12,
  build(ctx: SceneContext) {
    const { scene, camera } = ctx;

    // 灯光
    scene.add(new THREE.AmbientLight(0x8aa4c0, 0.55));
    const key = new THREE.DirectionalLight(0xffffff, 1.5);
    key.position.set(4, 8, 6);
    scene.add(key);
    const rim = new THREE.PointLight(0x38bdf8, 40, 20, 2);
    rim.position.set(-4, 2, -3);
    scene.add(rim);
    const warm = new THREE.PointLight(0xf59e0b, 26, 18, 2);
    warm.position.set(4, -1, 3);
    scene.add(warm);

    // 中心锚点装置：发光核心球 + 圆环 + 底座
    const anchor = new THREE.Group();
    const core = new THREE.Mesh(
      new THREE.IcosahedronGeometry(0.62, 1),
      new THREE.MeshStandardMaterial({
        color: 0x38bdf8,
        emissive: 0x1e8fc7,
        emissiveIntensity: 1.4,
        roughness: 0.25,
        metalness: 0.4,
      }),
    );
    anchor.add(core);
    const ringMat = new THREE.MeshStandardMaterial({
      color: 0x7dd3fc,
      emissive: 0x38bdf8,
      emissiveIntensity: 0.9,
      roughness: 0.3,
      metalness: 0.6,
    });
    const ring1 = new THREE.Mesh(new THREE.TorusGeometry(1.05, 0.055, 16, 64), ringMat);
    ring1.rotation.x = Math.PI / 2;
    anchor.add(ring1);
    const ring2 = new THREE.Mesh(new THREE.TorusGeometry(1.45, 0.035, 12, 64), ringMat.clone());
    ring2.rotation.x = Math.PI / 2.6;
    ring2.rotation.z = 0.5;
    anchor.add(ring2);
    const base = new THREE.Mesh(
      new THREE.CylinderGeometry(0.5, 0.85, 0.5, 32),
      new THREE.MeshStandardMaterial({ color: 0x1a2635, roughness: 0.6, metalness: 0.5 }),
    );
    base.position.y = -1.1;
    anchor.add(base);
    anchor.position.y = 0.15;
    scene.add(anchor);

    // 地面网格 + 反射圆盘
    const grid = new THREE.GridHelper(24, 24, 0x1f3348, 0x14212f);
    grid.position.y = -1.5;
    scene.add(grid);
    const disc = new THREE.Mesh(
      new THREE.CircleGeometry(3.2, 48),
      new THREE.MeshBasicMaterial({ color: 0x0c1a28, transparent: true, opacity: 0.7 }),
    );
    disc.rotation.x = -Math.PI / 2;
    disc.position.y = -1.48;
    scene.add(disc);

    // 终端屏幕：围绕锚点的 6 块悬浮屏
    const screens: {
      group: THREE.Group;
      mat: THREE.MeshStandardMaterial;
      tex: THREE.CanvasTexture;
      stateIdx: number;
      baseAngle: number;
      radius: number;
      y: number;
    }[] = [];
    const R = 3.5;
    for (let i = 0; i < 6; i++) {
      const angle = (i / 6) * Math.PI * 2;
      const y = i % 2 === 0 ? 1.5 : -0.35;
      const g = new THREE.Group();
      const canvas = makeScreenCanvas(i);
      const tex = new THREE.CanvasTexture(canvas);
      tex.colorSpace = THREE.SRGBColorSpace;
      const mat = new THREE.MeshStandardMaterial({
        map: tex,
        emissive: 0x1b2a3a,
        emissiveIntensity: 0.55,
        roughness: 0.45,
        metalness: 0.2,
      });
      const screen = new THREE.Mesh(new RoundedBoxGeometry(2.0, 1.25, 0.08, 4, 0.06), mat);
      g.add(screen);
      // 边框发光
      const frame = new THREE.LineSegments(
        new THREE.EdgesGeometry(new THREE.BoxGeometry(2.04, 1.29, 0.09)),
        new THREE.LineBasicMaterial({ color: 0x2c4a66, transparent: true, opacity: 0.9 }),
      );
      g.add(frame);
      g.position.set(Math.cos(angle) * R, y, Math.sin(angle) * R);
      g.lookAt(0, y * 0.5, 0);
      scene.add(g);
      screens.push({ group: g, mat, tex, stateIdx: i, baseAngle: angle, radius: R, y });

      // 连接线（锚 → 屏幕）
      const pts = [
        new THREE.Vector3(0, 0.25, 0),
        new THREE.Vector3(Math.cos(angle) * R * 0.5, y * 0.5 + 0.2, Math.sin(angle) * R * 0.5),
        new THREE.Vector3(Math.cos(angle) * R, y, Math.sin(angle) * R),
      ];
      const curve = new THREE.CatmullRomCurve3(pts);
      const line = new THREE.Line(
        new THREE.BufferGeometry().setFromPoints(curve.getPoints(24)),
        new THREE.LineBasicMaterial({ color: 0x21425c, transparent: true, opacity: 0.6 }),
      );
      scene.add(line);
    }

    // 数据流粒子：沿 6 条曲线从锚点飞向各屏幕
    const P_COUNT = 18;
    const particleGeo = new THREE.BufferGeometry();
    const positions = new Float32Array(P_COUNT * 3);
    const colors = new Float32Array(P_COUNT * 3);
    particleGeo.setAttribute('position', new THREE.BufferAttribute(positions, 3));
    particleGeo.setAttribute('color', new THREE.BufferAttribute(colors, 3));
    const particles = new THREE.Points(
      particleGeo,
      new THREE.PointsMaterial({
        size: 0.16,
        vertexColors: true,
        transparent: true,
        opacity: 0.95,
        sizeAttenuation: true,
      }),
    );
    scene.add(particles);
    const curves = screens.map((s) => {
      const pts = [
        new THREE.Vector3(0, 0.25, 0),
        new THREE.Vector3(Math.cos(s.baseAngle) * R * 0.5, s.y * 0.5 + 0.2, Math.sin(s.baseAngle) * R * 0.5),
        new THREE.Vector3(Math.cos(s.baseAngle) * R, s.y, Math.sin(s.baseAngle) * R),
      ];
      return new THREE.CatmullRomCurve3(pts);
    });
    const pColor = new THREE.Color();

    // 标题标签（浮动在锚点上方）
    const labelTex = new THREE.CanvasTexture(makeLabelCanvas('tmux -L va', 'vibe-anchor · 会话锚定', '#38bdf8'));
    labelTex.colorSpace = THREE.SRGBColorSpace;
    const labelMat = new THREE.SpriteMaterial({ map: labelTex, transparent: true, depthWrite: false });
    const label = new THREE.Sprite(labelMat);
    label.scale.set(3.4, 0.64, 1);
    label.position.set(0, 2.9, 0);
    scene.add(label);

    // 状态漂移：每块屏幕的 stateIdx 随时间变化，重绘 CanvasTexture
    const redraw = (idx: number) => {
      const s = screens[idx % screens.length];
      if (!s) return;
      s.stateIdx = (s.stateIdx + 1) % STATES.length;
      const c = makeScreenCanvas(s.stateIdx);
      const nc = new THREE.CanvasTexture(c);
      nc.colorSpace = THREE.SRGBColorSpace;
      s.tex.dispose();
      s.tex = nc;
      s.mat.map = nc;
      s.mat.needsUpdate = true;
    };

    return (elapsed: number, dt: number) => {
      // 鼠标视差
      const tx = ctx.pointer.x * 0.6;
      const ty = 2.6 + ctx.pointer.y * 0.35;
      camera.position.x += (tx - camera.position.x) * Math.min(dt * 3, 1);
      camera.position.y += (ty - camera.position.y) * Math.min(dt * 3, 1);
      camera.lookAt(0, 0.2, 0);

      // 锚点自转与呼吸
      anchor.rotation.y = elapsed * 0.5;
      core.scale.setScalar(1 + Math.sin(elapsed * 2.2) * 0.06);
      ring1.rotation.z = elapsed * 0.6;
      ring2.rotation.x = Math.PI / 2.6 + Math.sin(elapsed * 0.7) * 0.25;
      ring2.rotation.y = elapsed * 0.4;

      // 屏幕轻微浮动
      screens.forEach((s, i) => {
        s.group.position.y = s.y + Math.sin(elapsed * 0.9 + i * 1.1) * 0.08;
        s.group.rotation.z = Math.sin(elapsed * 0.6 + i) * 0.02;
      });

      // 每 ~2.4s 有一块屏幕切换状态
      const tick = Math.floor(elapsed / 2.4);
      const holder = ctx as unknown as { lastTick?: number };
      if (holder.lastTick === undefined) holder.lastTick = -1;
      if (tick !== holder.lastTick) {
        holder.lastTick = tick;
        redraw(tick % screens.length);
      }

      // 粒子流动：沿曲线循环
      const posArr = particleGeo.attributes.position.array as Float32Array;
      const colArr = particleGeo.attributes.color.array as Float32Array;
      for (let i = 0; i < P_COUNT; i++) {
        const c = curves[i % curves.length];
        const speed = 0.16 + (i % 3) * 0.05;
        const t = ((elapsed * speed + i * 0.17) % 1 + 1) % 1;
        const p = c.getPoint(t);
        posArr[i * 3] = p.x;
        posArr[i * 3 + 1] = p.y;
        posArr[i * 3 + 2] = p.z;
        // 颜色从青到琥珀
        const st = STATES[i % STATES.length];
        pColor.set(st.color);
        colArr[i * 3] = pColor.r;
        colArr[i * 3 + 1] = pColor.g;
        colArr[i * 3 + 2] = pColor.b;
      }
      particleGeo.attributes.position.needsUpdate = true;
      particleGeo.attributes.color.needsUpdate = true;

      // 地面网格淡出
      (grid.material as THREE.Material).opacity = 0.35;
    };
  },
};
