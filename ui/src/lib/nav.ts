// Information architecture: every page, each in one of five groups (screen flow, design round 3). Shared by the page
// list and the search. One operator, so there are no roles to filter by.
import type { LucideIcon } from 'lucide-react'
import {
  ActivityIcon,
  ArrowLeftRightIcon,
  CableIcon,
  ChartCandlestickIcon,
  ChartLineIcon,
  CirclePlusIcon,
  ClipboardListIcon,
  FlaskConicalIcon,
  HistoryIcon,
  LayersIcon,
  LayoutDashboardIcon,
  ListIcon,
  NotebookPenIcon,
  PlugZapIcon,
  ScrollTextIcon,
  Settings2Icon,
  SettingsIcon,
  UsersIcon,
  WebhookIcon,
  WorkflowIcon,
} from 'lucide-react'

/** The page groups: the sidebar's rail and headings, in this order. */
export const NAV_GROUPS = [
  { id: 'trading', label: 'Trading', icon: ChartCandlestickIcon },
  { id: 'records', label: 'Records', icon: HistoryIcon },
  { id: 'connections', label: 'Connections', icon: CableIcon },
  { id: 'testing', label: 'Testing', icon: FlaskConicalIcon },
  { id: 'settings', label: 'Settings', icon: Settings2Icon },
] as const
export type NavGroup = (typeof NAV_GROUPS)[number]['id']

export type NavItem = {
  to: string
  group: NavGroup
  label: string
  icon: LucideIcon
  /** extra words the search matches */
  keywords?: string
}

export const NAV: NavItem[] = [
  { to: '/', group: 'trading', label: 'Dashboard', icon: LayoutDashboardIcon, keywords: 'home alerts decisions health' },
  { to: '/running', group: 'trading', label: 'Running strategies', icon: ActivityIcon, keywords: 'runs' },
  { to: '/new-run', group: 'trading', label: 'New strategy run', icon: CirclePlusIcon, keywords: 'start run' },
  { to: '/strategies', group: 'trading', label: 'Strategies', icon: WorkflowIcon, keywords: 'scripts alert mapping' },
  { to: '/positions', group: 'trading', label: 'Positions', icon: LayersIcon, keywords: 'legs hedge' },
  { to: '/orders', group: 'trading', label: 'Orders', icon: ClipboardListIcon, keywords: 'order book' },
  { to: '/trades', group: 'trading', label: 'Trades', icon: ArrowLeftRightIcon, keywords: 'fills' },
  { to: '/trade-history', group: 'records', label: 'Trade history', icon: HistoryIcon, keywords: 'p&l report' },
  { to: '/logs', group: 'records', label: 'Logs and alerts', icon: ScrollTextIcon, keywords: 'events audit chain' },
  { to: '/tradingview', group: 'connections', label: 'TradingView alerts', icon: WebhookIcon, keywords: 'webhook receiver' },
  { to: '/market-data', group: 'connections', label: 'Market Data', icon: ChartLineIcon, keywords: 'feed prices' },
  { to: '/interactive', group: 'connections', label: 'Interactive API', icon: PlugZapIcon, keywords: 'broker orders session' },
  { to: '/accounts', group: 'connections', label: 'Client accounts', icon: UsersIcon, keywords: 'broker login' },
  { to: '/instruments', group: 'connections', label: 'Instruments', icon: ListIcon, keywords: 'master lot size expiry' },
  { to: '/paper', group: 'testing', label: 'Paper trading', icon: NotebookPenIcon, keywords: 'ledger simulated' },
  { to: '/settings', group: 'settings', label: 'Settings', icon: SettingsIcon, keywords: 'configuration' },
]
