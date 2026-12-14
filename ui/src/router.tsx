// One shell for every path: the URL path names the page inside it, so Back / Forward and toast links open it.
import { createRootRoute, createRoute, createRouter, Outlet } from '@tanstack/react-router'
import { AppToaster } from '@/components/app/toaster'
import { TooltipProvider } from '@/components/ui/tooltip'
import { AppGate } from './shell/AppGate'

const rootRoute = createRootRoute({
  component: () => (
    <AppToaster>
      <TooltipProvider delay={500}>
        <Outlet />
      </TooltipProvider>
    </AppToaster>
  ),
})

const homeRoute = createRoute({ getParentRoute: () => rootRoute, path: '/', component: AppGate })
const pageRoute = createRoute({ getParentRoute: () => rootRoute, path: '$', component: AppGate })

export const router = createRouter({
  routeTree: rootRoute.addChildren([homeRoute, pageRoute]),
  defaultPreload: false,
})

declare module '@tanstack/react-router' {
  interface Register {
    router: typeof router
  }
}
