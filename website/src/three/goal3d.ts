/**
 * Goal 闭环 3D：一条水平门控流水线，不是旋转轨道装饰。
 *
 *   阶段门控 → validate 2/2 → 证据 → achieve
 *   每个节点是一张带真实文案的卡片；节点之间是门（未通过 = 红色屏障闪烁，通过 = 绿色消除）。
 *   循环依次点亮，全部通过时顶部状态变为 achieved ✓，底部粒子上升。
 */
import * as THREE from 'three';
import type { SceneContext, SceneDef } from './sceneBase';
import { MONO, PALETTE, SANS, drawDot, makePanel, makePillTexture, makeTexture, roundRect } from './canvas';

const STEPS = [
  { label: '阶段门控', detail: 'phase 5/5 passed', color: PALETTE.brandDark },
  { label: 'validate', detail: '连续通过 2/2 轮', color: PALETTE.working },
  { label: '证据', detail: '验收标准逐条可复核', color: PALETTE.retrying },
  { label: 'achieve', detail: '任务完成 ✓', color: PALETTE.green },
] as const;

function stepCanvas(i: number, passed: boolean): THREE.CanvasTexture {
  const s = STEPS[i];
  return makeTexture(440, 330, (ctx, w, h) => {
    ctx.clearRect(0, 0, w, h);
    roundRect(ctx, 8, 8, w - 16, h - 16, 26);
    ctx.fillStyle = passed ? s.color : PALETTE.card;
    ctx.fill();
    ctx.lineWidth = 6;
    ctx.strokeStyle = passed ? s.color : PALETTE.line;
    ctx.stroke();
    // 序号圆
    drawDot(ctx, 62, 72, 26, passed ? '#ffffff' : PALETTE.bg);
    ctx.fillStyle = passed ? s.color : PALETTE.muted;
    ctx.font = `800 30px ${MONO}`;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(String(i + 1), 62, 74);
    ctx.textAlign = 'left';
    // 标题
    ctx.font = `800 42px ${SANS}`;
    ctx.fillStyle = passed ? '#ffffff' : PALETTE.ink;
    ctx.fillText(s.label, 104, 74);
    // 说明
    ctx.font = `700 23px ${MONO}`;
    ctx.fillStyle = passed ? 'rgba(255,255,255,0.92)' : PALETTE.muted;
    ctx.fillText(s.detail, 40, 170);
    // 状态行
    ctx.font = `800 26px ${SANS}`;
    if (passed) {
      ctx.fillStyle = '#ffffff';
      ctx.fillText('✓ 已通过', 40, 260);
    } else {
      ctx.fillStyle = PALETTE.muted;
      ctx.fillText('待验证', 40, 260);
    }
  });
}

export const goal3dDef: SceneDef = {
  cameraPos: [0, 0.3, 9.6],
  cameraLookAt: [0, 0.05, 0],
  fov: 34,
  background: 0xf4f6f8,
  fit: () => (typeof window !== 'undefined' && window.innerWidth <= 680 ? { width: 4.3, height: 2.75 } : { width: 8.0, height: 2.4 }),
  build(ctx: SceneContext) {
    const { scene, camera } = ctx;
    scene.add(new THREE.AmbientLight(0xffffff, 1.2));
    const dir = new THREE.DirectionalLight(0xffffff, 1.0);
    dir.position.set(2, 6, 7);
    scene.add(dir);

    const XS = [-2.85, -0.95, 0.95, 2.85];
    const cards = STEPS.map((_, i) => {
      const passed = stepCanvas(i, true);
      const pending = stepCanvas(i, false);
      const mesh = makePanel(pending, 1.78, 1.34);
      mesh.position.set(XS[i], 0.05, 0);
      mesh.userData = { passed, pending };
      scene.add(mesh);
      return mesh;
    });

    // 门屏障：节点之间的竖直发光墙（红 = 未通过，绿 = 已通过）
    const gates = [0, 1, 2].map((i) => {
      const mat = new THREE.MeshBasicMaterial({ color: 0xdc2626, transparent: true, opacity: 0 });
      const wall = new THREE.Mesh(new THREE.BoxGeometry(0.06, 1.2, 0.05), mat);
      wall.position.set((XS[i] + XS[i + 1]) / 2, 0.05, 0.05);
      scene.add(wall);
      return wall;
    });

    // 连接箭头（水平线 + 小三角）
    const lineMat = new THREE.LineBasicMaterial({ color: 0x101418, transparent: true, opacity: 0.25 });
    for (let i = 0; i < 3; i++) {
      const line = new THREE.Line(
        new THREE.BufferGeometry().setFromPoints([
          new THREE.Vector3(XS[i] + 0.92, 0.05, 0),
          new THREE.Vector3(XS[i + 1] - 0.92, 0.05, 0),
        ]),
        lineMat,
      );
      scene.add(line);
    }

    // 顶部状态
    const statusMat = new THREE.SpriteMaterial({
      map: makePillTexture('T1 · 阶段门控 进行中', PALETTE.brandDark, { width: 760 }),
      transparent: true,
      depthWrite: false,
    });
    const status = new THREE.Sprite(statusMat);
    status.scale.set(2.9, 0.43, 1);
    status.position.set(0, 1.22, 0);
    scene.add(status);
    const setStatus = (text: string, color: string) => {
      const tex = makePillTexture(text, color, { width: 760 });
      statusMat.map?.dispose();
      statusMat.map = tex;
      statusMat.needsUpdate = true;
    };

    // 全部通过时的上升粒子（绿色）
    const N = 48;
    const pGeo = new THREE.BufferGeometry();
    const pPos = new Float32Array(N * 3);
    for (let i = 0; i < N; i++) {
      pPos[i * 3] = (Math.random() - 0.5) * 6.6;
      pPos[i * 3 + 1] = -1.4 + Math.random() * 0.5;
      pPos[i * 3 + 2] = 0.2 + Math.random() * 0.2;
    }
    pGeo.setAttribute('position', new THREE.BufferAttribute(pPos, 3));
    const sparks = new THREE.Points(
      pGeo,
      new THREE.PointsMaterial({ color: 0x15803d, size: 0.1, transparent: true, opacity: 0 }),
    );
    scene.add(sparks);

    const CYCLE = 12; // 每步 3 秒
    let lastStep = -1;
    let lastPassed = [false, false, false, false];
    // 窄屏（手机）：4 张卡排成 2×2，放大保证文字可读
    let compact = false;
    const applyLayout = () => {
      const want = typeof window !== 'undefined' && window.innerWidth <= 680;
      if (want === compact) return;
      compact = want;
      if (compact) {
        const pos: [number, number][] = [
          [-1.02, 0.66],
          [1.02, 0.66],
          [-1.02, -0.7],
          [1.02, -0.7],
        ];
        cards.forEach((c, i) => {
          c.position.set(pos[i][0], pos[i][1], 0);
          c.scale.setScalar(0.98);
        });
        // 门在 2×2 下放在行间（水平细条），不再用竖墙
        gates.forEach((g, i) => {
          g.position.set(pos[i][0], 0.0, 0.05);
          g.scale.set(12, 0.04, 1);
        });
        status.position.y = 1.6;
      } else {
        cards.forEach((c, i) => c.position.set(XS[i], 0.05, 0));
        gates.forEach((g, i) => {
          g.position.set((XS[i] + XS[i + 1]) / 2, 0.05, 0.05);
          g.scale.set(1, 1, 1);
        });
        status.position.y = 1.22;
      }
    };

    return (elapsed: number, dt: number) => {
      applyLayout();
      const t = elapsed % CYCLE;
      const step = Math.min(3, Math.floor(t / 3));
      if (step !== lastStep) {
        lastStep = step;
        if (step < 3) {
          setStatus(`T1 · ${STEPS[step].label} 进行中`, STEPS[step].color);
        } else {
          setStatus('T1 achieved ✓ → 下一个任务 T2', PALETTE.green);
        }
      }
      const passed = [step >= 1, step >= 2, step >= 3, step >= 3];
      cards.forEach((c, i) => {
        if (passed[i] !== lastPassed[i]) {
          lastPassed[i] = passed[i];
          const mat = c.material as THREE.MeshBasicMaterial;
          mat.map = passed[i] ? c.userData.passed : c.userData.pending;
          mat.needsUpdate = true;
        }
        // 当前步骤轻微脉冲
        const isCurrent = i === step;
        const base = compact ? 0.98 : 1;
        const s = base + (isCurrent ? Math.sin(elapsed * 4) * 0.02 : 0);
        c.scale.set(s, s, 1);
      });

      // 门：i < step 已通过（绿色淡出），i === step 当前屏障（红色闪烁），之后隐藏
      gates.forEach((w, i) => {
        const m = w.material as THREE.MeshBasicMaterial;
        if (i < step) {
          m.color.setHex(0x15803d);
          m.opacity = 0.12;
        } else if (i === step) {
          m.color.setHex(0xdc2626);
          m.opacity = 0.3 + 0.25 * Math.abs(Math.sin(elapsed * 4));
        } else {
          m.opacity = 0;
        }
      });

      // 全部通过：粒子上升
      const done = step === 3;
      const sm = sparks.material as THREE.PointsMaterial;
      sm.opacity += ((done ? 0.85 : 0) - sm.opacity) * Math.min(dt * 3, 1);
      if (done) {
        const arr = pGeo.attributes.position.array as Float32Array;
        for (let i = 0; i < N; i++) {
          arr[i * 3 + 1] += dt * 0.55;
          if (arr[i * 3 + 1] > 1.3) arr[i * 3 + 1] = -1.4;
        }
        pGeo.attributes.position.needsUpdate = true;
      }

      // 相机视差
      camera.position.x += (ctx.pointer.x * 0.25 - camera.position.x) * Math.min(dt * 2.4, 1);
      camera.position.y += (0.35 + ctx.pointer.y * 0.15 - camera.position.y) * Math.min(dt * 2.4, 1);
      camera.lookAt(0, 0.05, 0);
    };
  },
};
