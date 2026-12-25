import Scene3D, { sceneBuilder } from './Scene3D';
import { pipeline3dDef } from '../three/pipeline3d';

const build = sceneBuilder(pipeline3dDef);

export default function Pipeline3D({ className = '' }: { className?: string }) {
  return (
    <Scene3D
      build={build}
      className={`pipeline-3d ${className}`}
      ariaLabel="3D 演示：SSH 终端通过锚点（tmux server）连接多个 AI 会话；SSH 断线时连线变红闪烁但会话仍在自转，重连后数据包恢复流动"
      fallback="当前浏览器未启用 WebGL，SSH 断线恢复演示已降级。"
    />
  );
}
