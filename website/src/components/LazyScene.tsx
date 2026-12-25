import { Suspense, lazy, type ComponentType } from 'react';

type SceneProps = { className?: string };

function makeLazy(loader: () => Promise<{ default: ComponentType<SceneProps> }>) {
  const Lazy = lazy(loader);
  return function LazyScene(props: SceneProps) {
    return (
      <Suspense
        fallback={
          <div className={`scene3d scene3d-loading ${props.className ?? ''}`} aria-hidden="true">
            <span>加载 3D 场景…</span>
          </div>
        }
      >
        <Lazy {...props} />
      </Suspense>
    );
  };
}

/** 3D 场景按需加载：three.js 独立 chunk 只在组件挂载时才请求，不阻塞首屏 JS。 */
export const LazyHero3D = makeLazy(() => import('./Hero3D'));
export const LazyPipeline3D = makeLazy(() => import('./Pipeline3D'));
export const LazyGoal3D = makeLazy(() => import('./Goal3D'));
