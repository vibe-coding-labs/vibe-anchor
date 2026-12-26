import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { ALL_SECTION_IDS, NAV_GROUPS, groupOfSection } from '../lib/nav';

/** 根据滚动位置算当前所在区块：最后一个顶部已越过阈值线的 section。 */
function currentSectionId(): string {
  const probe = 120;
  let current = ALL_SECTION_IDS[0];
  for (const id of ALL_SECTION_IDS) {
    const el = document.getElementById(id);
    if (!el) continue;
    if (el.getBoundingClientRect().top <= probe) current = id;
  }
  return current;
}

/**
 * 站点导航（单一数据源 nav.ts）：
 * - 桌面：顶部分组主导航 + 右侧细目录（≥1400px）
 * - 移动端（≤960px）：汉堡按钮展开分组菜单面板，跳转后自动收起，Esc/遮罩关闭
 */
export default function SiteNav() {
  const [activeId, setActiveId] = useState<string>(ALL_SECTION_IDS[0]);
  const [open, setOpen] = useState(false);
  const rafRef = useRef<number | null>(null);

  useEffect(() => {
    const update = () => {
      rafRef.current = null;
      setActiveId(currentSectionId());
    };
    const onScroll = () => {
      if (rafRef.current == null) rafRef.current = window.requestAnimationFrame(update);
    };
    update();
    window.addEventListener('scroll', onScroll, { passive: true });
    window.addEventListener('resize', onScroll);
    return () => {
      window.removeEventListener('scroll', onScroll);
      window.removeEventListener('resize', onScroll);
      if (rafRef.current != null) window.cancelAnimationFrame(rafRef.current);
    };
  }, []);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setOpen(false);
    };
    const onResize = () => {
      if (window.innerWidth > 960) setOpen(false);
    };
    window.addEventListener('keydown', onKey);
    window.addEventListener('resize', onResize);
    return () => {
      window.removeEventListener('keydown', onKey);
      window.removeEventListener('resize', onResize);
    };
  }, [open]);

  const close = useCallback(() => setOpen(false), []);
  const activeGroupHref = useMemo(() => groupOfSection(activeId)?.href ?? NAV_GROUPS[0].href, [activeId]);

  return (
    <>
      <nav className="site-nav" aria-label="主导航">
        {NAV_GROUPS.map((g) => (
          <a
            key={g.href}
            href={g.href}
            className={g.href === activeGroupHref ? 'is-active' : ''}
            aria-current={g.href === activeGroupHref ? 'location' : undefined}
          >
            {g.label}
          </a>
        ))}
      </nav>

      <button
        type="button"
        className={`nav-toggle ${open ? 'is-open' : ''}`}
        aria-label={open ? '收起导航菜单' : '展开导航菜单'}
        aria-expanded={open}
        aria-controls="mobile-nav-panel"
        data-testid="nav-toggle"
        onClick={() => setOpen((v) => !v)}
      >
        <span className="nav-toggle-bars" aria-hidden="true">
          <i />
          <i />
          <i />
        </span>
      </button>

      {open ? (
        <>
          <div className="mobile-nav-backdrop" onClick={close} aria-hidden="true" data-testid="nav-backdrop" />
          <div className="mobile-nav-panel" id="mobile-nav-panel" role="dialog" aria-label="站点导航" data-testid="mobile-nav">
            {NAV_GROUPS.map((g) => (
              <div className="mobile-nav-group" key={g.href}>
                <a className="mobile-nav-group-title" href={g.href} onClick={close}>
                  {g.label}
                </a>
                <div className="mobile-nav-children">
                  {g.children.map((c) => (
                    <a
                      key={c.id}
                      href={`#${c.id}`}
                      className={c.id === activeId ? 'is-active' : ''}
                      onClick={close}
                    >
                      {c.label}
                    </a>
                  ))}
                </div>
              </div>
            ))}
          </div>
        </>
      ) : null}

      <aside className="side-anchor" aria-label="页面目录">
        {NAV_GROUPS.map((g) => (
          <div className="side-anchor-group" key={g.href}>
            <a className={`side-anchor-title ${g.href === activeGroupHref ? 'is-active' : ''}`} href={g.href}>
              {g.label}
            </a>
            <div className="side-anchor-children">
              {g.children.map((c) => (
                <a key={c.id} href={`#${c.id}`} className={c.id === activeId ? 'is-active' : ''}>
                  {c.label}
                </a>
              ))}
            </div>
          </div>
        ))}
      </aside>
    </>
  );
}
