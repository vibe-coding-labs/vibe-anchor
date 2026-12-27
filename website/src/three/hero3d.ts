/**
 * 首屏 3D：vibe-anchor 的结构图（不是装饰动画）。
 *
 * 从左到右三层，全部带真实标签：
 *   你的终端（SSH / mosh / 本地）  ──attach/detach──▶  独立 tmux server（tmux -L va）
 *                                                    └──▶ 3 个锚定会话（真实会话名 + 状态）
 *
 * 循环动画：连接 → 运行 → SSH 断线（连接变红、终端变灰，但 tmux server 和会话卡原样继续转）
 *          → 重连（恢复流动）。每一步直接对应产品「断线不丢」的机制。
 */
import * as THREE from 'three';
import type { SceneContext, SceneDef } from './sceneBase';
import { MONO, PALETTE, SANS, drawDot, makePanel, makePillTexture, makeTexture, roundRect } from './canvas';

const SESSIONS = [
  { name: 'va-vibe-anchor-2', state: 'working', color: PALETTE.working, label: '运行中' },
  { name: 'va-api-server-1', state: 'idle', color: PALETTE.idle, label: '等待指令' },
  { name: 'va-data-etl-3', state: 'retrying', color: PALETTE.retrying, label: 'API 重试' },
] as const;

function drawTerminalCanvas(connected: boolean): THREE.CanvasTexture {
  return makeTexture(560, 520, (ctx, w, h) => {
    ctx.clearRect(0, 0, w, h);
    // 卡片底
    roundRect(ctx, 8, 8, w - 16, h - 16, 28);
    ctx.fillStyle = PALETTE.card;
    ctx.fill();
    ctx.lineWidth = connected ? 4 : 5;
    ctx.strokeStyle = connected ? PALETTE.ink : PALETTE.red;
    ctx.stroke();
    // 顶栏
    ctx.fillStyle = connected ? PALETTE.ink : PALETTE.red;
    ctx.fillRect(8, 8, w - 16, 74);
    ctx.fillStyle = '#ffffff';
    ctx.font = `800 32px ${SANS}`;
    ctx.textBaseline = 'middle';
    ctx.fillText('你的终端', 34, 47);
    ctx.font = `700 22px ${MONO}`;
    ctx.textAlign = 'right';
    ctx.fillText('SSH / mosh / 本地', w - 34, 47);
    ctx.textAlign = 'left';
    // 终端内容
    ctx.font = `26px ${MONO}`;
    const lines = connected
      ? [
          { t: '$ ssh dev@host', c: PALETTE.muted },
          { t: '$ vc new claude', c: PALETTE.ink },
          { t: '$ vc list', c: PALETTE.ink },
        ]
      : [
          { t: '$ ssh dev@host', c: PALETTE.muted },
          { t: 'Connection to host closed.', c: PALETTE.red },
          { t: 'by remote host (network down)', c: PALETTE.red },
        ];
    lines.forEach((ln, i) => {
      ctx.fillStyle = ln.c;
      ctx.fillText(ln.t, 36, 156 + i * 58);
    });
    // 光标
    if (connected) {
      ctx.fillStyle = PALETTE.brand;
      ctx.fillRect(36, 300, 14, 30);
    }
    // 底部状态
    ctx.font = `700 26px ${SANS}`;
    ctx.fillStyle = connected ? PALETTE.green : PALETTE.red;
    drawDot(ctx, 46, h - 74, 12, connected ? PALETTE.green : PALETTE.red);
    ctx.fillText(connected ? 'SSH 已连接' : 'SSH 已断开 — 会话在机器上照常跑', 74, h - 70);
  });
}

function drawServerCanvas(connected: boolean): THREE.CanvasTexture {
  return makeTexture(600, 620, (ctx, w, h) => {
    ctx.clearRect(0, 0, w, h);
    roundRect(ctx, 8, 8, w - 16, h - 16, 28);
    ctx.fillStyle = PALETTE.brandSoft;
    ctx.fill();
    ctx.lineWidth = 5;
    ctx.strokeStyle = PALETTE.brand;
    ctx.stroke();
    // 标题
    ctx.fillStyle = PALETTE.brandDark;
    ctx.font = `800 34px ${SANS}`;
    ctx.textBaseline = 'middle';
    ctx.fillText('独立 tmux server', 34, 56);
    ctx.font = `700 24px ${MONO}`;
    ctx.fillStyle = PALETTE.brandDark;
    ctx.fillText('tmux -L va · socket va', 34, 102);
    // 分隔线
    ctx.strokeStyle = 'rgba(225,29,46,0.28)';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(28, 132);
    ctx.lineTo(w - 28, 132);
    ctx.stroke();
    // 会话行
    SESSIONS.forEach((s, i) => {
      const y = 172 + i * 104;
      roundRect(ctx, 28, y, w - 56, 84, 16);
      ctx.fillStyle = PALETTE.card;
      ctx.fill();
      ctx.lineWidth = 2;
      ctx.strokeStyle = PALETTE.line;
      ctx.stroke();
      drawDot(ctx, 62, y + 42, 12, s.color);
      ctx.fillStyle = PALETTE.ink;
      ctx.font = `700 24px ${MONO}`;
      ctx.textAlign = 'left';
      ctx.fillText(s.name, 92, y + 42);
      ctx.fillStyle = s.color;
      ctx.font = `700 20px ${SANS}`;
      ctx.textAlign = 'right';
      ctx.fillText(s.label, w - 48, y + 42);
      ctx.textAlign = 'left';
    });
    // 底部说明
    ctx.font = `700 24px ${SANS}`;
    ctx.textAlign = 'center';
    ctx.fillStyle = connected ? PALETTE.muted : PALETTE.brandDark;
    ctx.fillText(
      connected ? '终端只是客户端，断了不影响这里' : 'SSH 断了：进程照常运行，状态不变',
      w / 2,
      h - 44,
    );
  });
}

export const hero3dDef: SceneDef = {
  cameraPos: [0, 0.35, 6.6],
  cameraLookAt: [0, 0.05, 0],
  fov: 36,
  background: 0xf4f6f8,
  fit: () => (typeof window !== 'undefined' && window.innerWidth <= 680 ? { width: 5.0, height: 2.25 } : { width: 7.4, height: 3.0 }),
  build(ctx: SceneContext) {
    const { scene, camera } = ctx;
    scene.add(new THREE.AmbientLight(0xffffff, 1.2));
    const key = new THREE.DirectionalLight(0xffffff, 1.1);
    key.position.set(3, 6, 7);
    scene.add(key);

    // 三列布局
    const X = { terminal: -2.62, server: 0, sessions: 2.62 };

    // 左：终端卡片
    const termTexConnected = drawTerminalCanvas(true);
    const termTexDown = drawTerminalCanvas(false);
    const terminal = makePanel(termTexConnected, 1.95, 1.81);
    terminal.position.set(X.terminal, 0.05, 0);
    scene.add(terminal);

    // 中：tmux server 面板（连接/断线两张贴图，底部说明随状态切换）
    const serverTexConnected = drawServerCanvas(true);
    const serverTexDown = drawServerCanvas(false);
    const server = makePanel(serverTexConnected, 2.35, 2.43);
    server.position.set(X.server, 0.05, 0);
    scene.add(server);

    // 右：会话列表面板（在 server 面板画了三个会话；右侧再画「会话数 + 说明」避免重复）
    const rightTex = makeTexture(460, 620, (ctx, w, h) => {
      ctx.clearRect(0, 0, w, h);
      roundRect(ctx, 8, 8, w - 16, h - 16, 28);
      ctx.fillStyle = PALETTE.card;
      ctx.fill();
      ctx.lineWidth = 3;
      ctx.strokeStyle = PALETTE.line;
      ctx.stroke();
      ctx.fillStyle = PALETTE.ink;
      ctx.font = `800 30px ${SANS}`;
      ctx.textBaseline = 'middle';
      ctx.fillText('3 个锚定会话', 32, 58);
      ctx.fillStyle = PALETTE.muted;
      ctx.font = `700 21px ${SANS}`;
      ctx.fillText('按目录隔离 · 可多会话', 32, 100);
      const rows: [string, string, string][] = [
        ['claude', 'auto', '2 分钟'],
        ['codex', 'hold', '18 分钟'],
        ['opencode', 'auto', '1 分钟'],
      ];
      rows.forEach((r, i) => {
        const y = 150 + i * 110;
        roundRect(ctx, 26, y, w - 52, 88, 16);
        ctx.fillStyle = PALETTE.bg;
        ctx.fill();
        ctx.strokeStyle = PALETTE.lineSoft;
        ctx.lineWidth = 2;
        ctx.stroke();
        ctx.fillStyle = PALETTE.ink;
        ctx.font = `700 23px ${MONO}`;
        ctx.fillText(r[0], 44, y + 30);
        ctx.fillStyle = PALETTE.muted;
        ctx.font = `700 19px ${SANS}`;
        ctx.fillText(`mode ${r[1]} · idle ${r[2]}`, 44, y + 64);
      });
      ctx.fillStyle = PALETTE.brandDark;
      ctx.font = `800 24px ${SANS}`;
      ctx.fillText('vc list 一表看全 · vc <目标> 接管', 28, h - 54);
    });
    const sessionsPanel = makePanel(rightTex, 1.75, 2.43);
    sessionsPanel.position.set(X.sessions, 0.05, 0);
    scene.add(sessionsPanel);

    // 连接线（终端 ↔ server ↔ 会话列）
    const wireMat = new THREE.LineBasicMaterial({ color: 0xe11d2e });
    const wireLeft = new THREE.Line(
      new THREE.BufferGeometry().setFromPoints([
        new THREE.Vector3(X.terminal + 0.98, 0.05, 0),
        new THREE.Vector3(X.server - 1.18, 0.05, 0),
      ]),
      wireMat,
    );
    scene.add(wireLeft);
    const wireRight = new THREE.Line(
      new THREE.BufferGeometry().setFromPoints([
        new THREE.Vector3(X.server + 1.18, 0.05, 0),
        new THREE.Vector3(X.sessions - 0.88, 0.05, 0),
      ]),
      wireMat,
    );
    scene.add(wireRight);

    // 流动粒子（只在 SSH 连接时流动）
    const PK = 10;
    const pGeo = new THREE.BufferGeometry();
    const pPos = new Float32Array(PK * 3);
    pGeo.setAttribute('position', new THREE.BufferAttribute(pPos, 3));
    const packets = new THREE.Points(
      pGeo,
      new THREE.PointsMaterial({ color: 0xe11d2e, size: 0.11, sizeAttenuation: true }),
    );
    scene.add(packets);

    // 标签：连接方式
    const attachTex = makePillTexture('attach / detach', PALETTE.brandDark, { width: 420 });
    const attachLabel = new THREE.Sprite(
      new THREE.SpriteMaterial({ map: attachTex, transparent: true, depthWrite: false }),
    );
    attachLabel.scale.set(1.2, 0.27, 1);
    attachLabel.position.set((X.terminal + X.server) / 2, 1.28, 0);
    scene.add(attachLabel);

    const toSessionsTex = makePillTexture('会话进程持续运行', PALETTE.muted, { width: 500 });
    const toSessionsLabel = new THREE.Sprite(
      new THREE.SpriteMaterial({ map: toSessionsTex, transparent: true, depthWrite: false }),
    );
    toSessionsLabel.scale.set(1.2, 0.27, 1);
    toSessionsLabel.position.set((X.server + X.sessions) / 2, 1.28, 0);
    scene.add(toSessionsLabel);

    // 顶部状态胶囊（循环：连接 → 运行 → 断线 → 重连）
    const statusMat = new THREE.SpriteMaterial({
      map: makePillTexture('SSH 连接 · 会话运行中', PALETTE.green, { width: 700 }),
      transparent: true,
      depthWrite: false,
    });
    const status = new THREE.Sprite(statusMat);
    status.scale.set(2.8, 0.42, 1);
    status.position.set(0, 1.72, 0);
    scene.add(status);

    const setStatus = (text: string, color: string) => {
      const tex = makePillTexture(text, color, { width: 700 });
      statusMat.map?.dispose();
      statusMat.map = tex;
      statusMat.needsUpdate = true;
    };

    // 循环：0-2.4 连接 2.4-4.8 运行 4.8-8.4 断线 8.4-10.4 重连
    const CYCLE = 10.4;
    let lastPhase = -1;
    let lastTermConnected = true;

    // 窄屏（手机）：只保留「终端 → tmux server」两列并放大，保证文字可读
    let compact = false;
    const applyLayout = () => {
      const want = typeof window !== 'undefined' && window.innerWidth <= 680;
      if (want === compact) return;
      compact = want;
      sessionsPanel.visible = !compact;
      toSessionsLabel.visible = !compact;
      wireRight.visible = !compact;
      if (compact) {
        terminal.position.x = -1.32;
        server.position.x = 0.98;
        terminal.scale.setScalar(0.92);
        server.scale.setScalar(0.9);
        attachLabel.position.set(-0.17, 1.38, 0);
        status.position.y = 1.72;
      } else {
        terminal.position.x = X.terminal;
        server.position.x = X.server;
        terminal.scale.setScalar(1);
        server.scale.setScalar(1);
        attachLabel.position.set((X.terminal + X.server) / 2, 1.28, 0);
        status.position.y = 1.72;
      }
    };

    return (elapsed: number, dt: number) => {
      applyLayout();
      const t = elapsed % CYCLE;
      const phase = t < 2.4 ? 0 : t < 4.8 ? 1 : t < 8.4 ? 2 : 3;
      const connected = phase !== 2;
      if (phase !== lastPhase) {
        lastPhase = phase;
        if (phase === 0) setStatus('SSH 连接 · 会话运行中', PALETTE.green);
        if (phase === 1) setStatus('SSH 连接 · 会话运行中', PALETTE.green);
        if (phase === 2) setStatus('SSH 断开 · 会话照常运行', PALETTE.red);
        if (phase === 3) setStatus('SSH 重连 · vc 一把接回', PALETTE.brandDark);
      }
      if (connected !== lastTermConnected) {
        lastTermConnected = connected;
        const mat = terminal.material as THREE.MeshBasicMaterial;
        mat.map = connected ? termTexConnected : termTexDown;
        mat.needsUpdate = true;
        const smat = server.material as THREE.MeshBasicMaterial;
        smat.map = connected ? serverTexConnected : serverTexDown;
        smat.needsUpdate = true;
      }

      // 相机轻微视差
      camera.position.x += (ctx.pointer.x * 0.3 - camera.position.x) * Math.min(dt * 2.4, 1);
      camera.position.y += (0.35 + ctx.pointer.y * 0.18 - camera.position.y) * Math.min(dt * 2.4, 1);
      camera.lookAt(0, 0.05, 0);

      // 断线时左侧连线变红闪烁，右侧连线保持（会话仍在跑）
      wireMat.color.setHex(connected ? 0xe11d2e : 0xdc2626);
      (wireLeft.material as THREE.LineBasicMaterial).opacity = connected
        ? 1
        : 0.35 + 0.35 * Math.abs(Math.sin(elapsed * 6));

      // 粒子：沿 terminal→server→sessions 流动；断线时从终端这一跳消失，但 server→会话 照常流动
      const arr = pGeo.attributes.position.array as Float32Array;
      const x0 = X.terminal + 0.98;
      const x1 = X.sessions - 0.88;
      for (let i = 0; i < PK; i++) {
        const seg = i < 5 ? 0 : 1; // 0=终端→server, 1=server→sessions
        const xa = seg === 0 ? x0 : X.server + 1.18;
        const xb = seg === 0 ? X.server - 1.18 : x1;
        if (seg === 0 && !connected) {
          arr[i * 3 + 1] = -99;
          continue;
        }
        if (compact && seg === 1) {
          arr[i * 3 + 1] = -99;
          continue;
        }
        const u = (((elapsed * 0.55 + i * 0.19) % 1) + 1) % 1;
        arr[i * 3] = xa + (xb - xa) * u;
        arr[i * 3 + 1] = 0.05 + Math.sin(u * Math.PI) * 0.08;
        arr[i * 3 + 2] = 0.06;
      }
      pGeo.attributes.position.needsUpdate = true;
      const pm = packets.material as THREE.PointsMaterial;
      pm.opacity = 1;
      // 断线时粒子仍沿 server→sessions 流动（会话照常跑）
      wireRight.visible = true;
    };
  },
};
