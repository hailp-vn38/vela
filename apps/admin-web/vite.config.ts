import tailwindcss from '@tailwindcss/vite'
import vue from '@vitejs/plugin-vue'
import { defineConfig, loadEnv } from 'vite'

export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, '.', '')
  const proxyTarget = env.VITE_DEV_PROXY_TARGET || 'http://127.0.0.1:8000'

  return {
    plugins: [vue(), tailwindcss()],
    resolve: {
      alias: {
        '@': new URL('./src', import.meta.url).pathname,
      },
    },
    server: {
      host: '0.0.0.0',
      port: 5173,
      proxy: {
        '/api': {
          target: proxyTarget,
          changeOrigin: true,
        },
        '/health': proxyTarget,
        '/ready': proxyTarget,
        '/v1': proxyTarget,
        '/mcp/vision/': proxyTarget,
        // Device Push Channel: MQTT over WebSocket to the local Mosquitto (compose.dev-push.yaml).
        '/mqtt-ws': {
          target: env.VITE_DEV_MQTT_WS_TARGET || 'http://127.0.0.1:9001',
          ws: true,
        },
        '/voice': {
          target: proxyTarget,
          ws: true,
        },
      },
    },
    test: {
      environment: 'jsdom',
      include: ['src/**/*.test.ts', '../../packages/knowledge-ui/src/**/*.test.ts'],
    },
  }
})
