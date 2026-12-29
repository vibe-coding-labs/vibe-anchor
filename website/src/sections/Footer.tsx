export default function Footer() {
  return (
    <footer className="site-footer">
      <div className="site-footer-inner">
        <span>
          <strong>vibe-anchor</strong> — 把 AI 编程会话锚在 tmux 里，断线不丢、越夜越稳。
        </span>
        <span style={{ display: 'inline-flex', gap: 16, flexWrap: 'wrap' }}>
          <a href="https://github.com/vibe-coding-labs/vibe-anchor" target="_blank" rel="noreferrer">
            GitHub 仓库
          </a>
          <span>v0.2.0</span>
          <span>Rust 开源 CLI · 本地运行 · 零外部资源</span>
        </span>
      </div>
    </footer>
  );
}
