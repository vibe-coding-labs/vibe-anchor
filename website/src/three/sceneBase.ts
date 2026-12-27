/**
 * 3D 场景公共底座：封装 WebGL 生命周期（挂载/卸载/暂停/降级/reduced-motion），
 * 每个场景只需实现 build + update(elapsed, pointer)。
 *
 * 设计约束：
 * - 每次挂载新建 canvas（React StrictMode 会双调用 effect，复用同一 canvas 会让
 *   已 dispose 的 WebGL 上下文进入第二次初始化 → 黑屏）；
 * - 不可见（IntersectionObserver 判定离开视口）时暂停 rAF，省电省 CPU；
 * - prefers-reduced-motion 时只渲染静态一帧，不跑循环；
 * - 不加载任何外部模型/贴图——所有纹理都用 CanvasTexture 现场绘制。
 */
import * as THREE from 'three';

export interface SceneContext {
  renderer: THREE.WebGLRenderer;
  scene: THREE.Scene;
  camera: THREE.PerspectiveCamera;
  canvas: HTMLCanvasElement;
  /** 当前 canvas 显示尺寸（CSS 像素） */
  width: number;
  height: number;
  /** 归一化鼠标位置（-1..1） */
  pointer: { x: number; y: number };
  /** 是否静音动画（reduced-motion） */
  reducedMotion: boolean;
}

export interface SceneDef {
  /** 建场景：添加物体、灯光、相机；返回更新函数（elapsed 秒） */
  build(ctx: SceneContext): (elapsed: number, dt: number) => void;
  /** 相机初始位置 */
  cameraPos?: [number, number, number];
  cameraLookAt?: [number, number, number];
  fov?: number;
  /** 背景色（null = 透明，露出 CSS 背景） */
  background?: number | null;
  /** 场景需要完整可见的世界尺寸（宽, 高）；窄容器（手机竖屏）下自动拉远相机避免裁切 */
  fit?: { width: number; height: number } | ((w: number) => { width: number; height: number });
}

export interface SceneHandle {
  dispose(): void;
  pause(): void;
  resume(): void;
  /** 渲染到指定时刻（用于截图/调试） */
  seek(seconds: number): void;
}

export function createScene(host: HTMLElement, def: SceneDef): SceneHandle {
  const canvas = document.createElement('canvas');
  canvas.className = 'scene3d-canvas';
  canvas.setAttribute('aria-hidden', 'true');
  host.appendChild(canvas);

  const reducedMotion =
    typeof window !== 'undefined' &&
    window.matchMedia?.('(prefers-reduced-motion: reduce)').matches;

  const renderer = new THREE.WebGLRenderer({
    canvas,
    antialias: true,
    alpha: def.background == null,
    powerPreference: 'high-performance',
  });
  renderer.setPixelRatio(Math.min(window.devicePixelRatio || 1, 2));
  if (def.background != null) {
    renderer.setClearColor(def.background, 1);
    canvas.style.background = `#${def.background.toString(16).padStart(6, '0')}`;
  }

  const scene = new THREE.Scene();
  const width = host.clientWidth || 600;
  const height = host.clientHeight || 360;
  const camera = new THREE.PerspectiveCamera(def.fov ?? 42, width / height, 0.1, 200);
  const cp = def.cameraPos ?? [0, 1.2, 6];
  const look = def.cameraLookAt ?? [0, 0, 0];
  camera.position.set(cp[0], cp[1], cp[2]);
  camera.lookAt(look[0], look[1], look[2]);
  renderer.setSize(width, height, false);

  const ctx: SceneContext = {
    renderer,
    scene,
    camera,
    canvas,
    width,
    height,
    pointer: { x: 0, y: 0 },
    reducedMotion,
  };

  const update = def.build(ctx);

  let raf = 0;
  let running = false;
  let elapsed = 0;
  let last = performance.now();
  let disposed = false;

  // 相机基准位置：fit 场景在窄容器下自动拉远，保证整幅内容始终完整可见
  const basePos = camera.position.clone();
  const baseDir = basePos.clone().sub(new THREE.Vector3(...look)).normalize();
  const baseDist = basePos.clone().sub(new THREE.Vector3(...look)).length();
  const resize = () => {
    const w = host.clientWidth || width;
    const h = host.clientHeight || height;
    if (w === 0 || h === 0) return;
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    let dist = baseDist;
    if (def.fit) {
      const fit = typeof def.fit === 'function' ? def.fit(w) : def.fit;
      const vHalf = (camera.fov * Math.PI) / 360;
      const hHalf = Math.atan(Math.tan(vHalf) * camera.aspect);
      const needW = fit.width / 2 / Math.tan(hHalf);
      const needH = fit.height / 2 / Math.tan(vHalf);
      dist = Math.max(baseDist, needW, needH);
    }
    camera.position.copy(new THREE.Vector3(...look)).addScaledVector(baseDir, dist);
    camera.updateProjectionMatrix();
    ctx.width = w;
    ctx.height = h;
  };
  const ro = new ResizeObserver(resize);
  ro.observe(host);

  const onPointerMove = (e: PointerEvent) => {
    const rect = host.getBoundingClientRect();
    if (rect.width === 0 || rect.height === 0) return;
    ctx.pointer.x = ((e.clientX - rect.left) / rect.width) * 2 - 1;
    ctx.pointer.y = ((e.clientY - rect.top) / rect.height) * 2 - 1;
  };
  host.addEventListener('pointermove', onPointerMove);

  // 不可见时暂停
  const io = new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (e.isIntersecting) resume();
        else pause();
      }
    },
    { threshold: 0.05 },
  );
  io.observe(host);

  const frame = (now: number) => {
    if (disposed || !running) return;
    // rAF 的 now 可能早于 resume() 里记的 performance.now()（首帧），dt 必须钳到 >= 0，
    // 否则 elapsed 为负会让曲线 getPoint(负 t) 越界。
    const dt = Math.max(0, Math.min((now - last) / 1000, 0.05));
    last = now;
    elapsed += dt;
    update(elapsed, dt);
    renderer.render(scene, camera);
    raf = requestAnimationFrame(frame);
  };
  function resume() {
    if (disposed || running) return;
    running = true;
    last = performance.now();
    if (reducedMotion) {
      // 静态帧：只渲染一次不循环
      update(2.0, 0.016);
      renderer.render(scene, camera);
      running = false;
      return;
    }
    raf = requestAnimationFrame(frame);
  }
  function pause() {
    running = false;
    if (raf) cancelAnimationFrame(raf);
  }

  // 先画一帧静态，避免空白闪烁
  update(0.001, 0.016);
  renderer.render(scene, camera);
  requestAnimationFrame(() => canvas.classList.add('is-ready'));
  if (!reducedMotion) resume();

  return {
    pause,
    resume,
    seek(seconds: number) {
      update(seconds, 0.016);
      renderer.render(scene, camera);
    },
    dispose() {
      disposed = true;
      pause();
      io.disconnect();
      ro.disconnect();
      host.removeEventListener('pointermove', onPointerMove);
      scene.traverse((obj) => {
        const mesh = obj as THREE.Mesh;
        if (mesh.geometry) mesh.geometry.dispose();
        const mat = mesh.material as THREE.Material | THREE.Material[] | undefined;
        const mats = Array.isArray(mat) ? mat : mat ? [mat] : [];
        for (const m of mats) {
          const anyMat = m as THREE.Material & { map?: THREE.Texture | null };
          if (anyMat.map) anyMat.map.dispose();
          m.dispose();
        }
      });
      renderer.dispose();
      canvas.remove();
    },
  };
}
