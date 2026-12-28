// Logs and alerts in the states of the approved previews (brief ALG-8c B1 to E1; docs/design/screens/logs-and-alerts):
// the alerts as they were raised; no alerts yet; the chain of D-5092 (the reverse at the open on the kept message) and
// of D-5196 (margin short, the run paused); every decision shown; the App log, its warnings and a search; the audit
// log today and over all days; loading, could not read and the database lost. Drawn from plain values with React's own
// server renderer. Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import { alertsPage, auditPage, decisionsPage, logPage, marginShortChain, reverseChain } from '@/test/logs'
import { RUN_NAMES } from '@/test/records'
import { LogsScreen, logsLink, pickerDays, type LogsScreenProps } from './LogsPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const TODAY = '2026-12-15'
const DAYS = [TODAY, '2026-12-14']

const BASE: LogsScreenProps = {
  tab: 'alerts',
  unseen: 1,
  urgent: true,
  dbDown: false,
  dbSince: null,
  alerts: { page: alertsPage(), filter: 'all', today: TODAY, error: null, onFilter: nothing, onPage: nothing, onLink: nothing, onRetry: nothing },
  events: {
    page: decisionsPage(),
    listError: null,
    chain: reverseChain(),
    chainError: null,
    picked: 5092,
    day: TODAY,
    days: DAYS,
    today: TODAY,
    runs: RUN_NAMES,
    runId: null,
    showAll: false,
    onDay: nothing,
    onRun: nothing,
    onShowAll: nothing,
    onPick: nothing,
    onPage: nothing,
    onLink: nothing,
    onOrders: nothing,
    onRetry: nothing,
    onRetryChain: nothing,
  },
  app: {
    page: logPage(),
    error: null,
    day: TODAY,
    today: TODAY,
    level: 'info_and_up',
    search: '',
    pageIndex: 0,
    runs: RUN_NAMES,
    onDay: nothing,
    onLevel: nothing,
    onSearch: nothing,
    onNewer: nothing,
    onOlder: nothing,
    onChain: nothing,
    onRetry: nothing,
  },
  audit: {
    page: auditPage(),
    error: null,
    day: TODAY,
    days: DAYS,
    today: TODAY,
    who: null,
    kind: null,
    onDay: nothing,
    onWho: nothing,
    onKind: nothing,
    onPage: nothing,
    onChain: nothing,
    onRetry: nothing,
  },
  onTab: nothing,
}

function draw(over: Partial<LogsScreenProps> = {}) {
  const html = renderToStaticMarkup(<LogsScreen {...BASE} {...over} />)
  return { html, text: textOf(html) }
}

const events = (over: Partial<LogsScreenProps['events']>): Partial<LogsScreenProps> => ({ tab: 'events', events: { ...BASE.events, ...over } })
const app = (over: Partial<LogsScreenProps['app']>): Partial<LogsScreenProps> => ({ tab: 'app', app: { ...BASE.app, ...over } })
const audit = (over: Partial<LogsScreenProps['audit']>): Partial<LogsScreenProps> => ({ tab: 'audit', audit: { ...BASE.audit, ...over } })

describe('Logs and alerts: Alerts', () => {
  it('every alert as it was raised, newest first, by day, with the new ones counted on the tab (rules B1 to B3)', () => {
    const { text, html } = draw()
    expect(text).toContain('Logs and alerts Alerts, the whole chain of every decision, the app log and the audit log, for the whole app. Times IST. PAPER')
    expect(text).toContain('Alerts 1 new Event log App log Audit log')
    expect(html).toMatch(/text-destructive">1 new</)
    expect(text).toContain('All 3 Urgent 1 Warnings 2 Kept as they were raised; pop-ups and desktop notifications are unchanged')
    expect(text).toContain(
      'Today · Tue 15 Dec 10:45:02 Urgent BANKNIFTY EMA Band #1 paused: margin short Enter Long needs ₹71,40,600.00; the paper ledger has ₹62,95,166.75. Add paper money or lower the lots, then Resume. Open the run',
    )
    expect(text).toContain('09:01:00 Warning Signals late: ADC TF on NIFTY No message for 1 min 30 s; the run squares off after 5 min without one. Open the run')
    expect(text).toContain('Mon 14 Dec 08:25:00 Warning The 2027 holiday file is missing')
    expect(text).toContain('3 of 3')
  })

  it('new warnings only: the count on the tab in amber, not red (rule B2)', () => {
    const { html } = draw({ urgent: false, unseen: 2 })
    expect(html).toMatch(/text-warning">2 new</)
  })

  it('no alerts yet: says what raises one', () => {
    const { text } = draw({ unseen: 0, urgent: false, alerts: { ...BASE.alerts, page: alertsPage({ rows: [], counts: { all: 0, urgent: 0, warnings: 0 }, total: 0 }) } })
    expect(text).toContain('Alerts Event log App log Audit log No alerts yet')
    expect(text).toContain('Alerts show here as the app raises them: a run paused or stopped, signals late, Market Data down, a login needed.')
    expect(text).not.toContain('new')
  })

  it('loading, then could not read with Retry', () => {
    expect(draw({ alerts: { ...BASE.alerts, page: undefined } }).html).toContain('aria-busy="true"')
    const { text } = draw({ alerts: { ...BASE.alerts, page: undefined, error: new Error('the database answered late') } })
    expect(text).toContain('Could not read the alerts')
    expect(text).toContain('Retry')
  })

  it('the database lost: the banner, the rows dimmed, the App log not', () => {
    const { text, html } = draw({ dbDown: true, dbSince: '2026-12-15T05:40:12Z' })
    expect(text).toContain('The database is not reachable: not updating since 11:10:12')
    expect(text).toContain('The rows stay, dimmed. Alerts raised meanwhile still pop up and go to the desktop, and are written to the app log. The App log and the Live log keep working.')
    expect(html).toContain('opacity-60')
    expect(draw({ ...app({}), dbDown: true, dbSince: '2026-12-15T05:40:12Z' }).html).not.toContain('opacity-60')
  })
})

describe('Logs and alerts: Event log', () => {
  it('the day’s decisions, messages with nothing to do hidden and counted (rule C1)', () => {
    const { text } = draw(events({}))
    expect(text).toContain('Today · Tue 15 Dec')
    expect(text).toContain('All runs NIFTY ADC TF #1 NIFTY EMA Band #1 BANKNIFTY EMA Band #1 SENSEX ADC TF #1 (stopped)')
    expect(text).toContain('Show the 154 messages with nothing to do The day’s decisions, newest first')
    expect(text).toContain('D-5196 Not placed: margin short 10:45:01.877 Message · BANKNIFTY EMA Band #1 Enter Long')
    expect(text).toContain('D-5092 Traded 09:15:00.006 Market open · NIFTY EMA Band #1 Reverse to Short, on the kept message D-5090')
    expect(text).toContain('154 messages with nothing to do are hidden. The switch above shows them.')
  })

  it('the chain of D-5092: the message kept from Monday, decided at the open, the strike table, the margin, every order and fill (rule C2)', () => {
    const { text } = draw(events({}))
    expect(text).toContain('D-5092 Traded Market open · NIFTY EMA Band #1 · Reverse to Short, on the kept message D-5090 · 8 orders, all filled · trace 5c1e93fa… Orders of D-5092 Open the run')
    expect(text).toContain(
      'Mon 15:30:02.104 Message received, kept for the open EMA Band · NIFTY · Short · 15:25 candle · accepted in 2 ms (secret code, strategy, candle finished, not a repeat) · not traded when it came: kept for the 09:15 open · its own chain D-5090',
    )
    expect(text).toContain('09:15:00.006 Decided at the open NIFTY EMA Band #1 held Long; the kept message asks Short: Reverse to Short (the side differs)')
    expect(text).toContain('09:15:03.771 Order plan: strike 24300 in 22 Dec Waited 3.77 s for fresh prices.')
    expect(text).toContain('24300 · chosen 196.10 194.45 1.65 09:15:03.771')
    expect(text).toContain('1 more strike, each further from the chosen one. All 8 strikes')
    expect(text).toContain('Margin checked: enough ₹52,03,520.00 needed · ₹62,14,955.20 available + ₹51,98,920.00 the legs it closes free')
    expect(text).toContain('09:15:04.118 Reverse to Short: close the Long: 4 orders, all filled')
    expect(text).toContain('09:15:04.118 latency 4.11 s NIFTY 15 Dec 24150 PE Buy 27 child 1 of 2 09:15:04.119 3.10 ask at 09:15:04.096')
    expect(text).toContain('09:15:04.259 latency 4.11 s NIFTY 22 Dec 24300 CE Sell 27 child 1 of 2 09:15:05.213 waited 0.95 s 196.05 bid at 09:15:05.211')
    expect(text).toContain('09:15:05.217 Reversing to Short → Short both legs filled')
    expect(text).toContain('Audit No audit entry carries D-5092 the message’s entries (alert received, decision recorded) are under D-5090')
  })

  it('a chain sent without a margin figure: the step says so in amber, with the broker’s words (rule y2)', () => {
    const chain = reverseChain()
    const detail = 'the broker refused the margin check: Request Failed (e-calculatemargin-0003)'
    const steps = chain.steps.map((s) => (s.kind === 'plan' ? { ...s, margin_required: null, margin_freed: null, margin_detail: detail } : s))
    const { text, html } = draw(events({ chain: { ...chain, steps } }))
    expect(text).toContain('Margin not known: sent without it The broker refused the margin check: Request Failed (e-calculatemargin-0003).')
    expect(html).toContain('text-warning">Margin not known: sent without it<')
    expect(text).not.toContain('Margin checked')
  })

  it('the chain of D-5196: margin short, nothing sent, the run paused with an alert, and its audit entries (rule C2)', () => {
    const { text } = draw(events({ chain: marginShortChain(), picked: 5196 }))
    expect(text).toContain('D-5196 Not placed: margin short Message · BANKNIFTY EMA Band #1 · Enter Long · trace a90b14c7… Open the run')
    expect(text).not.toContain('Orders of D-5196')
    expect(text).toContain('10:45:01.877 Decided BANKNIFTY EMA Band #1 held nothing; the message asks Long: Enter Long (the side differs) · 3 ms after the message')
    expect(text).toContain('Order plan: strike 54700 in 29 Dec Prices were fresh. Expiry 29 Dec: the nearest expiry.')
    expect(text).toContain('10:45:02.311 Margin short: nothing sent ₹71,40,600.00 needed · ₹62,95,166.75 available · ₹8,45,433.25 missing')
    expect(text).toContain('10:45:02.311 Following → Paused (margin short) · alert sent')
    expect(text).toContain('Audit: 2 entries 10:45:01.874 TradingView · Alert received: EMA Band · BANKNIFTY · Long · 10:45:01.878 AlgoTrade · Decision recorded')
  })

  it('every decision shown: the count of the day instead of the hidden note', () => {
    const { text } = draw(events({ showAll: true }))
    expect(text).toContain('Showing every decision of the day: 2 in all, newest first, 100 a page.')
    expect(text).not.toContain('are hidden')
  })

  it('loading, a day with no decisions, and a chain that could not be read', () => {
    const loading = draw(events({ page: undefined, chain: undefined }))
    expect(loading.html).toContain('aria-busy="true"')
    expect(loading.text).toContain('Show the messages with nothing to do')
    const empty = draw(events({ page: decisionsPage({ rows: [], total: 0, nothing_to_do: 0 }), chain: undefined, picked: null }))
    expect(empty.text).toContain('No decisions on this day. Decisions show here as messages arrive and timers come due.')
    expect(empty.text).toContain('Pick a decision on the left, or go to its number.')
    const failed = draw(events({ chain: undefined, chainError: new Error('the database answered late') }))
    expect(failed.text).toContain('Could not show D-5092')
    expect(failed.text).toContain('Retry')
  })
})

describe('Logs and alerts: App log', () => {
  it('the day’s file, newest first, each line with its level, event name and ids (rule D1)', () => {
    const { text } = draw(app({}))
    expect(text).toContain('Warnings and errors Info and up Everything app.2026-12-15.log · 2.0 MB · newest first')
    expect(text).toContain('11:24:01.205 Info Decision recorded decision.recorded · D-5252 · action no_action · reason same_side')
    expect(text).toContain('11:24:01.205 Info Run decided on the message run.decided · D-5252 · NIFTY ADC TF #1 · action no_action')
    expect(text).toContain('11:24:01.205 Warning Signals late signals.late · strategy ADC TF')
    expect(text).toContain('1–3 lines · Older')
  })

  it('warnings and errors with a search: the lines found and the way to older ones', () => {
    const { text } = draw(app({ level: 'warnings_and_errors', search: 'signals', page: logPage({ lines: [logPage().lines[2]!] }) }))
    expect(text).toContain('11:24:01.205 Warning Signals late signals.late · strategy ADC TF')
    expect(text).not.toContain('Decision recorded')
    expect(text).toContain('1 line with signals · Older')
  })

  it('no lines, and no file for the day', () => {
    expect(draw(app({ page: logPage({ lines: [], older: null }) })).text).toContain('No lines at this level.')
    expect(draw(app({ page: logPage({ lines: [], older: null }), search: '5092' })).text).toContain('No line with 5092.')
    expect(draw(app({ page: logPage({ file: null, lines: [], older: null }) })).text).toContain('No log file for this day: the app was not running.')
  })
})

describe('Logs and alerts: Audit log', () => {
  it('today’s entries: who, what with its event name, mode, decision and details, kept as written (rule E1)', () => {
    const { text } = draw(audit({}))
    expect(text).toContain('All days All 309 You 1 AlgoTrade 155 TradingView 153 All kinds')
    expect(text).toContain('Kept as written: entries are never changed or deleted Time Who What Mode Decision Details')
    expect(text).toContain('11:24:01.205 AlgoTrade Decision recorded decision.recorded PAPER D-5252 action: no_action · reason: same_side')
    expect(text).toContain('11:24:01.201 TradingView Alert received: ADC TF · NIFTY · Long alert.received PAPER D-5252')
    expect(text).toContain('08:50:00.000 You Alert address set: alerts.yourdomain.example receiver.address_changed PAPER none address: none → alerts.yourdomain.example:443')
    expect(text).toContain('1–100 of 309')
  })

  it('your entries over all days: each time with its date', () => {
    const { text } = draw(audit({ day: null, who: 'operator', page: auditPage({ day: null, rows: auditPage().rows.slice(2), total: 2 }) }))
    expect(text).toContain('15 Dec 08:52:14.310 You Logged in to the broker: client DEMO412; session for today broker.logged_in PAPER none')
    expect(text).toContain('15 Dec 08:50:00.000 You Alert address set')
    expect(text).toContain('2 of 2')
  })
})

describe('links to the page', () => {
  it('a decision number opens its chain; a tab opens that tab; anything else nothing (rule C4)', () => {
    expect(logsLink({ decision: 5092 })).toEqual({ tab: 'events', decisionId: 5092 })
    expect(logsLink({ decision: '5092' })).toEqual({ tab: 'events', decisionId: 5092 })
    expect(logsLink({ tab: 'app' })).toEqual({ tab: 'app', decisionId: null })
    expect(logsLink({ tab: 'alerts', decision: 'D-5092' })).toEqual({ tab: 'alerts', decisionId: null })
    expect(logsLink({ decision: -3 })).toBeNull()
    expect(logsLink({ tab: 'settings' })).toBeNull()
    expect(logsLink({})).toBeNull()
  })

  it('the day pickers: weekdays from the first record to today, newest first, and a day shown from a link', () => {
    expect(pickerDays('2026-12-10T04:00:00Z', TODAY, null)).toEqual(['2026-12-15', '2026-12-14', '2026-12-11', '2026-12-10'])
    expect(pickerDays(null, TODAY, null)).toEqual([TODAY])
    expect(pickerDays('2026-12-14T04:00:00Z', TODAY, '2026-12-01')).toEqual(['2026-12-15', '2026-12-14', '2026-12-01'])
  })
})
