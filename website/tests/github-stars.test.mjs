// Star 缓存/回退纯逻辑单测（node --test，Node 22 直接加载 TS 源码）
import test from 'node:test';
import assert from 'node:assert/strict';
import {
  TTL_MS,
  CACHE_KEY,
  REPO,
  REPO_URL,
  readCache,
  writeCache,
  formatStars,
  fetchStars,
} from '../src/lib/githubStars.ts';

const HOUR = 60 * 60 * 1000;

function memStorage(initial = {}) {
  const data = new Map(Object.entries(initial));
  return {
    data,
    getItem: (k) => (data.has(k) ? data.get(k) : null),
    setItem: (k, v) => void data.set(k, String(v)),
    removeItem: (k) => void data.delete(k),
  };
}

function okFetch(stars) {
  const calls = [];
  const impl = async (url, init) => {
    calls.push({ url, init });
    return {
      ok: true,
      status: 200,
      json: async () => ({ stargazers_count: stars, full_name: REPO }),
    };
  };
  return { impl, calls };
}

function failFetch(kind = 'network') {
  const calls = [];
  const impl = async (url, init) => {
    calls.push({ url, init });
    if (kind === 'network') throw new Error('offline');
    if (kind === 'http') return { ok: false, status: 403, json: async () => ({ message: 'rate limited' }) };
    if (kind === 'json') return { ok: true, status: 200, json: async () => { throw new SyntaxError('bad json'); } };
    return { ok: true, status: 200, json: async () => ({}) };
  };
  return { impl, calls };
}

test('常量：仓库地址与 1 小时 TTL', () => {
  assert.equal(REPO, 'vibe-coding-labs/vibe-anchor');
  assert.equal(REPO_URL, 'https://github.com/vibe-coding-labs/vibe-anchor');
  assert.equal(TTL_MS, HOUR);
  assert.equal(TTL_MS, 60 * 60 * 1000);
  assert.ok(CACHE_KEY);
});

test('formatStars：千分位分组，空值返回占位', () => {
  assert.equal(formatStars(0), '0');
  assert.equal(formatStars(7), '7');
  assert.equal(formatStars(1234), '1,234');
  assert.equal(formatStars(1234567), '1,234,567');
  assert.equal(formatStars(null), '—');
  assert.equal(formatStars(undefined), '—');
  assert.equal(formatStars(-5), '—');
});

test('readCache/writeCache：读写与坏数据容错', () => {
  const s = memStorage();
  writeCache(s, { stars: 42, fetchedAt: 1000 });
  assert.deepEqual(readCache(s), { stars: 42, fetchedAt: 1000 });
  assert.deepEqual(JSON.parse(s.data.get(CACHE_KEY)), { stars: 42, fetchedAt: 1000 });

  for (const bad of ['not json', '{}', '{"stars":"x","fetchedAt":1}', '{"stars":-1,"fetchedAt":1}', '[]', 'null']) {
    const bs = memStorage({ [CACHE_KEY]: bad });
    assert.equal(readCache(bs), null, `坏缓存应视为无缓存: ${bad}`);
  }
});

test('命中新鲜缓存（<1h）：不发起任何网络请求', async () => {
  const now = 10 * HOUR;
  const storage = memStorage();
  writeCache(storage, { stars: 88, fetchedAt: now - HOUR + 1000 });
  const { impl, calls } = okFetch(999);
  const res = await fetchStars({ fetchImpl: impl, storage, now: () => now });
  assert.equal(calls.length, 0, '1 小时内不得重复请求 GitHub API');
  assert.equal(res.stars, 88);
  assert.equal(res.from, 'cache');
});

test('缓存过期（>=1h）：请求一次 GitHub API 并写入新缓存', async () => {
  const now = 10 * HOUR;
  const storage = memStorage();
  writeCache(storage, { stars: 88, fetchedAt: now - HOUR });
  const { impl, calls } = okFetch(120);
  const res = await fetchStars({ fetchImpl: impl, storage, now: () => now });
  assert.equal(calls.length, 1);
  assert.match(calls[0].url, /api\.github\.com\/repos\/vibe-coding-labs\/vibe-anchor$/);
  assert.equal(res.stars, 120);
  assert.equal(res.from, 'network');
  assert.deepEqual(readCache(storage), { stars: 120, fetchedAt: now });
});

test('同一小时内多次调用只发一次请求', async () => {
  let now = 5 * HOUR;
  const storage = memStorage();
  const { impl, calls } = okFetch(77);
  const opts = () => ({ fetchImpl: impl, storage, now: () => now });
  await fetchStars(opts());
  now += 30 * 60 * 1000; // +30 分钟
  const second = await fetchStars(opts());
  now += 29 * 60 * 1000; // 距首次 59 分钟
  const third = await fetchStars(opts());
  assert.equal(calls.length, 1);
  assert.equal(second.stars, 77);
  assert.equal(third.stars, 77);
  assert.equal(third.from, 'cache');
});

test('请求失败（网络/HTTP/坏 JSON/缺字段）：回退上次缓存且不覆盖缓存', async () => {
  const now = 20 * HOUR;
  for (const kind of ['network', 'http', 'json', 'missing']) {
    const storage = memStorage();
    writeCache(storage, { stars: 55, fetchedAt: now - 2 * HOUR });
    const { impl } = failFetch(kind);
    const res = await fetchStars({ fetchImpl: impl, storage, now: () => now });
    assert.equal(res.stars, 55, `${kind} 应回退旧值`);
    assert.equal(res.from, 'cache');
    assert.deepEqual(readCache(storage), { stars: 55, fetchedAt: now - 2 * HOUR }, '失败不得覆盖缓存');
  }
});

test('请求失败且无缓存：返回 null 且不抛错', async () => {
  const { impl } = failFetch('network');
  const res = await fetchStars({ fetchImpl: impl, storage: memStorage(), now: () => HOUR });
  assert.equal(res.stars, null);
  assert.equal(res.from, 'error');
});

test('storage 不可用（隐私模式抛错）时仍能正常取数', async () => {
  const broken = {
    getItem() { throw new Error('denied'); },
    setItem() { throw new Error('denied'); },
  };
  const { impl, calls } = okFetch(33);
  const res = await fetchStars({ fetchImpl: impl, storage: broken, now: () => HOUR });
  assert.equal(calls.length, 1);
  assert.equal(res.stars, 33);
  assert.equal(res.from, 'network');
});

test('响应缺 stargazers_count 视为失败', async () => {
  const { impl } = okFetch(undefined);
  const storage = memStorage();
  const res = await fetchStars({ fetchImpl: impl, storage, now: () => HOUR });
  assert.equal(res.from, 'error');
  assert.equal(res.stars, null);
});

test('成功时带 Accept 头且不缓存失败结果', async () => {
  const { impl, calls } = okFetch(10);
  await fetchStars({ fetchImpl: impl, storage: memStorage(), now: () => HOUR });
  assert.equal(calls[0].init.headers.Accept, 'application/vnd.github+json');
});
