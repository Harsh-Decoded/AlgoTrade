import type { Plugin } from 'vite'
import { defineConfig } from 'vitest/config'
import react from '@vitejs/plugin-react'
import tailwindcss from '@tailwindcss/vite'
// The visible brand comes from ../brand (decision 0022): the one place to rename the product.
import brand from '../brand/brand.json' with { type: 'json' }

/** The brand folder as a file path (works on Windows too, where the URL path starts with a drive letter). */
const brandDir = decodeURIComponent(new URL('../brand', import.meta.url).pathname).replace(/^\/([A-Za-z]:)/, '$1')

/** `%BRAND_PRODUCT%` in index.html → the product name. */
function brandHtml(): Plugin {
  return {
    name: 'app-brand',
    transformIndexHtml: { order: 'pre', handler: (html) => html.replaceAll('%BRAND_PRODUCT%', brand.product) },
  }
}

// The desktop shell (src-tauri/tauri.conf.json) opens this dev server: loopback only, never the LAN.
export default defineConfig({
  plugins: [react(), tailwindcss(), brandHtml()],
  define: {
    __BRAND__: JSON.stringify({ product: brand.product }),
  },
  resolve: { alias: { '@': '/src', '@brand': brandDir } },
  test: { setupFiles: ['src/test/setup.ts'] },
  clearScreen: false,
  server: {
    host: '127.0.0.1',
    port: 1420,
    strictPort: true,
    // the brand folder sits beside ui/, outside the default serving root
    fs: { allow: ['.', brandDir] },
  },
  build: {
    outDir: 'dist',
    emptyOutDir: true,
    // the desktop webviews: WebView2 (Windows, Chromium) and WebKitGTK 2.4x (Linux)
    target: 'es2022',
    sourcemap: true,
    rolldownOptions: {
      output: {
        codeSplitting: {
          groups: [
            { name: 'react', test: /node_modules[\\/](react|react-dom|scheduler)[\\/]/ },
            { name: 'tanstack', test: /node_modules[\\/]@tanstack[\\/]/ },
            { name: 'base-ui', test: /node_modules[\\/]@base-ui[\\/]/ },
            { name: 'vendor', test: /node_modules[\\/]/ },
          ],
        },
      },
    },
  },
})
