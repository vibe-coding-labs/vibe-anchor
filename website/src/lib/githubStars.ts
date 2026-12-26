// GitHub Star 数：实时获取 + 1 小时本地缓存 + 请求失败回退上次结果。
// 纯逻辑与 React 解耦，便于 node --test 直接单测（所有依赖可注入）。

export const REPO = 'vibe-coding-labs/vibe-anchor';
export const REPO_URL = `https://github.com/${REPO}`;
export const API_URL = `https://api.github.com/repos/${REPO}`;
export const TTL_MS = 60 * 60 * 1000; // 1 小时
export const CACHE_KEY = `va:github-stars:${REPO}`;

export interface StarCache {
  stars: number;
  fetchedAt: number;
}

export interface StarResult {
  stars: number | null;
  /** network = 本次实时获取；cache = 命中缓存或失败回退；error = 失败且无缓存 */
  from: 'network' | 'cache' | 'error';
  fetchedAt?: number;
}

interface StorageLike {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

interface FetchResponseLike {
  ok: boolean;
  status: number;
  json(): Promise<unknown>;
}

type FetchLike = (url: string, init?: { headers?: Record<string, string> }) => Promise<FetchResponseLike>;

export interface FetchStarsOptions {
  fetchImpl?: FetchLike;
  storage?: StorageLike | null;
  now?: () => number;
}

/** 读取缓存；字段缺失/类型不对/为负一律当作无缓存（JSON 损坏也不抛错）。 */
export function readCache(storage: StorageLike | null | undefined): StarCache | null {
  if (!storage) return null;
  try {
    const raw = storage.getItem(CACHE_KEY);
    if (!raw) return null;
    const v = JSON.parse(raw) as Partial<StarCache> | null;
    if (!v || typeof v !== 'object') return null;
    if (typeof v.stars !== 'number' || !Number.isFinite(v.stars) || v.stars < 0) return null;
    if (typeof v.fetchedAt !== 'number' || !Number.isFinite(v.fetchedAt) || v.fetchedAt <= 0) return null;
    return { stars: Math.floor(v.stars), fetchedAt: v.fetchedAt };
  } catch {
    return null;
  }
}

/** 写入缓存；storage 不可用（隐私模式/配额满）时静默忽略。 */
export function writeCache(storage: StorageLike | null | undefined, cache: StarCache): void {
  if (!storage) return;
  try {
    storage.setItem(CACHE_KEY, JSON.stringify(cache));
  } catch {
    /* ignore */
  }
}

/** 千分位分组；非有限数 / null / 负数显示占位符。 */
export function formatStars(n: number | null | undefined): string {
  if (typeof n !== 'number' || !Number.isFinite(n) || n < 0) return '—';
  return Math.floor(n).toLocaleString('en-US');
}

function defaultStorage(): StorageLike | null {
  try {
    return typeof window !== 'undefined' && window.localStorage ? window.localStorage : null;
  } catch {
    return null;
  }
}

// 同一页面生命周期内共享的进行中请求：StrictMode 双挂载/多组件实例只发一次请求。
let inflight: Promise<StarResult> | null = null;

/**
 * 获取 Star 数：
 * 1) 缓存新鲜（now - fetchedAt < TTL）→ 直接返回缓存，不发请求；
 * 2) 否则请求 GitHub API，成功则写入缓存并返回；
 * 3) 失败（网络/非 2xx/坏 JSON/缺字段）→ 回退上次缓存结果，且不覆盖缓存；无缓存返回 null。
 */
export async function fetchStars(opts: FetchStarsOptions = {}): Promise<StarResult> {
  const now = opts.now ?? (() => Date.now());
  const storage = opts.storage === undefined ? defaultStorage() : opts.storage;
  const t = now();
  const cached = readCache(storage);
  if (cached && t - cached.fetchedAt >= 0 && t - cached.fetchedAt < TTL_MS) {
    return { stars: cached.stars, from: 'cache', fetchedAt: cached.fetchedAt };
  }
  if (inflight && opts.fetchImpl === undefined && opts.storage === undefined) {
    return inflight;
  }
  const doFetch = async (): Promise<StarResult> => {
    try {
      const fetchImpl: FetchLike | undefined =
        opts.fetchImpl ?? (typeof fetch === 'function' ? (fetch as unknown as FetchLike) : undefined);
      if (!fetchImpl) throw new Error('fetch unavailable');
      const res = await fetchImpl(API_URL, {
        headers: { Accept: 'application/vnd.github+json' },
      });
      if (!res || !res.ok) throw new Error(`HTTP ${res?.status ?? '?'}`);
      const data = (await res.json()) as { stargazers_count?: unknown } | null;
      const stars = data?.stargazers_count;
      if (typeof stars !== 'number' || !Number.isFinite(stars) || stars < 0) {
        throw new Error('missing stargazers_count');
      }
      const value = Math.floor(stars);
      writeCache(storage, { stars: value, fetchedAt: t });
      return { stars: value, from: 'network', fetchedAt: t };
    } catch {
      if (cached) return { stars: cached.stars, from: 'cache', fetchedAt: cached.fetchedAt };
      return { stars: null, from: 'error' };
    }
  };
  const p = doFetch();
  inflight = p;
  try {
    return await p;
  } finally {
    if (inflight === p) inflight = null;
  }
}

/** 测试用：清空进行中请求引用。 */
export function __resetInflightForTest(): void {
  inflight = null;
}
