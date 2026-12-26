import { Button, message } from 'antd';
import { LazyHero3D } from '../components/LazyScene';
import TerminalDemo from '../components/TerminalDemo';

const INSTALL = './install.sh   # 或: cargo build --release && cp target/release/vibe-anchor ~/.local/bin/';
const INSTALL_SHORT = './install.sh';

export default function Hero() {
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(INSTALL);
      message.success('安装命令已复制');
    } catch {
      message.info(INSTALL);
    }
  };
  return (
    <section className="hero">
      <div className="hero-inner">
        <div>
          <span className="hero-badge">
            <span className="dot" style={{ width: 7, height: 7, borderRadius: '50%', background: 'var(--green)', display: 'inline-block' }} />
            极客自用 · Rust 单文件 CLI · 零运行时依赖
          </span>
          <h1>
            AI 编程会话
            <br />
            挂在 tmux 里，
            <br />
            <em>断线不丢，越夜越稳</em>
          </h1>
          <p className="hero-sub">
            SSH 断了、电脑合盖、终端关了——Claude Code / Codex / OpenCode 的会话照常 7×24 在独立 tmux server
            里跑。随时接管、随时交还；内置 goal 模式让 AI 按预算自动推进、按证据验收、按方法论门控交付。
          </p>
          <div className="hero-cta">
            <Button type="primary" size="large" onClick={copy}>
              复制安装命令
            </Button>
            <Button size="large" href="#goal">
              看 Goal 怎么自动闭环
            </Button>
          </div>
          <div className="cmd-box">
            <span className="t-dim">$</span>
            <span className="cmd-text" title={INSTALL}>{INSTALL_SHORT}</span>
            <span className="cmd-note">Rust 单文件 · 依赖系统 tmux</span>
          </div>
          <div className="hero-meta">
            <span><i className="dot" /> 独立 tmux socket（va）</span>
            <span><i className="dot" /> 多会话 / TUI 列表</span>
            <span><i className="dot" /> Goal 自动续跑 + 证据验收</span>
            <span><i className="dot" /> 支持 Claude Code · Codex · OpenCode</span>
          </div>
        </div>
        <div className="hero-visual">
          <LazyHero3D />
          <div className="hero-term">
            <TerminalDemo />
          </div>
        </div>
      </div>
    </section>
  );
}
