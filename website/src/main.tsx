import React from 'react';
import ReactDOM from 'react-dom/client';
import { ConfigProvider, theme } from 'antd';
import App from './App';
import './styles/global.css';

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <ConfigProvider
      theme={{
        algorithm: theme.darkAlgorithm,
        token: {
          colorPrimary: '#38bdf8',
          colorInfo: '#38bdf8',
          colorSuccess: '#34d399',
          colorWarning: '#f59e0b',
          colorError: '#f87171',
          colorBgBase: '#0b1016',
          colorBgContainer: '#111821',
          colorBgElevated: '#151d29',
          colorBorder: '#243244',
          colorBorderSecondary: '#1a2432',
          colorText: '#e6edf5',
          colorTextSecondary: '#93a4b8',
          borderRadius: 12,
          fontFamily:
            '-apple-system, BlinkMacSystemFont, "PingFang SC", "Segoe UI", "Noto Sans SC", "Helvetica Neue", sans-serif',
          fontSize: 15,
        },
      }}
    >
      <App />
    </ConfigProvider>
  </React.StrictMode>,
);
