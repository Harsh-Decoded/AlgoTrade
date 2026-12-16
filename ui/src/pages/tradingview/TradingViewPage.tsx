// TradingView alerts (brief ALG-7 part 7b, approved preview docs/design/screens/tradingview-alerts): the address
// TradingView sends alerts to, straight to this PC on the owner's own domain (decisions 0029, 0030), and every alert
// received with its result. Two tabs: Setup (the address, its six steps, the certificate, the allowed senders, the checks
// and the secret codes) and Received (today's messages, one in full in a side sheet). The renewal alert's "Renew now"
// links here with "?renew=1": the page renews once and clears the URL, so Back does not renew again. Nothing here trades
// (rule G1).
import { useEffect, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { useLocation, useNavigate } from '@tanstack/react-router'
import { ListIcon, RotateCwIcon, Settings2Icon } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs'
import { StatusBadge } from '@/components/app/badges'
import { chainHref } from '@/components/app/chainLink'
import { PageHeader } from '@/components/app/data'
import { ErrorState } from '@/components/app/states'
import { useDebounced } from '@/hooks/use-debounced'
import { useToday } from '@/hooks/use-today'
import { failed } from '@/lib/accountDialog'
import { copyText } from '@/lib/clipboard'
import { reloadAlertAddress, useAlertAddressView } from '@/lib/engine/alertAddress'
import { engine } from '@/lib/engine/api'
import { useHealth } from '@/lib/engine/health'
import { useReceived, useReceivedDetail } from '@/lib/engine/received'
import { useStrategies } from '@/lib/engine/strategies'
import type { AlertAddressView, ReceivedRow, ResultFilter, StrategiesView } from '@/lib/engine/types'
import { fmtClock, fmtInt } from '@/lib/format'
import { useDensity } from '@/lib/prefs'
import { toast } from '@/lib/toast'
import { workspace } from '@/workspace/controller'
import { DetailSheet, ReceivedCard, type ReceivedCardProps } from './received'
import { SendersDialog } from './SendersDialog'
import { SetupSkeleton, SetupTab, type SetupActions } from './setup'

/** This page's path; typed as a plain path like every page open (the router has one route for all pages). */
const PAGE_PATH: string = '/tradingview'

/** The search asks the engine once the typing pauses this long. */
const SEARCH_PAUSE_MS = 300

export type Tab = 'setup' | 'received'

/** Why the screen is not current, and since when. */
export type Stale = { reason: string; since: string | number }

export type TradingViewScreenProps = {
  tab: Tab
  onTab: (tab: Tab) => void
  view?: AlertAddressView
  error: unknown
  /** null while the screen is current */
  stale: Stale | null
  onRetry: () => void
  strategies?: StrategiesView
  strategiesError: unknown
  onRetryStrategies: () => void
  /** the IST day, "2026-12-15" */
  today: string
  actions: SetupActions
  received: ReceivedCardProps
}

/** The page without its data sources, so every state can be drawn from plain values (tests). */
export function TradingViewScreen({ tab, onTab, view, error, stale, onRetry, strategies, strategiesError, onRetryStrategies, today, actions, received }: TradingViewScreenProps) {
  const count = received.pages?.[0]?.counts.all
  return (
    <div className="mx-auto flex w-full max-w-[1280px] flex-col gap-4 p-4">
      <PageHeader title="TradingView alerts" description="The address TradingView sends alerts to, straight to this PC on your own domain, and every alert received with its result." />
      {stale && (
        <p className="flex flex-wrap items-center gap-2 text-warning" role="status">
          Not updating since {fmtClock(stale.since)}: {stale.reason}
          <Button size="sm" variant="outline" onClick={onRetry}>
            <RotateCwIcon data-icon="inline-start" />
            Try again
          </Button>
        </p>
      )}
      <Tabs value={tab} onValueChange={(value) => onTab(value as Tab)} className="gap-4">
        <TabsList variant="line" className="w-full justify-start border-b">
          <TabsTrigger value="setup" className="flex-none">
            <Settings2Icon />
            Setup
          </TabsTrigger>
          <TabsTrigger value="received" className="flex-none">
            <ListIcon />
            Received
            {count !== undefined && <StatusBadge tone="neutral">{fmtInt(count)}</StatusBadge>}
          </TabsTrigger>
        </TabsList>
        <TabsContent value="setup">
          {!view && !error && <SetupSkeleton />}
          {!view && <ErrorState error={error} what="Could not read the alert address" onRetry={onRetry} />}
          {view && (
            <div className={stale ? 'opacity-60' : undefined}>
              <SetupTab
                view={view}
                strategies={strategies}
                strategiesError={strategiesError}
                onRetryStrategies={onRetryStrategies}
                today={today}
                stale={!!stale}
                actions={actions}
              />
            </div>
          )}
        </TabsContent>
        <TabsContent value="received">
          <ReceivedCard {...received} />
        </TabsContent>
      </Tabs>
    </div>
  )
}

/** A decision number: its whole chain on Logs and alerts (brief ALG-8c C4). */
const openChain = (decisionId: number) => workspace.openLink(chainHref(decisionId))

export function TradingViewPage() {
  const qc = useQueryClient()
  const viewQ = useAlertAddressView()
  const strategiesQ = useStrategies()
  const health = useHealth()
  const today = useToday()
  const [density] = useDensity('normal')
  const navigate = useNavigate()
  const link = useLocation({ select: (l) => l.search as Record<string, unknown> })
  const [tab, setTab] = useState<Tab>('setup')
  const [filter, setFilter] = useState<ResultFilter>('all')
  const [typed, setTyped] = useState('')
  const search = useDebounced(typed.trim(), SEARCH_PAUSE_MS)
  const receivedQ = useReceived(filter, search)
  const [selected, setSelected] = useState<ReceivedRow | null>(null)
  const detailQ = useReceivedDetail(selected?.receipt_id ?? null)
  const [editingSenders, setEditingSenders] = useState(false)
  const view = viewQ.data

  // the renewal alert's "Renew now" links here with ?renew=1: show Setup (while rendering, React's "adjusting state when
  // a prop changes"), renew once and clear the URL; the ref keeps a second run of the effect from renewing twice
  const renewLink = link.renew !== undefined ? JSON.stringify(link) : null
  const [takenLink, setTakenLink] = useState<string | null>(null)
  if (renewLink !== takenLink) {
    setTakenLink(renewLink)
    if (renewLink) setTab('setup')
  }
  const renewedFor = useRef<string | null>(null)
  useEffect(() => {
    if (!renewLink) {
      renewedFor.current = null
      return
    }
    if (renewedFor.current === renewLink) return
    renewedFor.current = renewLink
    engine.renewCertificate().catch((error: unknown) => failed('Could not renew the certificate', error))
    void navigate({ to: PAGE_PATH, search: {}, replace: true })
  }, [renewLink, navigate])

  const actions: SetupActions = {
    copy: (text, what) => (copyText(text) ? toast.push({ tone: 'info', title: `${what} copied`, body: text }) : failed(`Could not copy the ${what.toLowerCase()}`, 'The clipboard did not take it.')),
    save: async (domain, port) => {
      await engine.saveAlertAddress(domain, port)
      reloadAlertAddress(qc)
      toast.push({ tone: 'info', title: 'Alert address saved', body: `${domain}, port ${port} on this PC.` })
    },
    checkAgain: async () => {
      await engine.checkAlertAddress()
      reloadAlertAddress(qc)
    },
    getCertificate: async (agreed) => {
      await engine.getCertificate(agreed)
    },
    renew: async () => {
      await engine.renewCertificate()
    },
    cancel: async () => {
      await engine.cancelCertificate()
    },
    openTerms: () => void engine.openSubscriberAgreement().catch((error: unknown) => failed('Could not open the Subscriber Agreement', error)),
    editSenders: () => setEditingSenders(true),
    copySecret: (s) => {
      engine
        .copySecretCode(s.strategy_id)
        .then(() => toast.push({ tone: 'info', title: 'Secret code copied', body: `Paste it into the ${s.name} script’s Secret code setting in TradingView.` }))
        .catch((error: unknown) => failed(`Could not copy ${s.name}’s secret code`, error))
    },
    openStrategies: () => workspace.open('/strategies'),
  }

  const dbDown = health?.database.state === 'down'
  const stale: Stale | null = !view
    ? null
    : dbDown
      ? { reason: 'the database is not reachable.', since: health.database.since }
      : viewQ.isRefetchError
        ? { reason: viewQ.error instanceof Error ? viewQ.error.message : 'the last read failed.', since: viewQ.dataUpdatedAt }
        : null
  const retry = () => {
    void viewQ.refetch()
    void receivedQ.refetch()
  }

  const received: ReceivedCardProps = {
    pages: receivedQ.data?.pages,
    error: receivedQ.data ? null : receivedQ.error,
    onRetry: () => void receivedQ.refetch(),
    moreError: receivedQ.isFetchNextPageError ? receivedQ.error : null,
    filter,
    onFilter: setFilter,
    search: typed,
    onSearch: setTyped,
    loadingMore: receivedQ.isFetchingNextPage,
    onMore: () => void receivedQ.fetchNextPage(),
    selected: selected?.receipt_id ?? null,
    onDetails: setSelected,
    onChain: openChain,
    staleSince: dbDown ? health.database.since : null,
    density,
  }

  return (
    <>
      <TradingViewScreen
        tab={tab}
        onTab={setTab}
        view={view}
        error={viewQ.error}
        stale={stale}
        onRetry={retry}
        strategies={strategiesQ.data}
        strategiesError={strategiesQ.error}
        onRetryStrategies={() => void strategiesQ.refetch()}
        today={today}
        actions={actions}
        received={received}
      />
      <DetailSheet row={selected} detail={detailQ.data} error={detailQ.error} onRetry={() => void detailQ.refetch()} today={today} onClose={() => setSelected(null)} onChain={openChain} />
      {view && editingSenders && (
        <SendersDialog
          senders={view.senders.map((s) => s.address)}
          tradingview={view.tradingview_senders}
          max={view.max_senders}
          onSave={async (senders) => {
            await engine.saveSenders(senders)
            setEditingSenders(false)
            reloadAlertAddress(qc)
            toast.push({ tone: 'info', title: 'Allowed senders saved', body: `${senders.length === 1 ? '1 address' : `${senders.length} addresses`}; the old and new lists are in the audit log.` })
          }}
          onCancel={() => setEditingSenders(false)}
        />
      )}
    </>
  )
}
