import Scene3D, { sceneBuilder } from './Scene3D';
import { pipeline3dDef } from '../three/pipeline3d';

const build = sceneBuilder(pipeline3dDef);

export default function Pipeline3D({ className = '' }: { className?: string }) {
  return (
    <Scene3D
      build={build}
      className={`pipeline-3d ${className}`}
      ariaLabel="3D 产品演示：你的终端通过 SSH 连接独立 tmux server（tmux -L va），server 里跑着 va-vibe-anchor-2 / va-api-server-1 / va-data-etl-3 三个锚定会话；SSH 断开时终端和左侧连线变红、数据包停摆，但 tmux server 与会话卡继续运行、数据包继续在 server 与会话间流动，重连后恢复同一进程"
      fallback="当前浏览器未启用 WebGL，SSH 断线恢复演示已降级。"
    />
  );
}
