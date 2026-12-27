import React from 'react';
import ReactDOM from 'react-dom/client';
import { ConfigProvider, theme } from 'antd';
import App from './App';
import './styles/global.css';

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <ConfigProvider
      theme={{
        algorithm: theme.defaultAlgorithm,
        token: {
          colorPrimary: '#e11d2e',
          colorInfo: '#e11d2e',
          colorSuccess: '#15803d',
          colorWarning: '#b45309',
          colorError: '#dc2626',
          colorBgBase: '#ffffff',
          colorBgContainer: '#ffffff',
          colorBgElevated: '#ffffff',
          colorBorder: '#d9dde3',
          colorBorderSecondary: '#e8ebef',
          colorText: '#101418',
          colorTextSecondary: '#5b6570',
          borderRadius: 12,
          fontFamily:
            '-apple-system, BlinkMacSystemFont, "PingFang SC", "Segoe UI", "Noto Sans SC", "Helvetica Neue", sans-serif',
          fontSize: 15,
        },
        components: {
          Collapse: {
            headerBg: '#ffffff',
            contentBg: '#ffffff',
          },
        },
      }}
    >
      <App />
    </ConfigProvider>
  </React.StrictMode>,
);
