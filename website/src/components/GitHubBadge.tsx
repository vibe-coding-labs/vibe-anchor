import { useEffect, useState } from 'react';
import { REPO, REPO_URL, fetchStars, formatStars, readCache } from '../lib/githubStars';

interface BadgeState {
  stars: number | null;
  from: 'network' | 'cache' | 'error' | 'loading';
  fetchedAt?: number;
}

function fmtTime(ts?: number): string {
  if (!ts) return '';
  const d = new Date(ts);
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${d.getMonth() + 1}月${d.getDate()}日 ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

/** 右上角 GitHub 仓库徽标：点击新标签打开仓库；Star 数实时拉取（1 小时缓存，失败回退上次结果）。 */
export default function GitHubBadge() {
  // 首帧先用缓存值，避免先闪 "…" 再跳数字
  const [state, setState] = useState<BadgeState>(() => {
    const cached = readCache(typeof window !== 'undefined' ? window.localStorage : null);
    return cached
      ? { stars: cached.stars, from: 'cache', fetchedAt: cached.fetchedAt }
      : { stars: null, from: 'loading' };
  });

  useEffect(() => {
    let alive = true;
    fetchStars().then((res) => {
      if (!alive) return;
      setState({ stars: res.stars, from: res.from, fetchedAt: res.fetchedAt });
    });
    return () => {
      alive = false;
    };
  }, []);

  const loading = state.from === 'loading';
  const starsText = loading ? '···' : formatStars(state.stars);
  const tip =
    state.from === 'network'
      ? `GitHub Star 数（实时获取于 ${fmtTime(state.fetchedAt)}，缓存 1 小时）`
      : state.from === 'cache'
        ? `GitHub Star 数（缓存于 ${fmtTime(state.fetchedAt)}，每小时刷新一次）`
        : state.from === 'error'
          ? 'GitHub Star 数暂时获取不到（网络或 API 限流），点击前往仓库'
          : '正在获取 GitHub Star 数…';

  return (
    <a
      className="gh-badge"
      href={REPO_URL}
      target="_blank"
      rel="noreferrer"
      title={`${tip} · ${REPO}`}
      aria-label={`GitHub 仓库 ${REPO}，Star ${loading ? '加载中' : starsText}`}
      data-testid="github-badge"
      data-star-source={state.from}
      data-stars={state.stars ?? ''}
    >
      <span className="gh-badge-icon" aria-hidden="true">
        <svg viewBox="0 0 16 16" width="16" height="16" fill="currentColor">
          <path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27s1.36.09 2 .27c1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.013 8.013 0 0 0 16 8c0-4.42-3.58-8-8-8z" />
        </svg>
      </span>
      <span className="gh-badge-repo">GitHub</span>
      <span className="gh-badge-sep" aria-hidden="true" />
      <span className="gh-badge-stars" aria-label={`Star ${starsText}`}>
        <svg className="gh-star" viewBox="0 0 16 16" width="14" height="14" fill="currentColor" aria-hidden="true">
          <path d="M8 .25a.75.75 0 0 1 .673.418l1.882 3.815 4.21.612a.75.75 0 0 1 .416 1.279l-3.046 2.97.719 4.192a.75.75 0 0 1-1.088.791L8 12.347l-3.766 1.98a.75.75 0 0 1-1.088-.79l.72-4.194L.818 6.374a.75.75 0 0 1 .416-1.28l4.21-.611L7.327.668A.75.75 0 0 1 8 .25z" />
        </svg>
        <span className="gh-badge-count">{starsText}</span>
      </span>
    </a>
  );
}
