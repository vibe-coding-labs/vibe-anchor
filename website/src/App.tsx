import { useEffect } from 'react';
import { Layout } from 'antd';
import Hero from './sections/Hero';
import StatsBanner from './sections/StatsBanner';
import ScrollProgress from './components/ScrollProgress';
import GitHubBadge from './components/GitHubBadge';
import SiteNav from './components/SiteNav';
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
      <GitHubBadge />
      <Header className="site-header">
        <div className="site-header-inner">
          <a className="brand" href="#top">
            <img src={`${import.meta.env.BASE_URL}logo.svg`} alt="vibe-anchor" width={30} height={30} />
            <span>vibe-anchor</span>
          </a>
          <SiteNav />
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
    </Layout>
  );
}
