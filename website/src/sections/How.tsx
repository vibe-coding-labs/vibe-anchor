import { Card } from 'antd';

const STEPS = [
  {
    n: '01',
    title: '把会话锚在独立 tmux server 里',
    desc: '每个目录一个托管会话，跑在独立 socket（tmux -L va）里，不碰你的 default server；终端断线，会话照常跑。',
  },
  {
    n: '02',
    title: '一条命令起、切、接管',
    desc: 'vc new 起会话，vc list 一张表看全局，vc <目标> 直接接管——会话名、短号、目录都认，不用记 tmux 命令。',
  },
  {
    n: '03',
    title: '接管即 hold，离开自动交还',
    desc: '进入会话自动切 hold 并暂停该目录 goal，不抢输入；最后一个客户端离开后恢复 auto，后台继续跑。',
  },
  {
    n: '04',
    title: '无人值守有兜底，交付有证据',
    desc: '状态识别让 watchdog 只在真停滞时出手；长任务走 goal 闭环，validate 连续通过、逐条证据才放行。',
  },
];

/** 怎么解决：4 步讲清锚定原理，配一张结构图。 */
export default function How() {
  return (
    <section className="section section-alt" id="how">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">怎么解决</span>
          <h2 className="section-title">四步，把「挂在终端里」变成「锚在机器上」</h2>
          <p className="section-lead">底层只有 tmux 和一个单文件 Rust CLI，每一步都能用一条命令验证。</p>
        </div>

        <div className="how-flow reveal" aria-label="vibe-anchor 结构示意">
          <div className="how-col">
            <div className="how-col-title">你的入口（可随时进出）</div>
            <div className="how-node">SSH / mosh 终端</div>
            <div className="how-node">vc / va 命令</div>
          </div>
          <div className="how-arrow" aria-hidden="true">
            attach / detach
          </div>
          <div className="how-col how-col-main">
            <div className="how-col-title">独立 tmux server（socket va）</div>
            <div className="how-sessions">
              <div className="how-session">
                <span className="how-dot st-working" />
                va-vibe-anchor-2 <em>claude · auto · 2分钟</em>
              </div>
              <div className="how-session">
                <span className="how-dot st-idle" />
                va-api-server-1 <em>codex · hold · 18分钟</em>
              </div>
              <div className="how-session">
                <span className="how-dot st-retrying" />
                va-data-etl-3 <em>opencode · auto · 1分钟</em>
              </div>
            </div>
            <div className="how-col-foot">SSH 断了，这里的进程照常运行</div>
          </div>
          <div className="how-arrow" aria-hidden="true">
            驱动 / 兜底
          </div>
          <div className="how-col">
            <div className="how-col-title">自动化层</div>
            <div className="how-node">状态识别 + ensure / keep</div>
            <div className="how-node">goal 闭环 + watchdog</div>
          </div>
        </div>

        <div className="grid-2" style={{ marginTop: 26 }}>
          {STEPS.map((s, i) => (
            <Card key={s.n} className="how-card reveal" styles={{ body: { padding: 24 } }} style={{ '--delay': `${i * 0.05}s` } as React.CSSProperties}>
              <div className="how-step-n">{s.n}</div>
              <h3>{s.title}</h3>
              <p>{s.desc}</p>
            </Card>
          ))}
        </div>
      </div>
    </section>
  );
}
