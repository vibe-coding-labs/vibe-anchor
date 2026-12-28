#!/usr/bin/env python3
"""排版去密集化检查（Playwright）：在 1280 与 390 两个视口断言
- Hero 副标题 ≤ 2 句；
- 全站每个 .section-lead ≤ 2 行；
- Problem/How/Goal/Capabilities 卡片描述每张 ≤ 3 行且 ≤ 70 中文字。
用法：先 `npm run preview` 起 http://127.0.0.1:41734/vibe-anchor/，再运行本脚本。"""
import asyncio
import json
import sys
from playwright.async_api import async_playwright

URL = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:41734/vibe-anchor/"
GITHUB_API = "https://api.github.com/repos/vibe-coding-labs/vibe-anchor"
WEBGL_ARGS = [
    "--use-gl=angle",
    "--use-angle=swiftshader",
    "--enable-unsafe-swiftshader",
    "--ignore-gpu-blocklist",
]
SEL = ".pain-card p, .how-card p, .cap-card p"

JS = """(sel) => {
  const lines = el => {
    const cs = getComputedStyle(el);
    const lh = parseFloat(cs.lineHeight) || parseFloat(cs.fontSize) * 1.5;
    return Math.round(el.getBoundingClientRect().height / lh * 10) / 10;
  };
  const hs = document.querySelector('.hero-sub');
  const hsText = (hs ? hs.innerText : '').trim();
  const sentences = hsText.split(/[。！？!?]/).filter(s => s.trim().length > 0).length;
  const leads = Array.from(document.querySelectorAll('.section-lead')).map(el => ({
    lines: lines(el), text: el.innerText.replace(/\\s+/g, '').slice(0, 24),
  }));
  const cards = Array.from(document.querySelectorAll(sel)).map(el => ({
    lines: lines(el), chars: el.innerText.replace(/\\s+/g, '').length,
    text: el.innerText.replace(/\\s+/g, '').slice(0, 24),
  }));
  return { sentences, heroLines: hs ? lines(hs) : 0, leads, cards };
}"""


async def main() -> int:
    ok = True
    async with async_playwright() as p:
        b = await p.chromium.launch(args=WEBGL_ARGS)
        for w, h, name in [(1280, 900, "desktop"), (390, 844, "mobile")]:
            pg = await b.new_page(viewport={"width": w, "height": h})
            await pg.route(
                GITHUB_API + "*",
                lambda route: route.fulfill(
                    status=200,
                    content_type="application/json",
                    headers={"access-control-allow-origin": "*"},
                    body=json.dumps({"stargazers_count": 4321}),
                ),
            )
            await pg.goto(URL, wait_until="networkidle")
            await pg.wait_for_timeout(1200)
            res = await pg.evaluate(JS, SEL)
            max_lead = max((x["lines"] for x in res["leads"]), default=0)
            max_card = max((x["lines"] for x in res["cards"]), default=0)
            max_chars = max((x["chars"] for x in res["cards"]), default=0)
            bad_leads = [x for x in res["leads"] if x["lines"] > 2]
            bad_cards = [x for x in res["cards"] if x["lines"] > 3 or x["chars"] > 70]
            view_ok = (
                res["sentences"] <= 2
                and not bad_leads
                and not bad_cards
                and len(res["cards"]) >= 24
                and len(res["leads"]) >= 7
            )
            ok = ok and view_ok
            print(
                f"[{name}] hero_sentences={res['sentences']} hero_lines={res['heroLines']} "
                f"leads={len(res['leads'])} max_lead_lines={max_lead} "
                f"cards={len(res['cards'])} max_card_lines={max_card} max_card_chars={max_chars} ok={view_ok}"
            )
            if bad_leads:
                print("  leads >2 lines:", bad_leads)
            if bad_cards:
                print("  cards >3 lines / >70 chars:", bad_cards)
            await pg.close()
        await b.close()
    print("TYPOGRAPHY:", "PASS" if ok else "FAIL")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
