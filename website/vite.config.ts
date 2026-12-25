import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// GitHub Pages 项目页路径：/vibe-anchor/。本地 dev 也走同一 base，保持资源路径一致。
export default defineConfig({
  plugins: [react()],
  base: '/vibe-anchor/',
  build: {
    rollupOptions: {
      output: {
        manualChunks: {
          antd: ['antd'],
          three: ['three'],
        },
      },
    },
  },
  server: {
    host: '127.0.0.1',
    port: 41733,
  },
  preview: {
    host: '127.0.0.1',
    port: 41734,
  },
});
