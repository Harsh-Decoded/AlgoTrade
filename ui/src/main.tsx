import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { RouterProvider } from '@tanstack/react-router'
import { appearance } from './lib/appearance'
import { brand } from './lib/brand'
import { app } from './lib/engine/app'
import { startLive } from './lib/engine/live'
import { theme } from './lib/theme'
import { router } from './router'
// Fonts bundled with the UI (decision 0020): Inter for words (400 / 500 / 700) and Roboto Mono for figures (400).
// Latin + Latin Extended (₹ is in the Latin Extended subset).
import '@fontsource/inter/latin-400.css'
import '@fontsource/inter/latin-ext-400.css'
import '@fontsource/inter/latin-500.css'
import '@fontsource/inter/latin-ext-500.css'
import '@fontsource/inter/latin-700.css'
import '@fontsource/inter/latin-ext-700.css'
import '@fontsource/roboto-mono/latin-400.css'
import '@fontsource/roboto-mono/latin-ext-400.css'
import './globals.css'

// The engine pushes every change (lib/engine/live.ts), so nothing is read again on focus or retried blindly.
const queryClient = new QueryClient({
  defaultOptions: { queries: { retry: false, refetchOnWindowFocus: false } },
})

theme.init()
appearance.init()

const root = createRoot(document.getElementById('root')!)

async function boot() {
  try {
    await startLive(queryClient)
    await app.init()
  } catch {
    // opened in a plain browser (npm run dev): the engine is reachable only inside the desktop window
    root.render(<p className="p-6 text-sm">{brand.product} runs as a desktop app: start it with “just run”.</p>)
    return
  }
  root.render(
    <StrictMode>
      <QueryClientProvider client={queryClient}>
        <RouterProvider router={router} />
      </QueryClientProvider>
    </StrictMode>,
  )
}

void boot()
