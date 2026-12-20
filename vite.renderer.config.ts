import { resolve } from 'node:path'
import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'

const singleBundle = process.env.SINGLE_BUNDLE === '1'

export default defineConfig({
  root: resolve(__dirname, 'src/renderer'),
  base: './',
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      '@shared': resolve(__dirname, 'src/shared')
    }
  },
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true
  },
  build: {
    outDir: resolve(__dirname, singleBundle ? 'dist-demo' : 'dist-renderer'),
    emptyOutDir: true,
    rolldownOptions: singleBundle
      ? {
          output: {
            codeSplitting: false
          }
        }
      : {
          output: {
            manualChunks(id) {
              if (!id.includes('node_modules')) return undefined
              if (id.includes('motion') || id.includes('framer-motion')) return 'vendor-motion'
              if (id.includes('lucide-react')) return 'vendor-icons'
              if (id.includes('react-dom') || id.includes('/react/') || id.includes('\\react\\')) {
                return 'vendor-react'
              }
              return undefined
            }
          }
        }
  }
})
