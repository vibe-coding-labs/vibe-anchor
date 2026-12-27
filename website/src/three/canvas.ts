/**
 * 3D 场景里的 2D 文字/面板绘制工具：所有贴图都用 CanvasTexture 现场绘制，零外部资源。
 * 亮色主题配色与 global.css 保持一致（白底 / 墨黑字 / 可乐红 #e11d2e）。
 */
import * as THREE from 'three';

export const SANS =
  '-apple-system, BlinkMacSystemFont, "PingFang SC", "Segoe UI", "Helvetica Neue", sans-serif';
export const MONO = '"SF Mono", "JetBrains Mono", Menlo, Consolas, "DejaVu Sans Mono", monospace';

export const PALETTE = {
  bg: '#f4f6f8',
  card: '#ffffff',
  ink: '#101418',
  inkSoft: '#2b333c',
  muted: '#5f6b78',
  line: '#d9dde3',
  lineSoft: '#e8ebef',
  brand: '#e11d2e',
  brandDark: '#b31425',
  brandSoft: '#fde8ea',
  working: '#c2410c',
  idle: '#15803d',
  retrying: '#0e7490',
  dead: '#dc2626',
  green: '#15803d',
  greenSoft: '#e9f7ee',
  red: '#dc2626',
  redSoft: '#fdecec',
} as const;

export type Ctx2D = CanvasRenderingContext2D;

/** 在 2D 上下文里画圆角矩形路径。 */
export function roundRect(ctx: Ctx2D, x: number, y: number, w: number, h: number, r: number): void {
  ctx.beginPath();
  ctx.roundRect(x, y, w, h, r);
}

/** 创建带 2D 绘制回调的 canvas + CanvasTexture。 */
export function makeTexture(
  w: number,
  h: number,
  draw: (ctx: Ctx2D, w: number, h: number) => void,
): THREE.CanvasTexture {
  const c = document.createElement('canvas');
  c.width = w;
  c.height = h;
  const ctx = c.getContext('2d')!;
  draw(ctx, w, h);
  const tex = new THREE.CanvasTexture(c);
  tex.colorSpace = THREE.SRGBColorSpace;
  tex.anisotropy = 4;
  return tex;
}

/** 透明底、正反字色都不受灯光影响的平面（MeshBasicMaterial），用于清晰可读的标签/面板。 */
export function makePanel(tex: THREE.CanvasTexture, w: number, h: number): THREE.Mesh {
  const mat = new THREE.MeshBasicMaterial({ map: tex, transparent: true, depthWrite: false });
  const mesh = new THREE.Mesh(new THREE.PlaneGeometry(w, h), mat);
  return mesh;
}

/** 胶囊标签贴图：浅底 + 彩色描边 + 彩色文字。 */
export function makePillTexture(text: string, color: string, opts?: { bg?: string; width?: number }): THREE.CanvasTexture {
  const w = opts?.width ?? 640;
  const h = 96;
  const bg = opts?.bg ?? '#ffffff';
  return makeTexture(w, h, (ctx) => {
    ctx.clearRect(0, 0, w, h);
    roundRect(ctx, 6, 10, w - 12, h - 20, 38);
    ctx.fillStyle = bg;
    ctx.fill();
    ctx.lineWidth = 4;
    ctx.strokeStyle = color;
    ctx.stroke();
    ctx.fillStyle = color;
    ctx.font = `800 38px ${SANS}`;
    ctx.textAlign = 'center';
    ctx.textBaseline = 'middle';
    ctx.fillText(text, w / 2, h / 2 + 2);
  });
}

/** 带状态色的圆点。 */
export function drawDot(ctx: Ctx2D, x: number, y: number, r: number, color: string): void {
  ctx.beginPath();
  ctx.arc(x, y, r, 0, Math.PI * 2);
  ctx.fillStyle = color;
  ctx.fill();
}
