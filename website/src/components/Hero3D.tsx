import Scene3D, { sceneBuilder } from './Scene3D';
import { hero3dDef } from '../three/hero3d';

const build = sceneBuilder(hero3dDef);

export default function Hero3D({ className = '' }: { className?: string }) {
  return (
    <Scene3D
      build={build}
      className={`hero-3d ${className}`}
      ariaLabel="3D 演示：中央 tmux 锚点装置连接 6 块悬浮终端屏幕，状态在 working / idle / retrying 间切换，数据粒子从锚流向各屏幕"
      fallback="当前浏览器未启用 WebGL，3D 场景已降级；下方列表仍可查看 vibe-anchor 的工作方式。"
    />
  );
}
