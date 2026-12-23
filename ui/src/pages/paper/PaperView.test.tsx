// Paper trading in the states of the approved preview (brief ALG-8 E7-E9; docs/design/screens/paper-trading): the
// ledger with its runs and simulated fills, no paper money yet, no client account, opening, could not read and the
// database lost. Drawn from plain values with React's own server renderer (Set paper money and Start a new paper
// period are seen in the screenshots). Sample values only.
import { renderToStaticMarkup } from 'react-dom/server'
import { describe, expect, it } from 'vitest'
import type { FillRow, FillsPage } from '@/lib/engine/types'
import { TODAY, ledgerCard, liveCard, published, runCard } from '@/test/runs'
import { PaperScreen, type PaperScreenProps } from './PaperPage'

const ENTITY: Record<string, string> = { lt: '<', gt: '>', amp: '&', quot: '"', '#x27': "'" }
const textOf = (html: string) =>
  html
    .replace(/<[^>]+>/g, ' ')
    .replace(/\s+/g, ' ')
    .replace(/&(lt|gt|amp|quot|#x27);/g, (_, name: string) => ENTITY[name]!)

const nothing = () => undefined
const ACCOUNT = ledgerCard().account_id

/** NIFTY ADC TF #1's entry on Fri 11 Dec: the PE sold at the best bid, the CE bought at the best ask. */
const fill = (over: Partial<FillRow> = {}): FillRow => ({
  at: '2026-12-11T05:01:02.118Z',
  run_id: runCard().run_id,
  run_label: 'NIFTY ADC TF #1',
  contract: 'NIFTY 15 Dec 24250 CE',
  side: 'bought',
  units: 5005,
  lots: 77,
  order_lots: [27, 27, 23],
  price: '131.10',
  from: 'ask',
  decision_id: 4127,
  ...over,
})

const fills = (rows: FillRow[] = [fill(), fill({ at: '2026-12-11T05:01:01.904Z', contract: 'NIFTY 15 Dec 24250 PE', side: 'sold', price: '125.85', from: 'bid' })], more = false): FillsPage => ({
  account_id: ACCOUNT,
  period: 1,
  rows,
  more,
})

function draw(over: Partial<PaperScreenProps> = {}) {
  const html = renderToStaticMarkup(
    <PaperScreen
      published={published()}
      error={null}
      accountId={ACCOUNT}
      fills={fills()}
      fillsError={null}
      dbDown={false}
      today={TODAY}
      onRetry={nothing}
      onRetryFills={nothing}
      onSetMoney={nothing}
      onNewPeriod={nothing}
      onAccounts={nothing}
      onTrades={nothing}
      {...over}
    />,
  )
  return { html, text: textOf(html) }
}

describe('Paper trading', () => {
  it('the ledger: paper money, booked and open P&L, balance, margin blocked and available, before charges', () => {
    const { text } = draw()
    expect(text).toContain('Paper ledger · CLIENT-04')
    expect(text).toContain('Paper money ₹2,00,00,000.00 set Mon 7 Dec, 09:41 IST')
    expect(text).toContain('Booked P&L −₹1,42,699.75')
    expect(text).toContain('Open P&L +₹1,79,741.25')
    expect(text).toContain('Balance ₹2,00,37,041.50 money + booked + open')
    expect(text).toContain('Margin blocked ₹1,38,62,170.00 1 open position')
    expect(text).toContain('Available ₹61,74,871.50 balance − blocked')
    expect(text).toContain('it does not follow the market while held')
    expect(text).toContain('Start a new paper period…')
    expect(text).toContain('Nothing here goes to the broker.')
  })

  it('the account’s paper runs, with what each holds and a total', () => {
    const flat = runCard({ run_id: 'r2', label: 'NIFTY EMA Band #1', strategy_name: 'EMA Band', state: 'flat', state_words: 'Flat', positions: [], margin_blocked: '0.00', money: { ...runCard().money, since_start: '-67873.00' } })
    const other = runCard({ run_id: 'r3', label: 'SENSEX ADC TF #1', account_id: 'another', account_name: 'CLIENT-07' })
    const { text } = draw({ published: published({ runs: [runCard(), flat, other] }) })
    expect(text).toContain('Paper runs on CLIENT-04')
    expect(text).toContain('NIFTY ADC TF #1')
    expect(text).toContain('NIFTY 15 Dec 24250 · 77 lots ₹86,58,650.00 +₹2,14,714.50')
    // a run holding nothing blocks nothing: the cell stays empty
    expect(text).toContain('NIFTY EMA Band #1')
    expect(text).toContain('Nothing −₹67,873.00')
    expect(text).toContain('Total ₹86,58,650.00 +₹1,46,841.50')
    // another account's run is on that account's ledger, not here
    expect(text).not.toContain('SENSEX ADC TF #1')
  })

  it('a position opened without a margin figure: not known, never ₹0, and nothing taken off (rule y3)', () => {
    const run = runCard({ margin_blocked: '0', margin_not_known: true })
    const { text, html } = draw({ published: published({ runs: [run], ledgers: [ledgerCard({ blocked: '0', balance: '501240.00', available: '501240.00' })] }) })
    expect(text).toContain('Margin blocked Not known 1 open position')
    expect(text).toContain('Available ₹5,01,240.00 no margin taken off')
    expect(text).toContain('NIFTY 15 Dec 24250 · 77 lots Not known +₹2,14,714.50')
    expect(text).toContain('Total Not known +₹2,14,714.50')
    expect(text).not.toContain('₹0.00')
    expect(html).toMatch(/text-warning">Not known</)
  })

  it('one position with a figure and one without: the known amount, and how many are not known (rule y3)', () => {
    const without = runCard({ run_id: 'r2', label: 'NIFTY EMA Band #1', margin_blocked: '0', margin_not_known: true })
    // its legs have a figure, its hedge has none
    const part = runCard({ run_id: 'r3', label: 'SENSEX ADC TF #1', margin_blocked: '120000.00', margin_not_known: true })
    const { text } = draw({ published: published({ runs: [runCard(), without, part], ledgers: [ledgerCard({ blocked: '8778650.00', available: '11258391.50' })] }) })
    expect(text).toContain('Margin blocked ₹87,78,650.00 3 open positions, 2 not known')
    expect(text).toContain('Available ₹1,12,58,391.50 balance − the known margin')
    expect(text).toContain('₹1,20,000.00 + not known')
    expect(text).toContain('Total ₹87,78,650.00 + not known')
  })

  it('a live run on the account is not counted: its money is the broker’s (brief ALG-9 B7)', () => {
    const { text } = draw({ published: published({ runs: [runCard(), liveCard({ margin_blocked: '0', margin_not_known: true })] }) })
    expect(text).toContain('Margin blocked ₹1,38,62,170.00 1 open position')
    expect(text).not.toContain('NIFTY ADC TF #2')
    expect(text).not.toMatch(/not known/i)
  })

  it('an unknown P&L makes the total unknown, never a guess (rule E6)', () => {
    const unknown = runCard({ money: { ...runCard().money, unknown: true } })
    const { text } = draw({ published: published({ runs: [unknown] }) })
    expect(text).toContain('Total ₹86,58,650.00 unknown')
  })

  it('simulated fills, newest first, with the side of the quote they took and the decision', () => {
    const { text } = draw()
    expect(text).toContain('Simulated fills')
    expect(text).toContain('at the best ask (buy) or best bid (sell) of a quote from the last 60 seconds')
    expect(text).toContain('All fills: Trades')
    expect(text).toContain('Fri 10:31:02.118 NIFTY ADC TF #1 NIFTY 15 Dec 24250 CE Bought 77 (27, 27, 23) 131.10 best ask D-4127')
    expect(text).toContain('NIFTY 15 Dec 24250 PE Sold 77 (27, 27, 23) 125.85 best bid D-4127')
    expect(text).not.toContain('The newest')
  })

  it('a contract settled at expiry, a single order, and the newest page of a long period', () => {
    const settled = fill({ contract: 'NIFTY 8 Dec 24150 PE', side: 'sold', lots: 10, order_lots: [10], price: '0.00', from: 'expiry', at: '2026-12-08T10:00:00Z' })
    const { text } = draw({ fills: fills([settled], true) })
    expect(text).toContain('NIFTY 8 Dec 24150 PE Sold 10 0.00 expiry D-4127')
    expect(text).toContain('The newest 1 fills of this paper period.')
  })

  it('fills: none yet, opening, and could not read', () => {
    expect(draw({ fills: fills([]) }).text).toContain('No fills yet.')
    expect(draw({ fills: undefined }).html).toContain('aria-busy="true"')
    const error = draw({ fills: undefined, fillsError: new Error('The engine did not answer') }).text
    expect(error).toContain('Could not read the simulated fills The engine did not answer')
    expect(error).toContain('Retry')
  })

  it('no paper money yet: says what it is for and offers Set paper money; no fills, no new period', () => {
    const { text } = draw({ published: published({ ledgers: [ledgerCard({ period: null, booked: '0', open: '0', balance: null, blocked: '0', available: null, runs: 0, open_lines: 0 })], runs: [] }) })
    expect(text).toContain('No paper money yet for CLIENT-04')
    expect(text).toContain('Every paper run on the account uses it for margin and P&L. Runs cannot start without it.')
    expect(text).toContain('Set paper money')
    expect(text).not.toContain('Start a new paper period')
    expect(text).not.toContain('Simulated fills')
    expect(text).toContain('No paper runs yet.')
  })

  it('no client account yet: points to Client accounts', () => {
    const { text } = draw({ accountId: null, published: published({ ledgers: [], runs: [] }) })
    expect(text).toContain('No client account yet')
    expect(text).toContain('Each client account has its own paper ledger. Add the account on Client accounts first.')
    expect(text).toContain('Client accounts')
  })

  it('opens with the ledger loading, and says when it cannot be read', () => {
    expect(draw({ published: undefined }).html).toContain('aria-busy="true"')
    const { text } = draw({ published: undefined, error: new Error('The engine did not answer') })
    expect(text).toContain('Could not read the paper ledger The engine did not answer')
  })

  it('the database lost: the last figures stay, dimmed', () => {
    const { html, text } = draw({ dbDown: true })
    expect(text).toContain('The database is not reachable: not updating since 11:24:31')
    expect(text).toContain('No order is sent while it is down.')
    expect(html).toContain('opacity-60')
    expect(text).toContain('Paper money ₹2,00,00,000.00')
  })
})
