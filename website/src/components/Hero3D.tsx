import Scene3D, { sceneBuilder } from './Scene3D';
import { hero3dDef } from '../three/hero3d';

const build = sceneBuilder(hero3dDef);

export default function Hero3D({ className = '' }: { className?: string }) {
  return (
    <Scene3D
      build={build}
      className={`hero-3d ${className}`}
      ariaLabel="3D 产品结构图：你的终端（SSH/mosh）通过 attach/detach 连接独立 tmux server（tmux -L va），里面跑着 va-vibe-anchor-2、va-api-server-1、va-data-etl-3 三个锚定会话；循环演示 SSH 断线时终端变灰但 tmux server 与会话照常运行，重连后恢复"
      fallback="当前浏览器未启用 WebGL，3D 结构图已降级；下方终端动画仍可查看 vibe-anchor 的工作方式。"
    />
  );
}
