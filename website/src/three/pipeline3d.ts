/**
 * SSH 断线恢复 3D 场景：
 * 左侧终端节点 —(数据包)— 中央锚点（tmux server）— 右侧多会话立方体。
 * 循环：连接 → 断线（连线红色断裂、数据包消失、锚内会话仍在自转）→ 重连（恢复流动）。
 */
import * as THREE from 'three';
import { RoundedBoxGeometry } from 'three/examples/jsm/geometries/RoundedBoxGeometry.js';
import type { SceneDef, SceneContext } from './sceneBase';

export const PIPELINE_PHASES = [
  { name: 'connected', label: 'SSH 连接 · 数据流动' },
  { name: 'running', label: '长任务运行中' },
  { name: 'disconnected', label: 'SSH 断开 · 会话仍在跑' },
  { name: 'reconnected', label: '重连接管 · 同一进程' },
] as const;

function makeTextSprite(text: string, color: string): THREE.Sprite {
  const c = document.createElement('canvas');
  c.width = 512;
  c.height = 96;
  const ctx = c.getContext('2d')!;
  ctx.fillStyle = 'rgba(10,16,22,0.86)';
  ctx.beginPath();
  ctx.roundRect(4, 14, 504, 68, 14);
  ctx.fill();
  ctx.strokeStyle = color;
  ctx.lineWidth = 2;
  ctx.stroke();
  ctx.fillStyle = color;
  ctx.font = 'bold 26px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
  ctx.textAlign = 'center';
  ctx.fillText(text, 256, 58);
  const tex = new THREE.CanvasTexture(c);
  tex.colorSpace = THREE.SRGBColorSpace;
  const mat = new THREE.SpriteMaterial({ map: tex, transparent: true, depthWrite: false });
  const sp = new THREE.Sprite(mat);
  sp.scale.set(2.4, 0.45, 1);
  return sp;
}

export const pipeline3dDef: SceneDef = {
  cameraPos: [0, 2.1, 8.2],
  cameraLookAt: [0, 0.1, 0],
  fov: 40,
  background: 0x070c12,
  build(ctx: SceneContext) {
    const { scene, camera } = ctx;

    scene.add(new THREE.AmbientLight(0x8aa4c0, 0.6));
    const key = new THREE.DirectionalLight(0xffffff, 1.4);
    key.position.set(3, 7, 6);
    scene.add(key);
    const blue = new THREE.PointLight(0x38bdf8, 30, 16, 2);
    blue.position.set(0, 1.5, 2);
    scene.add(blue);
    const red = new THREE.PointLight(0xf87171, 0, 12, 2);
    red.position.set(-2.4, 0.4, 0);
    scene.add(red);

    // 终端节点（左）：一台"电脑"
    const terminal = new THREE.Group();
    const screenMat = new THREE.MeshStandardMaterial({
      color: 0x0d1a26,
      emissive: 0x123a54,
      emissiveIntensity: 0.8,
      roughness: 0.35,
      metalness: 0.3,
    });
    const body = new THREE.Mesh(new RoundedBoxGeometry(1.9, 1.25, 0.14, 4, 0.08), screenMat);
    terminal.add(body);
    const edge = new THREE.LineSegments(
      new THREE.EdgesGeometry(new THREE.BoxGeometry(1.94, 1.29, 0.16)),
      new THREE.LineBasicMaterial({ color: 0x38bdf8, transparent: true, opacity: 0.8 }),
    );
    terminal.add(edge);
    const stand = new THREE.Mesh(
      new THREE.CylinderGeometry(0.5, 0.7, 0.12, 24),
      new THREE.MeshStandardMaterial({ color: 0x1a2635, roughness: 0.6 }),
    );
    stand.position.y = -0.85;
    terminal.add(stand);
    terminal.position.set(-3.0, 0.2, 0);
    terminal.rotation.y = 0.35;
    scene.add(terminal);

    // 中央锚点（tmux server）
    const anchor = new THREE.Group();
    const core = new THREE.Mesh(
      new THREE.IcosahedronGeometry(0.72, 1),
      new THREE.MeshStandardMaterial({
        color: 0x38bdf8,
        emissive: 0x1e8fc7,
        emissiveIntensity: 1.2,
        roughness: 0.25,
        metalness: 0.5,
      }),
    );
    anchor.add(core);
    const ringMat = new THREE.MeshStandardMaterial({
      color: 0x7dd3fc,
      emissive: 0x38bdf8,
      emissiveIntensity: 0.8,
      roughness: 0.3,
      metalness: 0.6,
    });
    const ring = new THREE.Mesh(new THREE.TorusGeometry(1.2, 0.05, 14, 64), ringMat);
    ring.rotation.x = Math.PI / 2;
    anchor.add(ring);
    const pedestal = new THREE.Mesh(
      new THREE.CylinderGeometry(0.7, 1.0, 0.35, 32),
      new THREE.MeshStandardMaterial({ color: 0x162231, roughness: 0.6, metalness: 0.5 }),
    );
    pedestal.position.y = -1.25;
    anchor.add(pedestal);
    anchor.position.set(0, 0.25, 0);
    scene.add(anchor);

    const grid = new THREE.GridHelper(22, 22, 0x1f3348, 0x14212f);
    grid.position.y = -1.6;
    (grid.material as THREE.Material).opacity = 0.3;
    scene.add(grid);

    // 右侧多会话立方体（4 个，持续自转）
    const sessions: { mesh: THREE.Mesh; baseY: number; phase: number }[] = [];
    const sessionColors = [0x34d399, 0xf59e0b, 0xa78bfa, 0x38bdf8];
    for (let i = 0; i < 4; i++) {
      const m = new THREE.Mesh(
        new RoundedBoxGeometry(0.55, 0.55, 0.55, 3, 0.06),
        new THREE.MeshStandardMaterial({
          color: sessionColors[i],
          emissive: sessionColors[i],
          emissiveIntensity: 0.45,
          roughness: 0.35,
          metalness: 0.4,
        }),
      );
      const angle = (i / 4) * Math.PI * 2 + 0.4;
      const y = 1.1 - (i % 2) * 1.9;
      m.position.set(3.3 + Math.cos(angle) * 0.7, y, Math.sin(angle) * 0.7);
      m.userData.baseY = y;
      m.userData.phase = i * 1.3;
      scene.add(m);
      sessions.push({ mesh: m, baseY: y, phase: i * 1.3 });
    }

    // 连线：终端 → 锚；锚 → 各会话
    const wireTerminalMat = new THREE.LineBasicMaterial({ color: 0x38bdf8, transparent: true, opacity: 0.9 });
    const wireTerminal = new THREE.Line(
      new THREE.BufferGeometry().setFromPoints([
        new THREE.Vector3(-2.3, 0.2, 0),
        new THREE.Vector3(-1.2, 0.3, 0),
        new THREE.Vector3(-0.7, 0.3, 0),
      ]),
      wireTerminalMat,
    );
    scene.add(wireTerminal);

    const wireSessions: THREE.Line[] = [];
    sessions.forEach((s) => {
      const line = new THREE.Line(
        new THREE.BufferGeometry().setFromPoints([
          new THREE.Vector3(0.7, 0.3, 0),
          new THREE.Vector3(1.8, s.baseY * 0.6 + 0.2, 0.3),
          new THREE.Vector3(s.mesh.position.x, s.baseY, s.mesh.position.z),
        ]),
        new THREE.LineBasicMaterial({ color: 0x2c5a78, transparent: true, opacity: 0.7 }),
      );
      scene.add(line);
      wireSessions.push(line);
    });

    // 数据包：沿终端→锚 与 锚→会话 流动
    const PK = 12;
    const pGeo = new THREE.BufferGeometry();
    const pPos = new Float32Array(PK * 3);
    pGeo.setAttribute('position', new THREE.BufferAttribute(pPos, 3));
    const packets = new THREE.Points(
      pGeo,
      new THREE.PointsMaterial({ color: 0x7dd3fc, size: 0.17, transparent: true, opacity: 0.95 }),
    );
    scene.add(packets);
    const curveIn = new THREE.CatmullRomCurve3([
      new THREE.Vector3(-2.3, 0.2, 0),
      new THREE.Vector3(-1.2, 0.3, 0),
      new THREE.Vector3(-0.7, 0.3, 0),
    ]);

    // 标签
    const labels = [
      { sp: makeTextSprite('你的终端', '#38bdf8'), pos: [-3.0, 1.35, 0] as [number, number, number] },
      { sp: makeTextSprite('tmux server · 锚', '#7dd3fc'), pos: [0, 1.75, 0] as [number, number, number] },
      { sp: makeTextSprite('多个 AI 会话', '#34d399'), pos: [3.4, 1.85, 0] as [number, number, number] },
    ];
    labels.forEach((l) => {
      l.sp.position.set(l.pos[0], l.pos[1], l.pos[2]);
      scene.add(l.sp);
    });
    const statusLabel = makeTextSprite('SSH 连接 · 数据流动', '#38bdf8');
    statusLabel.position.set(0, 3.0, 0);
    statusLabel.scale.set(3.2, 0.6, 1);
    scene.add(statusLabel);
    const statusMat = statusLabel.material as THREE.SpriteMaterial;
    const setStatus = (text: string, color: string) => {
      const c = document.createElement('canvas');
      c.width = 640;
      c.height = 96;
      const cx = c.getContext('2d')!;
      cx.fillStyle = 'rgba(10,16,22,0.86)';
      cx.beginPath();
      cx.roundRect(4, 14, 632, 68, 14);
      cx.fill();
      cx.strokeStyle = color;
      cx.lineWidth = 2;
      cx.stroke();
      cx.fillStyle = color;
      cx.font = 'bold 30px -apple-system, BlinkMacSystemFont, "PingFang SC", sans-serif';
      cx.textAlign = 'center';
      cx.fillText(text, 320, 60);
      const tex = new THREE.CanvasTexture(c);
      tex.colorSpace = THREE.SRGBColorSpace;
      statusMat.map?.dispose();
      statusMat.map = tex;
      statusMat.needsUpdate = true;
    };

    // 阶段：0-2.2 连接；2.2-4.4 运行；4.4-8.2 断线；8.2-11 重连（循环）
    const cycle = 11;
    let lastPhase = -1;

    return (elapsed: number, dt: number) => {
      const t = elapsed % cycle;
      const phase = t < 2.2 ? 0 : t < 4.4 ? 1 : t < 8.2 ? 2 : 3;
      if (phase !== lastPhase) {
        lastPhase = phase;
        setStatus(PIPELINE_PHASES[phase].label, phase === 2 ? '#f87171' : phase === 3 ? '#34d399' : '#38bdf8');
      }
      const connected = phase !== 2;

      // 相机轻微视差
      camera.position.x += (ctx.pointer.x * 0.5 - camera.position.x) * Math.min(dt * 2.5, 1);
      camera.position.y += (2.1 + ctx.pointer.y * 0.3 - camera.position.y) * Math.min(dt * 2.5, 1);
      camera.lookAt(0, 0.1, 0);

      // 锚点与核心：断线时核心继续转（会话还在跑）
      core.rotation.y = elapsed * 0.8;
      core.rotation.x = elapsed * 0.3;
      core.scale.setScalar(1 + Math.sin(elapsed * 2.4) * 0.06);
      ring.rotation.z = elapsed * (connected ? 0.7 : 0.35);
      anchor.position.y = 0.25 + Math.sin(elapsed * 1.1) * 0.05;

      // 会话立方体持续自转 + 浮动
      sessions.forEach((s) => {
        s.mesh.rotation.x = elapsed * 0.7 + s.phase;
        s.mesh.rotation.y = elapsed * 0.9 + s.phase;
        s.mesh.position.y = s.baseY + Math.sin(elapsed * 0.9 + s.phase) * 0.08;
      });

      // 断线/重连视觉：连线变红/变暗/闪烁
      const blink = connected ? 1 : 0.35 + 0.35 * Math.abs(Math.sin(elapsed * 6));
      wireTerminalMat.color.setHex(connected ? 0x38bdf8 : 0xf87171);
      wireTerminalMat.opacity = connected ? 0.9 : blink;
      terminal.rotation.y = 0.35 + Math.sin(elapsed * 0.5) * 0.06;
      (edge.material as THREE.LineBasicMaterial).color.setHex(connected ? 0x38bdf8 : 0xf87171);
      (edge.material as THREE.LineBasicMaterial).opacity = connected ? 0.8 : blink;
      red.intensity = connected ? 0 : 18 + Math.sin(elapsed * 6) * 8;
      blue.intensity = connected ? 30 : 12;

      // 数据包：只有连接时流动
      const posArr = pGeo.attributes.position.array as Float32Array;
      for (let i = 0; i < PK; i++) {
        if (i < 6) {
          // 终端 → 锚
          const tt = connected ? ((((elapsed * 0.45 + i * 0.16) % 1) + 1) % 1) : 0;
          const p = curveIn.getPoint(tt);
          posArr[i * 3] = p.x;
          posArr[i * 3 + 1] = p.y + (connected ? 0 : -99);
          posArr[i * 3 + 2] = p.z;
        } else {
          // 锚 → 会话
          const si = (i - 6) % sessions.length;
          const s = sessions[si];
          const from = new THREE.Vector3(0.7, 0.3, 0);
          const to = new THREE.Vector3(s.mesh.position.x, s.mesh.position.y, s.mesh.position.z);
          const tt = connected ? ((((elapsed * 0.5 + i * 0.13) % 1) + 1) % 1) : 0;
          posArr[i * 3] = from.x + (to.x - from.x) * tt;
          posArr[i * 3 + 1] = (from.y + (to.y - from.y) * tt) + (connected ? 0 : -99);
          posArr[i * 3 + 2] = from.z + (to.z - from.z) * tt;
        }
      }
      pGeo.attributes.position.needsUpdate = true;
      packets.visible = connected;
      wireSessions.forEach((l) => ((l.material as THREE.LineBasicMaterial).opacity = connected ? 0.7 : 0.25));

    };
  },
};
