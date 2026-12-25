import Scene3D, { sceneBuilder } from './Scene3D';
import { goal3dDef } from '../three/goal3d';

const build = sceneBuilder(goal3dDef);

export default function Goal3D({ className = '' }: { className?: string }) {
  return (
    <Scene3D
      build={build}
      className={`goal-3d ${className}`}
      ariaLabel="3D 演示：Goal 闭环轨道上的 4 个任务节点（阶段门控 / validate 连续轮次 / 证据 / achieve）依次点亮，未通过的门显示红色屏障，全部通过时粒子上升"
      fallback="当前浏览器未启用 WebGL，Goal 闭环演示已降级。"
    />
  );
}
