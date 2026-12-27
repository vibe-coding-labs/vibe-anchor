import { LazyPipeline3D, LazyGoal3D } from '../components/LazyScene';

/** 产品演示：两个 3D 可视化都对应真实产品机制，不是抽象装饰。 */
export default function Demo() {
  return (
    <section className="section" id="demo">
      <div className="section-inner">
        <div className="section-head reveal">
          <span className="section-kicker">产品演示</span>
          <h2 className="section-title">断线不丢，是怎么发生的？</h2>
          <p className="section-lead">
            下面两个 3D 场景直接画的是 vibe-anchor 的真实数据流与门控流程，每一步都有图例和对应命令。
          </p>
        </div>

        <div className="demo-showcase reveal">
          <div className="demo-copy">
            <h3>SSH 断线 → 会话照常跑 → 重连接管</h3>
            <p>
              左边是你的终端，中间是独立 tmux server（socket <code>va</code>），右边是跑在里面的锚定会话。
              断线时连接变红、SSH 这一跳消失，但 tmux server 和会话进程完全不受影响；重连后 <code>vc</code>{' '}
              直接接回同一屏幕、同一进程。
            </p>
            <ul className="demo-points">
              <li>
                <strong>tmux -L va</strong>：独立 socket，不干扰 default server 上已有的会话
              </li>
              <li>
                <strong>会话名</strong>：<code>va-api-server-1</code>，按目录隔离、可多会话
              </li>
              <li>
                <strong>状态</strong>：working / idle / waiting / retrying 由屏幕内容识别，不靠猜
              </li>
            </ul>
          </div>
          <div className="demo-visual">
            <LazyPipeline3D className="scene3d-tall" />
            <div className="demo-legend">
              <span><i className="legend-dot st-working" /> working</span>
              <span><i className="legend-dot st-idle" /> idle</span>
              <span><i className="legend-dot st-retrying" /> retrying</span>
              <span><i className="legend-line" /> 连接 / 续跑</span>
            </div>
          </div>
        </div>

        <div className="demo-showcase demo-showcase-flip reveal">
          <div className="demo-copy">
            <h3>Goal 闭环：阶段 → validate → 证据 → achieve</h3>
            <p>
              长任务不是「再喊 AI 继续」，而是把目标拆成任务，每个任务走一套阶段门控：当前阶段没走完、
              validate 没连续通过、验收标准没有逐条证据，都不允许标记完成。
            </p>
            <ul className="demo-points">
              <li>
                <strong>阶段门控</strong>：research → plan → implement → review → verify → retro
              </li>
              <li>
                <strong>validate 连续通过</strong>：默认 2 轮（strict 3 轮），只自动覆盖第 1 条标准
              </li>
              <li>
                <strong>逐条证据</strong>：必须带文件/命令/真实输出锚点，敷衍与重复会被拒
              </li>
            </ul>
          </div>
          <div className="demo-visual">
            <LazyGoal3D className="scene3d-tall" />
            <div className="demo-legend">
              <span><i className="legend-dot st-idle" /> 已验证 / 已通过</span>
              <span><i className="legend-dot st-working" /> 进行中</span>
              <span><i className="legend-dot st-dead" /> 未通过的门（阻断）</span>
            </div>
          </div>
        </div>
      </div>
    </section>
  );
}
