/**
 * 产品演示 3D：SSH 断线 → 会话照常跑 → 重连接管。
 *
 * 场景是一座分层 3D 结构，全部带真实标签：
 *   左「你的终端」— 连线（数据包）— 中「tmux server · tmux -L va」— 右 3 张会话卡
 *   会话卡来自 va-vibe-anchor-2 / va-api-server-1 / va-data-etl-3，状态色与 vc list 一致。
 * 阶段循环：connected(2.6s) → running(2.4s) → disconnected(4.0s) → reconnected(2.6s)。
 * 断线时：左侧连线变红闪烁、终端变灰、数据包停摆；但 server 与会话卡保持绿色运行状态，粒子继续在 server→会话间流动。
 */
import * as THREE from 'three';
import type { SceneContext, SceneDef } from './sceneBase';
import { MONO, PALETTE, SANS, drawDot, makePanel, makePillTexture, makeTexture, roundRect } from './canvas';

export const PIPELINE_PHASES = [
  { name: 'connected', label: 'SSH 连接 · 会话运行中', color: PALETTE.green },
  { name: 'running', label: '长时间任务运行中', color: PALETTE.green },
  { name: 'disconnected', label: 'SSH 断开 · 会话仍在跑', color: PALETTE.red },
  { name: 'reconnected', label: '重连接管 · 同一进程', color: PALETTE.brandDark },
] as const;

const SESSIONS = [
  { name: 'va-vibe-anchor-2', state: 'working', label: '运行中', color: PALETTE.working },
  { name: 'va-api-server-1', state: 'idle', label: '等待指令', color: PALETTE.idle },
  { name: 'va-data-etl-3', state: 'retrying', label: 'API 重试', color: PALETTE.retrying },
] as const;

function terminalCanvas(connected: boolean): THREE.CanvasTexture {
  return makeTexture(520, 560, (ctx, w, h) => {
    ctx.clearRect(0, 0, w, h);
    roundRect(ctx, 8, 8, w - 16, h - 16, 26);
    ctx.fillStyle = PALETTE.card;
    ctx.fill();
    ctx.lineWidth = 5;
    ctx.strokeStyle = connected ? PALETTE.ink : PALETTE.red;
    ctx.stroke();
    ctx.fillStyle = connected ? PALETTE.ink : PALETTE.red;
    ctx.fillRect(8, 8, w - 16, 74);
    ctx.fillStyle = '#ffffff';
    ctx.font = `800 32px ${SANS}`;
    ctx.textBaseline = 'middle';
    ctx.fillText('你的终端', 32, 47);
    ctx.font = `26px ${MONO}`;
    const lines = connected
      ? ['$ vc new claude', '$ claude "重构支付模块"', '  working… 正在跑测试']
      : ['$ vc new claude', 'Connection closed.', '  (终端合盖 / 网络抖动)'];
    lines.forEach((t, i) => {
      ctx.fillStyle = connected ? (i === 0 ? PALETTE.ink : PALETTE.inkSoft) : PALETTE.red;
      ctx.fillText(t, 32, 158 + i * 62);
    });
    ctx.font = `800 26px ${SANS}`;
    drawDot(ctx, 44, h - 70, 12, connected ? PALETTE.green : PALETTE.red);
    ctx.fillStyle = connected ? PALETTE.green : PALETTE.red;
    ctx.fillText(connected ? 'SSH 已连接' : 'SSH 已断开', 72, h - 66);
  });
}

function serverCanvas(connected: boolean): THREE.CanvasTexture {
  return makeTexture(600, 640, (ctx, w, h) => {
    ctx.clearRect(0, 0, w, h);
    roundRect(ctx, 8, 8, w - 16, h - 16, 28);
    ctx.fillStyle = PALETTE.brandSoft;
    ctx.fill();
    ctx.lineWidth = 5;
    ctx.strokeStyle = PALETTE.brand;
    ctx.stroke();
    ctx.fillStyle = PALETTE.brandDark;
    ctx.font = `800 34px ${SANS}`;
    ctx.textBaseline = 'middle';
    ctx.fillText('tmux server（独立 socket）', 32, 56);
    ctx.font = `700 24px ${MONO}`;
    ctx.fillText('tmux -L va', 32, 104);
    ctx.strokeStyle = 'rgba(225,29,46,0.28)';
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(28, 134);
    ctx.lineTo(w - 28, 134);
    ctx.stroke();
    SESSIONS.forEach((s, i) => {
      const y = 170 + i * 104;
      roundRect(ctx, 28, y, w - 56, 84, 16);
      ctx.fillStyle = PALETTE.card;
      ctx.fill();
      ctx.strokeStyle = PALETTE.line;
      ctx.lineWidth = 2;
      ctx.stroke();
      drawDot(ctx, 62, y + 42, 12, s.color);
      ctx.fillStyle = PALETTE.ink;
      ctx.font = `700 24px ${MONO}`;
      ctx.fillText(s.name, 92, y + 42);
      ctx.fillStyle = s.color;
      ctx.font = `700 20px ${SANS}`;
      ctx.textAlign = 'right';
      ctx.fillText(s.label, w - 48, y + 42);
      ctx.textAlign = 'left';
    });
    ctx.textAlign = 'center';
    ctx.font = `800 26px ${SANS}`;
    ctx.fillStyle = connected ? PALETTE.muted : PALETTE.brandDark;
    ctx.fillText(connected ? '会话进程独立于 SSH 连接' : 'SSH 已断开 — 这里继续跑', w / 2, h - 48);
  });
}

function sessionCardCanvas(s: (typeof SESSIONS)[number], index: number): THREE.CanvasTexture {
  return makeTexture(480, 170, (ctx, w, h) => {
    ctx.clearRect(0, 0, w, h);
    roundRect(ctx, 6, 6, w - 12, h - 12, 22);
    ctx.fillStyle = PALETTE.card;
    ctx.fill();
    ctx.lineWidth = 3;
    ctx.strokeStyle = PALETTE.line;
    ctx.stroke();
    drawDot(ctx, 42, 54, 12, s.color);
    ctx.fillStyle = PALETTE.ink;
    ctx.font = `700 26px ${MONO}`;
    ctx.textBaseline = 'middle';
    ctx.fillText(s.name, 70, 54);
    ctx.fillStyle = s.color;
    ctx.font = `800 24px ${SANS}`;
    ctx.fillText(`${s.state} · ${s.label}`, 34, 118);
    ctx.fillStyle = PALETTE.muted;
    ctx.font = `700 19px ${MONO}`;
    ctx.textAlign = 'right';
    ctx.fillText(index === 1 ? 'mode hold' : 'mode auto', w - 32, 118);
    ctx.textAlign = 'left';
  });
}

export const pipeline3dDef: SceneDef = {
  cameraPos: [0, 0.9, 7.0],
  cameraLookAt: [0, 0.1, 0],
  fov: 38,
  background: 0xf4f6f8,
  fit: () => (typeof window !== 'undefined' && window.innerWidth <= 680 ? { width: 4.04, height: 1.96 } : { width: 8.6, height: 3.0 }),
  build(ctx: SceneContext) {
    const { scene, camera } = ctx;
    scene.add(new THREE.AmbientLight(0xffffff, 1.2));
    const dir = new THREE.DirectionalLight(0xffffff, 1.1);
    dir.position.set(3, 7, 6);
    scene.add(dir);

    const X = { terminal: -2.75, server: 0, cards: 2.8 };

    const termOn = terminalCanvas(true);
    const termOff = terminalCanvas(false);
    const terminal = makePanel(termOn, 2.05, 2.2);
    terminal.position.set(X.terminal, 0.05, 0.25);
    scene.add(terminal);

    const srvOn = serverCanvas(true);
    const srvOff = serverCanvas(false);
    const server = makePanel(srvOn, 2.35, 2.5);
    server.position.set(X.server, 0.05, 0);
    scene.add(server);

    // 3 张会话卡竖排（带轻微前后景深）
    const cards = SESSIONS.map((s, i) => {
      const card = makePanel(sessionCardCanvas(s, i), 1.75, 0.62);
      card.position.set(X.cards + (i === 1 ? 0.1 : 0), 0.78 - i * 0.78, i === 1 ? 0.3 : 0);
      card.rotation.y = -0.12;
      scene.add(card);
      return card;
    });

    // 连线
    const leftMat = new THREE.LineBasicMaterial({ color: 0xe11d2e });
    const wireLeft = new THREE.Line(
      new THREE.BufferGeometry().setFromPoints([
        new THREE.Vector3(X.terminal + 1.05, 0.05, 0.12),
        new THREE.Vector3(X.server - 1.2, 0.05, 0),
      ]),
      leftMat,
    );
    scene.add(wireLeft);
    const rightMat = new THREE.LineBasicMaterial({ color: 0x101418, transparent: true, opacity: 0.35 });
    const rightLines: THREE.Line[] = [];
    SESSIONS.forEach((_, i) => {
      const y = 0.78 - i * 0.78;
      const line = new THREE.Line(
        new THREE.BufferGeometry().setFromPoints([
          new THREE.Vector3(X.server + 1.2, y * 0.6 + 0.05, 0),
          new THREE.Vector3(X.cards - 0.9, y, i === 1 ? 0.3 : 0),
        ]),
        rightMat,
      );
      scene.add(line);
      rightLines.push(line);
    });

    // 数据包
    const PK = 12;
    const pGeo = new THREE.BufferGeometry();
    const pPos = new Float32Array(PK * 3);
    pGeo.setAttribute('position', new THREE.BufferAttribute(pPos, 3));
    const packets = new THREE.Points(
      pGeo,
      new THREE.PointsMaterial({ color: 0xe11d2e, size: 0.12, sizeAttenuation: true }),
    );
    scene.add(packets);

    // 标签
    const mkLabel = (text: string, color: string, w: number, pos: [number, number, number], scale = 1.35) => {
      const sp = new THREE.Sprite(
        new THREE.SpriteMaterial({
          map: makePillTexture(text, color, { width: 520 }),
          transparent: true,
          depthWrite: false,
        }),
      );
      sp.scale.set(scale, scale * 0.2, 1);
      sp.position.set(...pos);
      scene.add(sp);
      return sp;
    };
    mkLabel('SSH 连接 / 断线', PALETTE.brandDark, 420, [(X.terminal + X.server) / 2, 1.52, 0], 1.25);
    mkLabel('锚定会话（独立进程）', PALETTE.muted, 500, [(X.server + X.cards) / 2 + 0.25, 1.52, 0], 1.3);

    // 阶段状态胶囊
    const statusMat = new THREE.SpriteMaterial({
      map: makePillTexture(PIPELINE_PHASES[0].label, PIPELINE_PHASES[0].color, { width: 720 }),
      transparent: true,
      depthWrite: false,
    });
    const status = new THREE.Sprite(statusMat);
    status.scale.set(2.9, 0.43, 1);
    status.position.set(0, 1.92, 0);
    scene.add(status);
    const setStatus = (text: string, color: string) => {
      const tex = makePillTexture(text, color, { width: 720 });
      statusMat.map?.dispose();
      statusMat.map = tex;
      statusMat.needsUpdate = true;
    };

    // 循环时长：2.6 / 2.4 / 4.0 / 2.6 = 11.6s
    const CYCLE = 11.6;
    let lastPhase = -1;
    let lastConnected = true;

    // 窄屏（手机）：隐藏右侧会话卡，只保留「终端 → tmux server」并放大
    let compact = false;
    const applyLayout = () => {
      const want = typeof window !== 'undefined' && window.innerWidth <= 680;
      if (want === compact) return;
      compact = want;
      cards.forEach((c) => (c.visible = !compact));
      rightLines.forEach((l) => (l.visible = !compact));
      if (compact) {
        terminal.position.x = -1.16;
        server.position.x = 0.86;
        terminal.scale.setScalar(0.88);
        server.scale.setScalar(0.92);
        status.position.y = 1.86;
      } else {
        terminal.position.x = X.terminal;
        server.position.x = X.server;
        terminal.scale.setScalar(1);
        server.scale.setScalar(1);
        status.position.y = 1.92;
      }
    };

    return (elapsed: number, dt: number) => {
      applyLayout();
      const t = elapsed % CYCLE;
      const phase = t < 2.6 ? 0 : t < 5.0 ? 1 : t < 9.0 ? 2 : 3;
      const connected = phase !== 2;
      if (phase !== lastPhase) {
        lastPhase = phase;
        setStatus(PIPELINE_PHASES[phase].label, PIPELINE_PHASES[phase].color);
      }
      if (connected !== lastConnected) {
        lastConnected = connected;
        const tm = terminal.material as THREE.MeshBasicMaterial;
        tm.map = connected ? termOn : termOff;
        tm.needsUpdate = true;
        const sm = server.material as THREE.MeshBasicMaterial;
        sm.map = connected ? srvOn : srvOff;
        sm.needsUpdate = true;
      }

      // 相机视差
      camera.position.x += (ctx.pointer.x * 0.35 - camera.position.x) * Math.min(dt * 2.4, 1);
      camera.position.y += (0.9 + ctx.pointer.y * 0.2 - camera.position.y) * Math.min(dt * 2.4, 1);
      camera.lookAt(0, 0.1, 0);

      // 断线闪烁 / 会话卡保持稳定（轻微浮动表示活着）
      leftMat.opacity = connected ? 1 : 0.35 + 0.4 * Math.abs(Math.sin(elapsed * 6));
      cards.forEach((c, i) => {
        c.position.y = 0.78 - i * 0.78 + Math.sin(elapsed * 1.3 + i * 1.1) * 0.02;
      });

      // 数据包：终端→server 仅在连接时流动；server→会话 始终流动（会话照常跑）
      const arr = pGeo.attributes.position.array as Float32Array;
      const xa0 = X.terminal + 1.05;
      const xb0 = X.server - 1.2;
      for (let i = 0; i < PK; i++) {
        if (i < 5) {
          if (!connected) {
            arr[i * 3 + 1] = -99;
            continue;
          }
          const u = (((elapsed * 0.55 + i * 0.21) % 1) + 1) % 1;
          arr[i * 3] = xa0 + (xb0 - xa0) * u;
          arr[i * 3 + 1] = 0.05 + Math.sin(u * Math.PI) * 0.08;
          arr[i * 3 + 2] = 0.1;
        } else {
          if (compact) {
            arr[i * 3 + 1] = -99;
            continue;
          }
          const ci = (i - 5) % SESSIONS.length;
          const cy = 0.78 - ci * 0.78;
          const u = (((elapsed * 0.6 + i * 0.17) % 1) + 1) % 1;
          arr[i * 3] = X.server + 1.2 + (X.cards - 0.9 - (X.server + 1.2)) * u;
          arr[i * 3 + 1] = (cy * 0.6 + 0.05) + (cy - (cy * 0.6 + 0.05)) * u;
          arr[i * 3 + 2] = ci === 1 ? 0.35 * u : 0;
        }
      }
      pGeo.attributes.position.needsUpdate = true;

      // 断线阶段给终端/连线一点红色脉冲感
      if (!connected) {
        leftMat.color.setHex(0xdc2626);
      } else {
        leftMat.color.setHex(0xe11d2e);
      }
    };
  },
};
