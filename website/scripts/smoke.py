#!/usr/bin/env python3
"""官网冒烟检查（Playwright）：无 console error、无横向溢出、各区块可见、零外部请求（GitHub Star API 除外）、
3D canvas 实际渲染（强制 WebGL）、终端模拟与 GitHub 徽标小组件（跳转/缓存/失败回退）。
用法：先 `npm run build && npm run preview` 起 http://127.0.0.1:41734/vibe-anchor/，再运行本脚本。"""
import asyncio
import json
import sys
from playwright.async_api import async_playwright

URL = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:41734/vibe-anchor/"
EXPECT_SECTIONS = [
    "problem", "capabilities", "architecture", "usecases", "goal", "methodology",
    "tools", "compare", "matrix", "quickstart", "cheatsheet", "faq",
]
GITHUB_API = "https://api.github.com/repos/vibe-coding-labs/vibe-anchor"
REPO_URL = "https://github.com/vibe-coding-labs/vibe-anchor"
CACHE_KEY = "va:github-stars:vibe-coding-labs/vibe-anchor"
WEBGL_ARGS = [
    "--use-gl=angle",
    "--use-angle=swiftshader",
    "--enable-unsafe-swiftshader",
    "--ignore-gpu-blocklist",
]


async def check_badge(browser, origin) -> bool:
    """GitHub 徽标：位置/跳转、1h 缓存不重复请求、请求失败回退上次缓存、无缓存显示占位。"""
    ok = True
    ctx = await browser.new_context(viewport={"width": 1280, "height": 900})
    page = await ctx.new_page()
    api_calls = []
    mode = {"kind": "ok", "stars": 4321}

    async def route_api(route):
        api_calls.append(route.request.url)
        if mode["kind"] == "ok":
            await route.fulfill(
                status=200,
                content_type="application/json",
                headers={"access-control-allow-origin": "*"},
                body=json.dumps({"stargazers_count": mode["stars"]}),
            )
        elif mode["kind"] == "http":
            await route.fulfill(
                status=403,
                content_type="application/json",
                headers={"access-control-allow-origin": "*"},
                body=json.dumps({"message": "rate limited"}),
            )
        else:
            await route.abort()

    await page.route(GITHUB_API + "*", route_api)
    await page.goto(URL, wait_until="networkidle")
    await page.wait_for_selector('[data-testid="github-badge"]')
    await page.wait_for_timeout(800)

    badge = page.locator('[data-testid="github-badge"]')
    info = await badge.evaluate(
        """el => {
            const r = el.getBoundingClientRect();
            const a = el.closest('a');
            return {
                href: a.href, target: a.target, rel: a.rel,
                top: r.top, right: innerWidth - r.right, width: r.width, height: r.height,
                count: el.querySelector('.gh-badge-count').textContent,
                source: el.dataset.starSource,
            };
        }"""
    )
    if info["href"] != REPO_URL or info["target"] != "_blank":
        print("  [badge] 跳转属性不对:", info)
        ok = False
    if info["top"] > 20 or not (0 <= info["right"] <= 20):
        print("  [badge] 未紧贴右上角: top/right =", info["top"], info["right"])
        ok = False
    if info["count"] != "4,321" or info["source"] != "network" or len(api_calls) != 1:
        print("  [badge] 首屏拉取/格式化不对:", info, "calls=", len(api_calls))
        ok = False

    # 1 小时内刷新：直接读缓存，不重复请求 API
    await page.reload(wait_until="networkidle")
    await page.wait_for_selector('[data-testid="github-badge"]')
    await page.wait_for_timeout(800)
    info2 = await badge.evaluate(
        "el => ({count: el.querySelector('.gh-badge-count').textContent, source: el.dataset.starSource})"
    )
    if info2["count"] != "4,321" or info2["source"] != "cache" or len(api_calls) != 1:
        print("  [badge] 1h 缓存未生效（应不重复请求）:", info2, "calls=", len(api_calls))
        ok = False

    # 缓存过期（2 小时前）+ API 失败：展示上次结果（55），不覆盖缓存
    stale = {"stars": 55, "fetchedAt": 1}
    await page.evaluate(
        "([k, v]) => localStorage.setItem(k, JSON.stringify(v))", [CACHE_KEY, stale]
    )
    mode["kind"] = "network"
    calls_before = len(api_calls)
    await page.reload(wait_until="networkidle")
    await page.wait_for_selector('[data-testid="github-badge"]')
    await page.wait_for_timeout(800)
    info3 = await badge.evaluate(
        "el => ({count: el.querySelector('.gh-badge-count').textContent, source: el.dataset.starSource})"
    )
    cached_after = await page.evaluate("k => localStorage.getItem(k)", CACHE_KEY)
    if (
        info3["count"] != "55"
        or info3["source"] != "cache"
        or not cached_after
        or json.loads(cached_after)["stars"] != 55
        or len(api_calls) - calls_before != 1
    ):
        print("  [badge] 失败回退上次结果不对:", info3, cached_after, "calls=", len(api_calls) - calls_before)
        ok = False

    # 过期缓存 + HTTP 403 失败：同样回退
    mode["kind"] = "http"
    await page.reload(wait_until="networkidle")
    await page.wait_for_selector('[data-testid="github-badge"]')
    await page.wait_for_timeout(800)
    info4 = await badge.evaluate(
        "el => ({count: el.querySelector('.gh-badge-count').textContent, source: el.dataset.starSource})"
    )
    if info4["count"] != "55" or info4["source"] != "cache":
        print("  [badge] HTTP 失败未回退:", info4)
        ok = False

    # 无缓存 + 失败：显示占位而不是崩溃/NaN
    await page.evaluate("k => localStorage.removeItem(k)", CACHE_KEY)
    await page.reload(wait_until="networkidle")
    await page.wait_for_selector('[data-testid="github-badge"]')
    await page.wait_for_timeout(800)
    info5 = await badge.evaluate(
        "el => ({count: el.querySelector('.gh-badge-count').textContent, source: el.dataset.starSource})"
    )
    if info5["count"] != "—" or info5["source"] != "error":
        print("  [badge] 无缓存失败占位不对:", info5)
        ok = False

    # 移动端：徽标可见、不溢出、不遮挡品牌
    mpage = await ctx.new_page()
    await mpage.set_viewport_size({"width": 390, "height": 844})
    await mpage.goto(URL, wait_until="networkidle")
    await mpage.wait_for_timeout(600)
    m = await mpage.evaluate(
        """() => {
            const b = document.querySelector('[data-testid="github-badge"]');
            const brand = document.querySelector('.brand');
            const rb = b.getBoundingClientRect();
            const rk = brand.getBoundingClientRect();
            const overlap = !(rb.right <= rk.left || rb.left >= rk.right || rb.bottom <= rk.top || rb.top >= rk.bottom);
            return {
                visible: rb.width > 0 && rb.height > 0 && getComputedStyle(b).display !== 'none',
                overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
                overlap, top: rb.top, right: innerWidth - rb.right, brandRight: rk.right, badgeLeft: rb.left,
            };
        }"""
    )
    if not m["visible"] or m["overflow"] != 0 or m["overlap"]:
        print("  [badge mobile] 不可见/溢出/遮挡品牌:", m)
        ok = False

    await ctx.close()
    print(f"[badge] ok={ok} calls={len(api_calls)} mobile_overlap={m['overlap']}")
    return ok


async def check_nav(browser, origin) -> bool:
    """导航：桌面主导航 ≤7 项且与侧边目录同源分组；移动端汉堡菜单可展开/跳转/收起，不溢出。"""
    ok = True
    ctx = await browser.new_context(viewport={"width": 1280, "height": 900})
    page = await ctx.new_page()
    await page.route(
        GITHUB_API + "*",
        lambda route: route.fulfill(
            status=200,
            content_type="application/json",
            headers={"access-control-allow-origin": "*"},
            body=json.dumps({"stargazers_count": 4321}),
        ),
    )
    await page.goto(URL, wait_until="networkidle")
    await page.wait_for_timeout(500)
    d = await page.evaluate(
        """() => {
            const navLinks = Array.from(document.querySelectorAll('.site-nav > a'));
            const sideTitles = Array.from(document.querySelectorAll('.side-anchor .side-anchor-title'));
            const sideChildren = Array.from(document.querySelectorAll('.side-anchor .side-anchor-children a'));
            return {
                nav: navLinks.map(a => [a.textContent.trim(), a.getAttribute('href')]),
                sideTitles: sideTitles.map(a => [a.textContent.trim(), a.getAttribute('href')]),
                sideChildren: sideChildren.map(a => a.getAttribute('href')),
                toggleVisible: getComputedStyle(document.querySelector('.nav-toggle')).display !== 'none',
                navVisible: getComputedStyle(document.querySelector('.site-nav')).display !== 'none',
            };
        }"""
    )
    if not (4 <= len(d["nav"]) <= 7):
        print("  [nav] 主导航项数应为 4~7:", d["nav"])
        ok = False
    if d["nav"] != d["sideTitles"]:
        print("  [nav] 主导航与侧边目录不同源:", d["nav"], d["sideTitles"])
        ok = False
    if not d["navVisible"] or d["toggleVisible"]:
        print("  [nav] 桌面端应显示主导航并隐藏汉堡按钮:", d)
        ok = False
    expected_hrefs = set(d["sideChildren"])
    if "#architecture" not in expected_hrefs or "#cheatsheet" not in expected_hrefs:
        print("  [nav] 侧边目录缺子区块:", sorted(expected_hrefs))
        ok = False
    # 点一个分组链接：滚动到对应区块并高亮
    await page.click('.site-nav > a[href="#goal"]')
    await page.wait_for_timeout(1800)
    st = await page.evaluate(
        """() => ({
            hash: location.hash,
            top: document.querySelector('#goal').getBoundingClientRect().top,
            active: document.querySelector('.site-nav > a.is-active')?.getAttribute('href') || '',
        })"""
    )
    if st["hash"] != "#goal" or abs(st["top"] - 60) > 40 or st["active"] != "#goal":
        print("  [nav] 主导航点击跳转/高亮异常:", st)
        ok = False
    await ctx.close()

    # 移动端：汉堡菜单展开 → 点击子项跳转并自动收起
    mctx = await browser.new_context(viewport={"width": 390, "height": 844})
    mp = await mctx.new_page()
    await mp.route(
        GITHUB_API + "*",
        lambda route: route.fulfill(
            status=200,
            content_type="application/json",
            headers={"access-control-allow-origin": "*"},
            body=json.dumps({"stargazers_count": 4321}),
        ),
    )
    await mp.goto(URL, wait_until="networkidle")
    await mp.wait_for_timeout(500)
    before = await mp.evaluate(
        """() => ({
            toggleVisible: getComputedStyle(document.querySelector('.nav-toggle')).display !== 'none',
            navVisible: getComputedStyle(document.querySelector('.site-nav')).display !== 'none',
            panel: !!document.querySelector('[data-testid="mobile-nav"]'),
            overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
        })"""
    )
    if not before["toggleVisible"] or before["navVisible"] or before["panel"] or before["overflow"] != 0:
        print("  [nav mobile] 初始态异常:", before)
        ok = False
    await mp.click('[data-testid="nav-toggle"]')
    await mp.wait_for_timeout(350)
    opened = await mp.evaluate(
        """() => {
            const panel = document.querySelector('[data-testid="mobile-nav"]');
            const r = panel ? panel.getBoundingClientRect() : null;
            return {
                panel: !!panel,
                expanded: document.querySelector('[data-testid="nav-toggle"]').getAttribute('aria-expanded'),
                groups: document.querySelectorAll('.mobile-nav-group').length,
                children: document.querySelectorAll('.mobile-nav-children a').length,
                top: r ? r.top : -1,
                overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
                toggleOnTop: panel ? document.elementFromPoint(innerWidth - 60, 30)?.closest('.nav-toggle') !== null : false,
            };
        }"""
    )
    if not opened["panel"] or opened["expanded"] != "true" or opened["groups"] < 4 or opened["children"] < 8 or opened["overflow"] != 0:
        print("  [nav mobile] 展开态异常:", opened)
        ok = False
    # 跳到架构区块
    await mp.click('.mobile-nav-children a[href="#architecture"]')
    await mp.wait_for_timeout(900)
    after = await mp.evaluate(
        """() => ({
            hash: location.hash,
            panel: !!document.querySelector('[data-testid="mobile-nav"]'),
            overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
        })"""
    )
    if after["hash"] != "#architecture" or after["panel"] or after["overflow"] != 0:
        print("  [nav mobile] 点击跳转后未收起/溢出:", after)
        ok = False
    # 再展开后 Esc 收起
    await mp.click('[data-testid="nav-toggle"]')
    await mp.wait_for_timeout(300)
    await mp.keyboard.press("Escape")
    await mp.wait_for_timeout(300)
    esc = await mp.evaluate("() => !!document.querySelector('[data-testid=\"mobile-nav\"]')")
    if esc:
        print("  [nav mobile] Esc 未收起菜单")
        ok = False
    await mctx.close()
    print(f"[nav] ok={ok} desktop_items={len(d['nav'])} side_children={len(d['sideChildren'])} mobile_groups={opened['groups']}")
    return ok


async def main() -> int:
    ok = True
    async with async_playwright() as p:
        b = await p.chromium.launch(args=WEBGL_ARGS)
        origin = URL.rstrip("/").rsplit("/", 1)[0] + "/"
        for w, h, name in [(1280, 900, "desktop"), (390, 844, "mobile")]:
            page = await b.new_page(viewport={"width": w, "height": h})
            errs = []
            reqs = []
            page.on("console", lambda m: errs.append(m.text) if m.type == "error" else None)
            page.on("pageerror", lambda e: errs.append(str(e)))
            page.on("request", lambda r: reqs.append(r.url))
            # 冒烟主流程不依赖外网：mock GitHub API
            await page.route(
                GITHUB_API + "*",
                lambda route: route.fulfill(
                    status=200,
                    content_type="application/json",
                    headers={"access-control-allow-origin": "*"},
                    body=json.dumps({"stargazers_count": 4321}),
                ),
            )
            await page.goto(URL, wait_until="networkidle")
            await page.wait_for_timeout(1500)
            # 滚动到每个 3D 区块，触发按需加载与 IntersectionObserver 渲染
            for sel in ["#capabilities", "#goal"]:
                await page.evaluate(f"document.querySelector('{sel}').scrollIntoView()")
                await page.wait_for_timeout(1200)
            await page.evaluate("window.scrollTo(0, 0)")
            await page.wait_for_timeout(800)
            overflow = await page.evaluate(
                "document.documentElement.scrollWidth - document.documentElement.clientWidth"
            )
            secs = await page.evaluate(
                "Array.from(document.querySelectorAll('section[id]')).map(s=>s.id)"
            )
            ext = [
                u for u in reqs
                if not u.startswith(origin) and not u.startswith("data:") and not u.startswith(GITHUB_API)
            ]
            # 3 个 3D canvas 都应挂载并绘制（is-ready）且无降级 fallback
            canvas_n = await page.evaluate("document.querySelectorAll('canvas.scene3d-canvas').length")
            ready_n = await page.evaluate("document.querySelectorAll('canvas.scene3d-canvas.is-ready').length")
            fallback_n = await page.evaluate("document.querySelectorAll('.scene3d-fallback').length")
            anims = await page.evaluate("document.querySelectorAll('.term, .ssh-demo, .goal-demo').length")
            badge_n = await page.evaluate("document.querySelectorAll('[data-testid=\"github-badge\"]').length")
            missing = [s for s in EXPECT_SECTIONS if s not in secs]
            print(
                f"[{name}] overflow={overflow} errors={len(errs)} external={len(ext)} "
                f"canvas={canvas_n} ready={ready_n} fallback={fallback_n} anims={anims} badge={badge_n} missing={missing}"
            )
            if (
                overflow != 0
                or errs
                or ext
                or missing
                or anims < 3
                or canvas_n < 3
                or ready_n < 3
                or fallback_n > 0
                or badge_n != 1
            ):
                ok = False
                if errs:
                    print("  errors:", errs[:3])
                if ext:
                    print("  external:", ext[:3])
            await page.close()
        if not await check_badge(b, origin):
            ok = False
        if not await check_nav(b, origin):
            ok = False
        await b.close()
    print("SMOKE:", "PASS" if ok else "FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
