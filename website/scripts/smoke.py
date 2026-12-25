#!/usr/bin/env python3
"""官网冒烟检查（Playwright）：无 console error、无横向溢出、各区块可见、零外部请求、
3D canvas 实际渲染（强制 WebGL）。用法：先 `npm run preview` 起 http://127.0.0.1:41734/vibe-anchor/，再运行本脚本。"""
import asyncio
import sys
from playwright.async_api import async_playwright

URL = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:41734/vibe-anchor/"
EXPECT_SECTIONS = [
    "problem", "capabilities", "architecture", "usecases", "goal", "methodology",
    "tools", "compare", "matrix", "quickstart", "cheatsheet", "faq",
]
WEBGL_ARGS = [
    "--use-gl=angle",
    "--use-angle=swiftshader",
    "--enable-unsafe-swiftshader",
    "--ignore-gpu-blocklist",
]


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
            ext = [u for u in reqs if not u.startswith(origin) and not u.startswith("data:")]
            # 3 个 3D canvas 都应挂载并绘制（is-ready）且无降级 fallback
            canvas_n = await page.evaluate("document.querySelectorAll('canvas.scene3d-canvas').length")
            ready_n = await page.evaluate("document.querySelectorAll('canvas.scene3d-canvas.is-ready').length")
            fallback_n = await page.evaluate("document.querySelectorAll('.scene3d-fallback').length")
            anims = await page.evaluate("document.querySelectorAll('.term, .ssh-demo, .goal-demo').length")
            missing = [s for s in EXPECT_SECTIONS if s not in secs]
            print(
                f"[{name}] overflow={overflow} errors={len(errs)} external={len(ext)} "
                f"canvas={canvas_n} ready={ready_n} fallback={fallback_n} anims={anims} missing={missing}"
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
            ):
                ok = False
                if errs:
                    print("  errors:", errs[:3])
                if ext:
                    print("  external:", ext[:3])
            await page.close()
        await b.close()
    print("SMOKE:", "PASS" if ok else "FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
