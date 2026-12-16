// Page registry: every page of the page list (lib/nav.ts) and what renders for it. Pages are built one by one, each
// after its own brief and preview. A page not built yet has no route: the page list shows it disabled with "Not built
// yet", search leaves it out and its URL falls back to the Dashboard.
import { lazy, type ComponentType, type LazyExoticComponent } from 'react'
import type { LucideIcon } from 'lucide-react'
import { NAV, NAV_GROUPS, type NavGroup } from '@/lib/nav'

export type PageDef = {
  path: string
  /** sentence case, words not symbols */
  label: string
  icon: LucideIcon
  group: NavGroup
  keywords?: string
  /** the built screen; undefined = not built yet (no route) */
  component?: LazyExoticComponent<ComponentType>
}

const BUILT: Record<string, LazyExoticComponent<ComponentType>> = {
  '/': lazy(() => import('@/pages/dashboard/DashboardPage').then((m) => ({ default: m.DashboardPage }))),
  '/market-data': lazy(() => import('@/pages/market-data/MarketDataPage').then((m) => ({ default: m.MarketDataPage }))),
  '/instruments': lazy(() => import('@/pages/instruments/InstrumentsPage').then((m) => ({ default: m.InstrumentsPage }))),
  '/accounts': lazy(() => import('@/pages/accounts/AccountsPage').then((m) => ({ default: m.AccountsPage }))),
  '/interactive': lazy(() => import('@/pages/interactive/InteractivePage').then((m) => ({ default: m.InteractivePage }))),
  '/strategies': lazy(() => import('@/pages/strategies/StrategiesPage').then((m) => ({ default: m.StrategiesPage }))),
  '/tradingview': lazy(() => import('@/pages/tradingview/TradingViewPage').then((m) => ({ default: m.TradingViewPage }))),
  '/running': lazy(() => import('@/pages/running/RunningPage').then((m) => ({ default: m.RunningPage }))),
  '/new-run': lazy(() => import('@/pages/new-run/NewRunPage').then((m) => ({ default: m.NewRunPage }))),
  '/paper': lazy(() => import('@/pages/paper/PaperPage').then((m) => ({ default: m.PaperPage }))),
  '/positions': lazy(() => import('@/pages/positions/PositionsPage').then((m) => ({ default: m.PositionsPage }))),
  '/orders': lazy(() => import('@/pages/orders/OrdersPage').then((m) => ({ default: m.OrdersPage }))),
  '/trades': lazy(() => import('@/pages/trades/TradesPage').then((m) => ({ default: m.TradesPage }))),
  '/trade-history': lazy(() => import('@/pages/trade-history/TradeHistoryPage').then((m) => ({ default: m.TradeHistoryPage }))),
  '/logs': lazy(() => import('@/pages/logs/LogsPage').then((m) => ({ default: m.LogsPage }))),
  '/settings': lazy(() => import('@/pages/settings/SettingsPage').then((m) => ({ default: m.SettingsPage }))),
}

export const PAGES: PageDef[] = NAV.map((it) => ({
  path: it.to,
  label: it.label,
  icon: it.icon,
  group: it.group,
  keywords: it.keywords,
  component: BUILT[it.to],
}))

const BY_PATH = new Map(PAGES.map((p) => [p.path, p]))

export const pageOf = (path: string): PageDef | undefined => BY_PATH.get(path)
/** A built page of this path (the only ones with a route). */
export const routeOf = (path: string): PageDef | undefined => (BY_PATH.get(path)?.component ? BY_PATH.get(path) : undefined)
export const isBuilt = (p: PageDef) => !!p.component

/** Ctrl 1 … Ctrl 9 (and Alt 1 … 9), in this order; a page gets its number when it is built. */
export const NUMBERED: readonly string[] = ['/', '/market-data', '/instruments', '/accounts', '/interactive', '/strategies', '/tradingview', '/running', '/new-run']

export type PageGroup = (typeof NAV_GROUPS)[number] & { pages: PageDef[] }

/** The pages by group in the groups' order; a group with none of them is left out. */
export const pagesByGroup = (pages: PageDef[]): PageGroup[] =>
  NAV_GROUPS.map((g) => ({ ...g, pages: pages.filter((p) => p.group === g.id) })).filter((g) => g.pages.length > 0)
