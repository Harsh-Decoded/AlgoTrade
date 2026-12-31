// Top bar, on the shell's grey ground with no line under it (PrimeRMS ui-new layout). Left: the brand while the page
// list is hidden (with the button that shows it again, Ctrl B), then the index tickers. Right: search (Ctrl K), the
// client account picker (brief ALG-6 rule A2), the connection lights, the Live switch (brief ALG-9 A1: PAPER while off,
// LIVE in purple while on, where the PAPER badge was), the bell (brief ALG-8c B2), the
// app menu (Appearance, status bar, shortcuts, About, Quit) and, set apart at the far right, Stop new orders (brief
// ALG-8 F5). Every piece is a stock shadcn component.
import type { ReactNode } from 'react'
import { CheckIcon, ChevronDownIcon, EllipsisVerticalIcon, InfoIcon, KeyboardIcon, PaletteIcon, PowerIcon, SearchIcon, ToggleLeftIcon, ToggleRightIcon, UserPlusIcon, UsersIcon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import {
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuGroup,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuShortcut,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu'
import { SidebarTrigger } from '@/components/ui/sidebar'
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip'
import { loginBadge } from '@/components/app/accountWords'
import { StatusBadge } from '@/components/app/badges'
import { AppBrand } from '@/components/app/brand'
import { Light } from '@/components/app/lights'
import { signedPercent, tickerNote } from '@/components/app/marketWords'
import { Keys } from '@/components/app/text'
import { brand } from '@/lib/brand'
import { linkedAccounts, useAccounts, usePickedAccount } from '@/lib/engine/accounts'
import { useAlertAddressStatus } from '@/lib/engine/alertAddress'
import { useDashboard } from '@/lib/engine/dashboard'
import { useHealth } from '@/lib/engine/health'
import { useMarketData, useTickers } from '@/lib/engine/marketData'
import { useRuns } from '@/lib/engine/runs'
import type { AccountView, AlertAddressStatus, Health, Light as LightState, SpotRow } from '@/lib/engine/types'
import { fmtPrice } from '@/lib/format'
import { useToday } from '@/hooks/use-today'
import { isBool, usePref, useSidebarMode } from '@/lib/prefs'
import { shell } from '@/lib/shellState'
import { cn } from '@/lib/utils'
import { accountDialog } from '@/lib/accountDialog'
import { runsDialog } from '@/lib/runsDialog'
import { workspace } from '@/workspace/controller'
import { Bell } from './Bell'
import { quitApp } from './commands'
import { headerLights } from './lights'
import { NewOrdersSwitch } from './NewOrders'

const LIVE_ON_NOTE = 'Live trading is on: runs you made Live send real orders to the broker. Press to turn it off'
const LIVE_OFF_NOTE = 'Paper only: no order goes to the broker. Press to turn on live trading'

/** The index tickers before Market Data has prices for them. */
const TICKERS = ['NIFTY 50', 'SENSEX'] as const

/** One ticker: the name, the price and the change since the previous close, signed and coloured (addendum F.5). */
function Ticker({ row }: { row: TickerRow }) {
  const percent = row.change_percent === null ? null : signedPercent(row.change_percent)
  return (
    <span className="flex items-baseline gap-1.5 pr-3.5">
      <span className="text-muted-foreground">{row.name}</span>
      {row.price === null ? (
        <span className="text-muted-foreground/70">No feed</span>
      ) : (
        <>
          <span className="font-mono">{fmtPrice(row.price)}</span>
          {percent && (
            <span className={cn('font-mono', percent.startsWith('+') && 'text-success', percent.startsWith('−') && 'text-destructive')}>{percent}</span>
          )}
        </>
      )}
    </span>
  )
}

type TickerRow = Pick<SpotRow, 'name' | 'price' | 'change_percent'>

/** NIFTY 50 and SENSEX with live prices (brief ALG-5 part 5c), and how old they are when not fresh. */
function Tickers() {
  const setUp = useMarketData((s) => s.connection.state !== 'not_set_up' && s.connection.state !== 'no_key_store').data ?? false
  const tickers = useTickers().data
  const rows: TickerRow[] = setUp && tickers?.tickers.length ? tickers.tickers : TICKERS.map((name) => ({ name, price: null, change_percent: null }))
  return <TickerStrip rows={rows} note={setUp ? tickerNote(tickers) : { title: 'Prices start once Market Data is set up' }} />
}

/** The tickers as drawn, from plain values (tests). */
export function TickerStrip({ rows, note }: { rows: TickerRow[]; note: { note?: string; title: string } }) {
  return (
    <Tooltip>
      <TooltipTrigger render={<div />} className="flex items-baseline gap-1.5 text-sm whitespace-nowrap">
        {rows.map((row) => (
          <Ticker key={row.name} row={row} />
        ))}
        {note.note && <span className="pr-3.5 text-muted-foreground/70">{note.note}</span>}
        <span className="sr-only">: {note.title}</span>
      </TooltipTrigger>
      <TooltipContent>{note.title}</TooltipContent>
    </Tooltip>
  )
}

function IconButton({ label, keys, onClick, children }: { label: string; keys?: string; onClick: () => void; children: ReactNode }) {
  return (
    <Tooltip>
      <TooltipTrigger render={<Button variant="ghost" size="icon-lg" aria-label={label} aria-keyshortcuts={keys?.replaceAll(' ', '+')} onClick={onClick} />}>
        {children}
      </TooltipTrigger>
      <TooltipContent>
        {label} {keys && <Keys keys={keys} />}
      </TooltipContent>
    </Tooltip>
  )
}

/** The client account picker (rule A2): disabled until an account exists, then the linked accounts with their state. */
function AccountPicker() {
  const accounts = useAccounts((s) => s.accounts).data ?? []
  const marketOpen = useAccounts((s) => s.light.level === 'error').data ?? false
  const [picked, pick] = usePickedAccount()
  const today = useToday()
  return <AccountPickerView accounts={linkedAccounts(accounts)} picked={picked} today={today} marketOpen={marketOpen} onPick={pick} />
}

/** The picker as drawn, from plain values (tests). */
export function AccountPickerView({
  accounts,
  picked,
  today,
  marketOpen,
  onPick,
}: {
  accounts: AccountView[]
  picked: AccountView | null
  today: string
  /** an account without a session shows red (the Broker light's level) */
  marketOpen: boolean
  onPick: (accountId: string) => void
}) {
  if (!picked)
    return (
      <Tooltip>
        {/* a disabled button takes no pointer events, so the tooltip sits on this wrapper */}
        <TooltipTrigger render={<span />}>
          <Button variant="outline" disabled className="w-44 justify-start gap-1.5 bg-transparent font-normal" aria-label="Client account: none yet">
            <UsersIcon />
            No client account
            <ChevronDownIcon className="ml-auto" />
          </Button>
        </TooltipTrigger>
        <TooltipContent>Add a client account in Connections, Client accounts</TooltipContent>
      </Tooltip>
    )
  return (
    <DropdownMenu>
      <Tooltip>
        <TooltipTrigger
          render={
            <DropdownMenuTrigger
              render={<Button variant="outline" className="w-44 justify-start gap-1.5 bg-transparent font-normal" aria-label={`Client account: ${picked.name}`} />}
            />
          }
        >
          <UsersIcon />
          <span className="truncate">{picked.name}</span>
          <ChevronDownIcon className="ml-auto" />
        </TooltipTrigger>
        <TooltipContent>The client account the pages show; the Dashboard shows all of them</TooltipContent>
      </Tooltip>
      <DropdownMenuContent align="end" className="w-64">
        <DropdownMenuGroup aria-label="Client accounts">
          {accounts.map((a) => {
            const badge = loginBadge(a, today, marketOpen)
            return (
              <DropdownMenuItem key={a.account_id} onClick={() => onPick(a.account_id)}>
                {a.account_id === picked.account_id ? <CheckIcon /> : <span className="size-4" aria-hidden="true" />}
                {a.name}
                <StatusBadge tone={badge.tone} className="ml-auto">
                  {badge.word}
                </StatusBadge>
              </DropdownMenuItem>
            )
          })}
        </DropdownMenuGroup>
        <DropdownMenuSeparator />
        <DropdownMenuGroup>
          <DropdownMenuItem
            onClick={() => {
              workspace.open('/accounts')
              accountDialog.add()
            }}
          >
            <UserPlusIcon />
            Add account
          </DropdownMenuItem>
          <DropdownMenuItem onClick={() => workspace.open('/accounts')}>
            <UsersIcon />
            Manage client accounts
          </DropdownMenuItem>
        </DropdownMenuGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

/** Data, Broker and TradingView (decision 0023, pick 7). */
export function HeaderLights({
  health,
  lastAlertAt,
  data = null,
  broker = null,
  alertAddress = null,
}: {
  health: Health | null
  lastAlertAt: string | null
  data?: LightState | null
  broker?: LightState | null
  alertAddress?: AlertAddressStatus | null
}) {
  return (
    <div role="group" aria-label="Connections" className="flex items-center gap-0.5">
      {headerLights(health, lastAlertAt, data, broker, alertAddress).map((l) => (
        <Light key={l.label} tone={l.tone} label={l.label} detail={l.detail} />
      ))}
    </div>
  )
}

/**
 * The Live switch (brief ALG-9 A1): PAPER on the muted ground with a dashed edge while live trading is off, LIVE solid
 * in purple while it is on (decision 0020: purple is used for nothing else). Pressing it asks first: Turn on live
 * trading (the checks, LIVE typed) or Turn off live trading. Disabled until the engine runs.
 */
export function LiveSwitchButton({ on, disabled = false, onPress }: { on: boolean; disabled?: boolean; onPress: () => void }) {
  const note = on ? LIVE_ON_NOTE : LIVE_OFF_NOTE
  const Icon = on ? ToggleRightIcon : ToggleLeftIcon
  return (
    <Tooltip>
      <TooltipTrigger
        render={<button type="button" aria-pressed={on} aria-label={`${on ? 'LIVE' : 'PAPER'}: ${note}`} disabled={disabled} onClick={onPress} />}
        className={cn(
          'inline-flex h-6.5 items-center gap-1.5 rounded-md border-[1.5px] pr-2.5 pl-[7px] text-xs font-semibold tracking-[0.08em] outline-none focus-visible:ring-3 focus-visible:ring-ring/50 disabled:opacity-60 [&_svg]:size-[17px]',
          on ? 'border-info bg-info text-info-foreground hover:bg-info/85' : 'border-dashed border-foreground/45 bg-muted text-foreground hover:bg-muted/70',
        )}
      >
        <Icon aria-hidden="true" />
        {on ? 'LIVE' : 'PAPER'}
      </TooltipTrigger>
      <TooltipContent>{note}</TooltipContent>
    </Tooltip>
  )
}

/** The Live switch with the engine's state. */
function LiveSwitch() {
  const runs = useRuns((p) => p.live_switch.on)
  const on = runs.data ?? false
  return <LiveSwitchButton on={on} disabled={runs.data === undefined} onPress={() => (on ? runsDialog.liveOff() : runsDialog.liveOn())} />
}

function AppMenu() {
  const [statusBar, setStatusBar] = usePref<boolean>('shell.statusbar', true, isBool)
  return (
    <DropdownMenu>
      <Tooltip>
        <TooltipTrigger render={<DropdownMenuTrigger render={<Button variant="ghost" size="icon-lg" aria-label="Menu" />} />}>
          <EllipsisVerticalIcon />
        </TooltipTrigger>
        <TooltipContent>Menu</TooltipContent>
      </Tooltip>
      <DropdownMenuContent align="end" className="w-60">
        <DropdownMenuGroup>
          <DropdownMenuItem onClick={() => shell.open('appearance')}>
            <PaletteIcon />
            Appearance
          </DropdownMenuItem>
          <DropdownMenuCheckboxItem checked={statusBar} onCheckedChange={(v) => setStatusBar(v)}>
            Status bar
          </DropdownMenuCheckboxItem>
          <DropdownMenuItem onClick={() => shell.open('shortcuts')}>
            <KeyboardIcon />
            Keyboard shortcuts
            <DropdownMenuShortcut>F1</DropdownMenuShortcut>
          </DropdownMenuItem>
        </DropdownMenuGroup>
        <DropdownMenuSeparator />
        <DropdownMenuGroup>
          <DropdownMenuItem onClick={() => shell.open('about')}>
            <InfoIcon />
            About this copy
          </DropdownMenuItem>
        </DropdownMenuGroup>
        <DropdownMenuSeparator />
        <DropdownMenuGroup>
          <DropdownMenuItem variant="destructive" onClick={quitApp}>
            <PowerIcon />
            Quit {brand.product}
            <DropdownMenuShortcut>Ctrl Q</DropdownMenuShortcut>
          </DropdownMenuItem>
        </DropdownMenuGroup>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}

export function TopBar() {
  const { shown } = useSidebarMode()
  const health = useHealth()
  const lastAlertAt = useDashboard((d) => d.receipts.find((r) => r.outcome === 'accepted')?.received_at ?? null).data ?? null
  const dataLight = useMarketData((s) => s.light).data ?? null
  const brokerLight = useAccounts((s) => s.light).data ?? null
  const alertAddress = useAlertAddressStatus().data ?? null
  return (
    <header data-region="topbar" className="flex h-(--header-height) shrink-0 items-center gap-2 bg-sidebar px-2">
      {!shown && (
        <Tooltip>
          <TooltipTrigger render={<SidebarTrigger aria-keyshortcuts="Control+B" />} />
          <TooltipContent>
            Show the page list <Keys keys="Ctrl B" />
          </TooltipContent>
        </Tooltip>
      )}
      {!shown && <AppBrand place="bar" />}
      <div className="flex min-w-0 flex-1 items-center overflow-hidden">
        <Tickers />
      </div>
      <div className="flex shrink-0 items-center gap-1.5">
        <IconButton label="Search pages and actions" keys="Ctrl K" onClick={() => shell.open('palette')}>
          <SearchIcon />
        </IconButton>
        <AccountPicker />
        <HeaderLights health={health} lastAlertAt={lastAlertAt} data={dataLight} broker={brokerLight} alertAddress={alertAddress} />
        <LiveSwitch />
        <Bell />
        <AppMenu />
        <span className="mx-0.5 h-5 w-px bg-border" aria-hidden="true" />
        <NewOrdersSwitch />
      </div>
    </header>
  )
}
