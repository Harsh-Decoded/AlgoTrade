// The Instruments page in the states of its approved preview (brief ALG-5 test plan): NIFTY picked, search, pick
// refused, not tradable, lot size change and no list yet, plus the pure helpers behind them. Drawn from plain values
// with React's own server renderer, so no browser is needed.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import type { InstrumentDetails, InstrumentsView } from '@/lib/engine/types'
import { expiry, instrumentRow, instrumentsView, niftyDetails, pick } from '@/test/rows'
import { nextDayNote, orderedChanges, todayWords } from './CalendarCard'
import { expiryBadges, firstExpiries } from './DetailsCard'
import { changeKey, InstrumentsPageView, lotChangeBanners, noListWords, selectedOrDefault, type InstrumentsViewProps } from './InstrumentsPage'
import { filterRows, type Selected } from './ListCard'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }

const NIFTY: Selected = { exchange: 'NSE', name: 'NIFTY' }

const lotChange = (view: InstrumentsView): InstrumentsView => ({
  ...view,
  changes: {
    previous_day: '2026-12-11',
    rows: [
      ...view.changes.rows,
      { exchange: 'NSE', name: 'NIFTY', change: 'lot_size', from_expiry: '2027-02-23', before: '65', after: '75', expiries: [], picked: true },
    ],
  },
})

function draw(over: Partial<InstrumentsViewProps> = {}) {
  const props: InstrumentsViewProps = {
    view: instrumentsView(),
    error: null,
    onRetry: () => undefined,
    selected: NIFTY,
    onSelect: () => undefined,
    details: niftyDetails(),
    detailsError: null,
    onRetryDetails: () => undefined,
    onPick: async () => undefined,
    onUnpick: async () => undefined,
    pickRefused: null,
    dismissed: [],
    onDismiss: () => undefined,
    onOpenMarketData: () => undefined,
    ...over,
  }
  const html = renderToStaticMarkup(<InstrumentsPageView {...props} />)
  const text = html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)
  return { html, text }
}

describe('Instruments page', () => {
  it('NIFTY picked: the header with the subscriptions, the list with picked ones first, and NIFTY’s details', () => {
    const { text } = draw()
    expect(text).toContain('From today’s instrument list, downloaded 08:30:07 IST. Pick the instruments to trade.')
    expect(text).toContain('Subscriptions 308 in use, up to 442 of 1,000')
    expect(text).toContain('NIFTY NSE Index 24,238.65 65 1,801 50 Tue 15 Dec Ready')
    expect(text).toContain('RELIANCE NSE Stock 1,412.30 500 20,001 10 Tue 29 Dec Not picked')
    expect(text).toContain('4 instruments with options (NSE 3, BSE 1). Picked ones come first.')
    expect(text).toContain('Picked 11 Dec 2026, 16:02 IST · streaming 173 subscriptions today (2 expiries; 87 on a normal day)')
    expect(text).toContain('Freeze quantity 1,801 largest order 27 lots (1,755 units)')
    expect(text).toContain('Tue 15 Dec 2026 Weekly 65 1,801 Expiring tomorrow')
    expect(text).toContain('Tue 22 Dec 2026 Weekly 65 1,801 New trades today')
    expect(text).toContain('Unpick')
  })

  it('a pick whose strikes are still subscribing: Waiting in the list and the details, with how far they are on hover', () => {
    const readiness = { state: 'subscribing' as const, reason: 'strikes subscribing (1 of 2 requests sent)' }
    const view = instrumentsView()
    const rows = view.rows.map((r) => (r.name === 'NIFTY' ? { ...r, status: { state: 'picked' as const, readiness } } : r))
    const { html } = draw({ view: { ...view, rows }, details: niftyDetails({ pick: pick('NSE', 'NIFTY', { readiness, streaming: 99 }) }) })
    expect(html.match(/title="strikes subscribing \(1 of 2 requests sent\)"[^>]*>(?:<[^>]*>)*Waiting/g)).toHaveLength(2)
    const first = draw({ details: niftyDetails({ pick: pick('NSE', 'NIFTY', { readiness, streaming: 1 }) }) })
    expect(first.text).toContain('streaming 1 subscription today (2 expiries; 87 on a normal day)')
  })

  it('shows the next six expiries and the first with another lot size, with Show all', () => {
    const { text } = draw()
    expect(text).toContain('Tue 23 Feb 2027 Monthly 75 1,801 Lot size 75')
    expect(text).toContain('Showing 7 of 8: the next 6 and the first with another lot size. Show all')
  })

  it('an instrument to pick: what picking it costs at its busiest, and Pick to trade', () => {
    const details: InstrumentDetails = niftyDetails({
      name: 'BANKNIFTY',
      pick: null,
      picking: { need: { today: 95, normal: 95, normal_strikes: 47, busiest: 189 }, free: 558, limit: 1000, fits: true },
    })
    const { text } = draw({ selected: { exchange: 'NSE', name: 'BANKNIFTY' }, details })
    expect(text).toContain('Not picked · picking it streams 95 subscriptions (47 strikes × 2, plus spot), up to 189 on the day before its expiry; 558 free at the busiest')
    expect(text).toContain('Pick to trade')
  })

  it('pick refused: the engine’s words in the details card, nothing picked', () => {
    const details = niftyDetails({ name: 'BANKNIFTY', pick: null, picking: { need: { today: 95, normal: 95, normal_strikes: 47, busiest: 189 }, free: 58, limit: 500, fits: false } })
    const refusal = 'BANKNIFTY needs up to 189 subscriptions. With NIFTY and SENSEX at their busiest, 58 of your 500 are free.'
    const { text } = draw({ selected: { exchange: 'NSE', name: 'BANKNIFTY' }, details, pickRefused: refusal })
    expect(text).toContain(`Not picked. ${refusal}`)
  })

  it('not tradable: the reason, and that nothing new opens on it', () => {
    const details = niftyDetails({
      name: 'MIDCPNIFTY',
      problems: ['Expiry Fri 25 Dec 2026 falls on a holiday in the trading calendar (Christmas).'],
      expiries: [expiry('2026-12-25', { kind: 'monthly', closed: 'holiday', holiday_name: 'Christmas' })],
    })
    const { text } = draw({ selected: { exchange: 'NSE', name: 'MIDCPNIFTY' }, details })
    expect(text).toContain('Not tradable today')
    expect(text).toContain('Expiry Fri 25 Dec 2026 falls on a holiday in the trading calendar (Christmas). Nothing new opens on MIDCPNIFTY today.')
    expect(text).toContain('Fri 25 Dec 2026 Monthly 65 1,801 Holiday in calendar')
    expect(text).toContain('only its spot streams until it is tradable again')
  })

  it('lot size change of a picked instrument: a banner until dismissed, and the row in the changes', () => {
    const view = lotChange(instrumentsView())
    const { text } = draw({ view })
    expect(text).toContain('NIFTY lot size changes from 65 to 75 from the Tue 23 Feb 2027 expiry (today’s list).')
    expect(text).toContain('Runs keep their lots; a position rolled into that expiry trades 75 units a lot. Dismiss')
    expect(text).toContain('NIFTY Lot size from the 23 Feb 2027 expiry 65 75')
    expect(text).toContain('2 changes; picked instruments first.')
    const dismissed = [changeKey('2026-12-14', view.changes.rows[1]!)]
    expect(draw({ view, dismissed }).text).not.toContain('lot size changes from 65 to 75')
  })

  it('the calendar: today, the next trading day with the expiry note, the next holiday, Q-11 and a missing year', () => {
    const { text } = draw()
    expect(text).toContain('Today Mon 14 Dec 2026, trading day')
    expect(text).toContain('Next trading day Tue 15 Dec 2026 (NIFTY expiry: today is the trading day before it)')
    expect(text).toContain('Next holiday Fri 25 Dec 2026, Christmas')
    expect(text).toContain('Special sessions treated as closed (your answer to Q-11)')
    expect(text).toContain('2026 file 4 holidays · 2 exchange notices, approved 14 Dec 2026 (decision 0027)')
    expect(text).toContain('The 2027 holiday list is not in the calendar yet. Its file must be added before 1 Jan 2027')
    expect(text).toContain('Fri 25 Dec Christmas (the last 2026 holiday)')
    expect(text).toContain('Show all 4')
  })

  it('the changes since the last list', () => {
    expect(draw().text).toContain('Changes since the last list Fri 11 Dec 2026 to today’s list (08:30:07 IST). Instrument What changed Before Now FINNIFTY Freeze quantity 1,801 1,561')
  })

  it('no list yet: why, when one comes, Open Market Data, and the calendar still there', () => {
    const view = instrumentsView({ list: null, last_list_day: '2026-12-11', rows: [], changes: { previous_day: null, rows: [] } })
    const { text } = draw({ view, details: undefined })
    expect(text).toContain('Pick the instruments to trade from today’s instrument list.')
    expect(text).toContain('Today’s instrument list is not here yet')
    expect(text).toContain('tried again every 2 minutes. The last list, from Fri 11 Dec 2026, is not used for trading today.')
    expect(text).toContain('Open Market Data')
    expect(text).toContain('Trading calendar')
    expect(text).not.toContain('Subscriptions')
  })

  it('shows skeletons while loading, and the failure with its retry', () => {
    expect(draw({ view: undefined }).html).toContain('aria-busy="true"')
    expect(draw({ view: undefined, error: new Error('engine stopped') }).text).toContain('Could not read the instrument list engine stopped Retry')
  })
})

describe('Instruments helpers', () => {
  const rows = instrumentsView().rows

  it('filters by search, picked or all, and exchange, keeping the engine’s order', () => {
    expect(filterRows(rows, 'bank', 'all', 'both').map((r) => r.name)).toEqual(['BANKNIFTY'])
    expect(filterRows(rows, '', 'picked', 'both').map((r) => r.name)).toEqual(['NIFTY', 'SENSEX'])
    expect(filterRows(rows, '', 'all', 'BSE').map((r) => r.name)).toEqual(['SENSEX'])
    // the search finds the words anywhere in the name, ignoring case and spaces around them
    expect(filterRows(rows, '  nif ', 'all', 'NSE').map((r) => r.name)).toEqual(['NIFTY', 'BANKNIFTY'])
  })

  it('selects the chosen instrument while it is listed, else the first picked, else the first', () => {
    const view = instrumentsView()
    expect(selectedOrDefault(view, { exchange: 'NSE', name: 'RELIANCE' })).toEqual({ exchange: 'NSE', name: 'RELIANCE' })
    expect(selectedOrDefault(view, { exchange: 'NSE', name: 'GONE' })).toEqual(NIFTY)
    expect(selectedOrDefault(instrumentsView({ rows: [instrumentRow('TCS')] }), null)).toEqual({ exchange: 'NSE', name: 'TCS' })
    expect(selectedOrDefault(instrumentsView({ rows: [] }), null)).toBeNull()
  })

  it('says what an expiry means today', () => {
    expect(expiryBadges(expiry('2026-12-15', { role: 'expiring_next_trading_day' }), '2026-12-14')).toEqual([{ tone: 'warning', word: 'Expiring tomorrow' }])
    // Friday before a Monday expiry: the next trading day, not tomorrow
    expect(expiryBadges(expiry('2026-12-21', { role: 'expiring_next_trading_day' }), '2026-12-18')).toEqual([{ tone: 'warning', word: 'Expiring next trading day' }])
    expect(expiryBadges(expiry('2026-12-25', { closed: 'holiday' }), '2026-12-14')).toEqual([{ tone: 'destructive', word: 'Holiday in calendar' }])
    expect(expiryBadges(expiry('2027-02-23', { lot_size: 75, lot_size_differs: true }), '2026-12-14')).toEqual([{ tone: 'warning', word: 'Lot size 75' }])
  })

  it('keeps the first expiry with another lot size among the first ones shown', () => {
    const list = niftyDetails().expiries
    expect(firstExpiries(list).map((e) => e.expiry)).toEqual(['2026-12-15', '2026-12-22', '2026-12-29', '2027-01-05', '2027-01-12', '2027-01-19', '2027-02-23'])
    expect(firstExpiries(list.slice(0, 3))).toHaveLength(3)
  })

  it('banners only for picked instruments’ lot size changes that are not dismissed', () => {
    const view = lotChange(instrumentsView())
    expect(lotChangeBanners(view, []).map((r) => r.name)).toEqual(['NIFTY'])
    expect(lotChangeBanners(view, [changeKey('2026-12-14', view.changes.rows[1]!)])).toEqual([])
    expect(lotChangeBanners(instrumentsView({ list: null }), [])).toEqual([])
  })

  it('puts picked instruments’ changes first', () => {
    const view = lotChange(instrumentsView())
    expect(orderedChanges(view.changes.rows).map((r) => r.name)).toEqual(['NIFTY', 'FINNIFTY'])
  })

  it('words the calendar’s days', () => {
    const c = instrumentsView().calendar
    expect(todayWords({ ...c, today: '2026-12-25', today_kind: 'holiday', today_holiday: 'Christmas' })).toBe('Fri 25 Dec 2026, holiday (Christmas)')
    expect(todayWords({ ...c, today: '2026-12-19', today_kind: 'weekend' })).toBe('Sat 19 Dec 2026, weekend')
    expect(nextDayNote({ ...c, expiring_next_trading_day: [] })).toBeNull()
    expect(nextDayNote({ ...c, expiring_next_trading_day: ['NIFTY', 'SENSEX'] })).toBe('(NIFTY and SENSEX expiries: today is the trading day before them)')
  })

  it('says why there is no list on a closed day', () => {
    const view = instrumentsView({ list: null })
    const weekend = { ...view, calendar: { ...view.calendar, today: '2026-12-19', today_kind: 'weekend' as const, next_trading_day: '2026-12-21' } }
    expect(noListWords(weekend)).toBe('Today is not a trading day, so no list is downloaded. The next one comes at 08:30 IST on Mon 21 Dec 2026, once Market Data is connected.')
  })
})
