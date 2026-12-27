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
            <span className="dot" />
            Rust 单文件 CLI · 零运行时依赖 · 本地运行
          </span>
          <h1>
            SSH 断了，
            <br />
            AI 编程会话
            <br />
            <em>还在跑</em>
          </h1>
          <p className="hero-sub">
            在终端里跑 Claude Code / Codex / OpenCode，SSH 一断、终端一关，正在干的回合就没了；
            十几个目录的会话也管不过来。
            vibe-anchor 把会话<b>锚定在独立 tmux server</b> 里——终端只是可随时进出的客户端，
            断线照常跑；一张表看清全部会话，随时接管、离开自动交还，长任务有 goal 闭环按证据验收。
          </p>
          <div className="hero-cta">
            <Button type="primary" size="large" onClick={copy}>
              复制安装命令
            </Button>
            <Button size="large" href="#how">
              看怎么解决
            </Button>
          </div>
          <div className="cmd-box">
            <span className="t-dim">$</span>
            <span className="cmd-text" title={INSTALL}>{INSTALL_SHORT}</span>
            <span className="cmd-note">Rust 单文件 · 依赖系统 tmux</span>
          </div>
          <div className="hero-meta">
            <span><i className="dot" /> 断线 / 合盖会话照常跑</span>
            <span><i className="dot" /> 多会话一表总览（vc list）</span>
            <span><i className="dot" /> 接管即 hold，离开自动交还</span>
            <span><i className="dot" /> Goal 闭环按证据验收</span>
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
