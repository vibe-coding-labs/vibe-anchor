import { useEffect } from 'react';
import { Anchor, Layout } from 'antd';
import Hero from './sections/Hero';
import StatsBanner from './sections/StatsBanner';
import ScrollProgress from './components/ScrollProgress';
import Problem from './sections/Problem';
import Capabilities from './sections/Capabilities';
import Architecture from './sections/Architecture';
import GoalSection from './sections/GoalSection';
import MethodologySection from './sections/MethodologySection';
import UseCases from './sections/UseCases';
import Faq from './sections/Faq';
import CommandCheatsheet from './sections/CommandCheatsheet';
import ToolsSection from './sections/ToolsSection';
import ValueCompare from './sections/ValueCompare';
import FeatureMatrix from './sections/FeatureMatrix';
import QuickStart from './sections/QuickStart';
import Footer from './sections/Footer';

const { Header, Content } = Layout;

export default function App() {
  // 进视口显现（轻量 IntersectionObserver，无外部依赖）
  useEffect(() => {
    const els = document.querySelectorAll<HTMLElement>('.reveal');
    const io = new IntersectionObserver(
      (entries) => {
        for (const e of entries) {
          if (e.isIntersecting) {
            e.target.classList.add('is-visible');
            io.unobserve(e.target);
          }
        }
      },
      { threshold: 0.12 },
    );
    els.forEach((el) => io.observe(el));
    return () => io.disconnect();
  }, []);

  return (
    <Layout className="site-layout">
      <ScrollProgress />
      <Header className="site-header">
        <div className="site-header-inner">
          <a className="brand" href="#top">
            <img src={`${import.meta.env.BASE_URL}logo.svg`} alt="vibe-anchor" width={30} height={30} />
            <span>vibe-anchor</span>
          </a>
          <nav className="site-nav">
            <a href="#problem">解决什么</a>
            <a href="#capabilities">核心能力</a>
            <a href="#architecture">架构</a>
            <a href="#usecases">场景</a>
            <a href="#goal">Goal 闭环</a>
            <a href="#methodology">方法论</a>
            <a href="#tools">支持的工具</a>
            <a href="#compare">价值对比</a>
            <a href="#quickstart">快速开始</a>
            <a href="#faq">FAQ</a>
          </nav>
        </div>
      </Header>
      <Content>
        <div id="top" />
        <Hero />
        <StatsBanner />
        <Problem />
        <Capabilities />
        <Architecture />
        <UseCases />
        <GoalSection />
        <MethodologySection />
        <ToolsSection />
        <ValueCompare />
        <FeatureMatrix />
        <QuickStart />
        <CommandCheatsheet />
        <Faq />
      </Content>
      <Footer />
      <Anchor
        className="side-anchor"
        affix
        offsetTop={96}
        items={[
          { key: 'problem', href: '#problem', title: '解决什么' },
          { key: 'capabilities', href: '#capabilities', title: '核心能力' },
          { key: 'architecture', href: '#architecture', title: '架构' },
          { key: 'usecases', href: '#usecases', title: '使用场景' },
          { key: 'goal', href: '#goal', title: 'Goal 闭环' },
          { key: 'methodology', href: '#methodology', title: '方法论' },
          { key: 'tools', href: '#tools', title: '支持工具' },
          { key: 'compare', href: '#compare', title: '价值对比' },
          { key: 'matrix', href: '#matrix', title: '功能矩阵' },
          { key: 'quickstart', href: '#quickstart', title: '快速开始' },
          { key: 'cheatsheet', href: '#cheatsheet', title: '命令速查' },
          { key: 'faq', href: '#faq', title: 'FAQ' },
        ]}
      />
    </Layout>
  );
}
