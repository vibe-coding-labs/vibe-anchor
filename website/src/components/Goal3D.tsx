import Scene3D, { sceneBuilder } from './Scene3D';
import { goal3dDef } from '../three/goal3d';

const build = sceneBuilder(goal3dDef);

export default function Goal3D({ className = '' }: { className?: string }) {
  return (
    <Scene3D
      build={build}
      className={`goal-3d ${className}`}
      ariaLabel="3D 产品演示：Goal 闭环水平门控流水线——阶段门控 → validate 连续 2/2 轮 → 证据 → achieve 四张任务卡依次点亮，未通过的门是红色屏障，全部通过后状态变为 achieved ✓ 并出现上升粒子"
      fallback="当前浏览器未启用 WebGL，Goal 闭环演示已降级。"
    />
  );
}
