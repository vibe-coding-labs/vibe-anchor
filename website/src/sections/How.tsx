import { Card } from 'antd';

const STEPS = [
  {
    n: '01',
    title: '把会话锚在独立 tmux server 里',
    desc: 'vibe-anchor 给每个目录起一个托管会话，跑在独立 socket（tmux -L va）的 tmux server 里，不碰你 default server 上已有的 session。终端、SSH、mosh 都只是可随时进出的客户端——连接断了，会话照常跑。',
  },
  {
    n: '02',
    title: '一条命令起、切、接管',
    desc: 'vc new claude 在当前目录起会话；vc list 一张表看全部会话的状态、目录与时长；vc <目标> 直接接管（会话名 / 短号 2 / 目录 / session-id 前缀都认）。不用记 tmux 命令。',
  },
  {
    n: '03',
    title: '接管即 hold，离开自动交还',
    desc: '你进入会话时自动切「人工接管」（hold），该目录正在跑的 goal 暂停，不和你抢输入；最后一个客户端离开后自动恢复 auto，后台继续跑。',
  },
  {
    n: '04',
    title: '无人值守有兜底，交付有证据',
    desc: '状态识别（working / idle / waiting / retrying / dead）让 watchdog 只在真正需要时出手：死会话重建、空闲催跑、retrying 不打扰。长任务走 goal 闭环：拆任务、阶段门控、validate 连续通过、逐条证据才放行。',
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
          <p className="section-lead">
            底层就是 tmux + 一个单文件 Rust CLI；上面加了一层会话管理、状态机与 goal 闭环。没有魔法，每一步都能用一条命令验证。
          </p>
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
