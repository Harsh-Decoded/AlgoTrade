import { describe, expect, it } from 'vitest'
import { attentionWords, placedByRun, positionMatchWords, positionRuns } from './matchWords'
import type { BrokerMatchView, ContractMatch } from '@/lib/engine/types'
import { niftyOption, positionRow } from '@/test/rows'
import { liveCard, published, runCard, TODAY } from '@/test/runs'

const ACCOUNT = { account_id: runCard().account_id, name: 'CLIENT-04' }

const contract = (over: Partial<ContractMatch> = {}): ContractMatch => ({
  segment: 'NSEFO',
  instrument_id: 35021,
  contract: 'NIFTY 22 Dec 24300 CE',
  broker_units: 65,
  runs_units: 65,
  runs: [3],
  state: 'matches',
  lot_size: 65,
  ...over,
})

const match = (over: Partial<BrokerMatchView> = {}): BrokerMatchView => ({
  account_id: ACCOUNT.account_id,
  account_name: 'CLIENT-04',
  at: '2026-12-15T05:54:00Z',
  kind: 'minute',
  outcome: 'matched',
  contracts: [contract(), contract({ instrument_id: 35022, contract: 'NIFTY 22 Dec 24300 PE', broker_units: -65, runs_units: -65 })],
  detail: null,
  ...over,
})

describe('the Position match card (brief ALG-9 E4, E6)', () => {
  it('says nothing of the broker while no live run on the account is running', () => {
    expect(positionMatchWords(ACCOUNT, published(), null, TODAY)).toBeNull()
    expect(positionMatchWords(ACCOUNT, published({ runs: [liveCard({ status: 'stopped' })] }), null, TODAY)).toBeNull()
  })

  it('matched: each contract the live runs hold beside the broker, the runs, the paper runs and the next match', () => {
    const words = positionMatchWords(ACCOUNT, published({ runs: [liveCard(), runCard()], broker_matches: [match()] }), null, TODAY)!
    expect(words.lamp).toEqual({ tone: 'ok', word: 'Matches · 11:24:00', title: 'What CLIENT-04’s live runs hold matches the broker’s positions' })
    expect(words.rows.map((r) => [r.contract, r.runs, r.broker, r.difference])).toEqual([
      ['NIFTY 22 Dec 24300 CE', '+65', '+65', null],
      ['NIFTY 22 Dec 24300 PE', '−65', '−65', null],
    ])
    expect(words.liveRuns).toEqual([{ run_id: liveCard().run_id, label: 'NIFTY ADC TF #2', lots: '1 lot' }])
    expect(words.paperRuns).toBe('1, matched with the paper ledger')
    expect(words.next).toBe('11:25:00')
    expect(words.notFromApp).toBeNull()
    expect(words.attention).toEqual([])
  })

  it('lists the broker’s contracts no live run holds, named from the day’s list, never counted for a run', () => {
    const foreign = contract({ instrument_id: 35010, contract: 'NIFTY26DEC24100PE', runs_units: 0, broker_units: 130, runs: [], state: 'not_from_app' })
    const positions = [positionRow({ contract: niftyOption('24100.00', 'PE'), instrument_id: 35010, net_quantity: 130 })]
    const words = positionMatchWords(ACCOUNT, published({ runs: [liveCard()], broker_matches: [match({ contracts: [contract(), foreign] })] }), positions, TODAY)!
    expect(words.rows).toHaveLength(1)
    expect(words.notFromApp).toBe('NIFTY 22 Dec 24100 PE +130')
    expect(words.paperRuns).toBe('none')
    // a contract the day's list does not name keeps the broker's symbol
    expect(positionMatchWords(ACCOUNT, published({ runs: [liveCard()], broker_matches: [match({ contracts: [foreign] })] }), null, TODAY)!.notFromApp).toBe('NIFTY26DEC24100PE +130')
  })

  it('differs: the difference is the broker less the runs, and the runs holding it need attention (Q-23)', () => {
    const differing = match({
      at: '2026-12-15T05:55:02Z',
      outcome: 'differs',
      contracts: [contract(), contract({ instrument_id: 35022, contract: 'NIFTY 22 Dec 24300 PE', broker_units: 0, runs_units: -65, state: 'differs' })],
    })
    // right after the match, before the run says so itself
    const words = positionMatchWords(ACCOUNT, published({ runs: [liveCard()], broker_matches: [differing] }), null, TODAY)!
    expect(words.lamp.tone).toBe('bad')
    expect(words.lamp.word).toBe('Differs · 11:25:02')
    expect(words.rows[1]).toMatchObject({ runs: '−65', broker: '0', difference: '+65', state: 'differs' })
    expect(words.attention).toEqual([{ run_id: liveCard().run_id, label: 'NIFTY ADC TF #2' }])
  })

  it('a contract with orders out sits out; a read that failed says why; closed market or no match yet say when', () => {
    const sat = match({ contracts: [contract({ state: 'sat_out', broker_units: 0 })] })
    expect(positionMatchWords(ACCOUNT, published({ runs: [liveCard()], broker_matches: [sat] }), null, TODAY)!.rows[0]).toMatchObject({ difference: null, state: 'sat_out' })
    const notRead = match({ outcome: 'not_read', detail: 'the broker did not answer within 10 s', at: '2026-12-15T05:55:00Z' })
    const words = positionMatchWords(ACCOUNT, published({ runs: [liveCard()], broker_matches: [notRead] }), null, TODAY)!
    expect(words.lamp).toMatchObject({ tone: 'warn', word: 'Not read · 11:25:00' })
    expect(words.notRead).toBe('the broker did not answer within 10 s')
    expect(positionMatchWords(ACCOUNT, published({ runs: [liveCard()], broker_matches: [match()], market_open: false }), null, TODAY)!.next).toBe('when the market opens')
    const none = positionMatchWords(ACCOUNT, published({ runs: [liveCard()] }), null, TODAY)!
    expect(none.lamp).toEqual({ tone: 'off', word: 'Not matched yet', title: 'The first match runs once CLIENT-04 is logged in' })
    expect(none.rows).toEqual([])
    const startUp = positionMatchWords(ACCOUNT, published({ runs: [liveCard()], broker_matches: [match({ kind: 'start_up', at: '2026-12-15T03:47:40Z' })] }), null, TODAY)!
    expect(startUp.lamp.word).toBe('Matches · start-up 09:17:40')
  })

  it('names one run or several that need attention', () => {
    expect(attentionWords(['NIFTY ADC TF #2'])).toEqual({ title: 'NIFTY ADC TF #2 needs attention.', it: 'it' })
    expect(attentionWords(['A', 'B', 'C'])).toEqual({ title: 'A, B and C need attention.', it: 'them' })
  })

  it('Placed by: an order’s live run from its tag; a position’s live runs from the last match, or Differs', () => {
    const runs = [liveCard(), runCard()]
    expect(placedByRun(3, runs)?.label).toBe('NIFTY ADC TF #2')
    expect(placedByRun(null, runs)).toBeNull()
    expect(placedByRun(99, runs)).toBeNull()
    const row = positionRow({ instrument_id: 35022 })
    expect(positionRuns(row, match(), runs).runs.map((r) => r.label)).toEqual(['NIFTY ADC TF #2'])
    const differing = match({ contracts: [contract({ instrument_id: 35022, state: 'differs' })] })
    expect(positionRuns(row, differing, runs).differs).toBe(true)
    expect(positionRuns(positionRow({ instrument_id: 1 }), match(), runs)).toEqual({ runs: [], differs: false })
  })
})
