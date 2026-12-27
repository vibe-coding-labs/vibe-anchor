import { useEffect } from 'react';
import { Layout } from 'antd';
import Hero from './sections/Hero';
import ScrollProgress from './components/ScrollProgress';
import GitHubBadge from './components/GitHubBadge';
import SiteNav from './components/SiteNav';
import Problem from './sections/Problem';
import How from './sections/How';
import Demo from './sections/Demo';
import GoalSection from './sections/GoalSection';
import Capabilities from './sections/Capabilities';
import QuickStart from './sections/QuickStart';
import Faq from './sections/Faq';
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
        <Problem />
        <How />
        <Demo />
        <GoalSection />
        <Capabilities />
        <QuickStart />
        <Faq />
      </Content>
      <Footer />
    </Layout>
  );
}
