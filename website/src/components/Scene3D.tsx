import { useEffect, useRef, useState } from 'react';
import { createScene, type SceneDef, type SceneHandle } from '../three/sceneBase';

interface Scene3DProps {
  build: (host: HTMLElement) => SceneHandle;
  /** 降级文案（WebGL 不可用时显示） */
  fallback?: string;
  className?: string;
  ariaLabel?: string;
}

/** 通用 3D 场景挂载组件：StrictMode 安全（每次挂载新建 canvas）、WebGL 失败降级、暂停/恢复由 SceneBase 负责。 */
export default function Scene3D({ build, fallback, className = '', ariaLabel }: Scene3DProps) {
  const hostRef = useRef<HTMLDivElement>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    const host = hostRef.current;
    if (!host) return;
    let handle: SceneHandle | null = null;
    try {
      handle = build(host);
    } catch (e) {
      console.error('[scene3d] 初始化失败', e);
      setFailed(true);
      host.innerHTML = '';
      return;
    }
    return () => {
      handle?.dispose();
    };
  }, [build]);

  return (
    <div
      className={`scene3d ${className}`}
      ref={hostRef}
      role="img"
      aria-label={ariaLabel ?? '3D 演示动画'}
    >
      {failed && (
        <p className="scene3d-fallback">
          {fallback ?? '当前浏览器未启用 WebGL，无法显示 3D 演示。'}
        </p>
      )}
    </div>
  );
}

/** 从 SceneDef 创建 build 函数（给场景模块用） */
export function sceneBuilder(def: SceneDef): (host: HTMLElement) => SceneHandle {
  return (host: HTMLElement) => createScene(host, def);
}
