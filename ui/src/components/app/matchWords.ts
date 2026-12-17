// Interactive API's Position match card in words (brief ALG-9 E4, E6; plan p.22; approved preview
// docs/design/screens/live-trading/2026-12-17_v1_accounts_and_interactive_api_preview.html): an account's last match of
// its live runs with the broker's positions, the runs on the account, the contracts no run holds, and the runs that
// need attention because their record and the broker differ. Pure, unit-tested.
import type { LightTone } from './lights'
import { contractShort, momentWords, signedUnits } from './runWords'
import type { BrokerMatchView, ContractMatch, PositionRow, RunCard, RunsPublished } from '@/lib/engine/types'
import { fmtInt, fmtTime, toMs } from '@/lib/format'

/** One contract the account's live runs hold: what they hold, what the broker holds, and the difference. */
export type MatchRow = {
  key: string
  contract: string
  runs: string
  broker: string
  /** broker minus runs, signed; `null` when none */
  difference: string | null
  /** `differs`: counted after the second read (E2); `sat_out`: orders were out in it (PICK 110) */
  state: ContractMatch['state']
}

export type PositionMatchWords = {
  lamp: { tone: LightTone; word: string; title: string }
  rows: MatchRow[]
  /** the account's live runs that are not stopped: "NIFTY ADC TF #2", "1 lot" */
  liveRuns: { run_id: string; label: string; lots: string }[]
  /** "NIFTY 22 Dec 24100 PE +65": contracts at the broker no live run holds (E4), or `null` */
  notFromApp: string | null
  /** "2, matched with the paper ledger" */
  paperRuns: string
  /** the next match: "11:25:00", or "when the market opens" */
  next: string
  /** the live runs whose record and the broker differ (Q-23): Check positions on each */
  attention: { run_id: string; label: string }[]
  /** why the broker's positions could not be read the last time */
  notRead: string | null
}

const lotsWords = (lots: number) => `${fmtInt(lots)} lot${lots === 1 ? '' : 's'}`
const unstopped = (r: RunCard) => r.status !== 'stopped'

/** A contract no run holds, named from the day's list when the broker's positions name it. */
function foreignName(c: ContractMatch, positions: PositionRow[] | null): string {
  const named = positions?.find((p) => p.segment === c.segment && p.instrument_id === c.instrument_id)?.contract
  const name = named ? `${named.instrument} ${contractShort(named)} ${named.option}` : c.contract
  return `${name} ${signedUnits(c.broker_units)}`
}

/** The lamp beside the card's title: "Matches · 11:24:00", "Differs · 11:25:02", "Not read · 11:25:02", "Not matched yet". */
function lampWords(match: BrokerMatchView | undefined, account: string, today: string): PositionMatchWords['lamp'] {
  if (!match) return { tone: 'off', word: 'Not matched yet', title: `The first match runs once ${account} is logged in` }
  const at = `${match.kind === 'start_up' ? 'start-up ' : ''}${momentWords(match.at, today)}`
  switch (match.outcome) {
    case 'matched':
      return { tone: 'ok', word: `Matches · ${at}`, title: `What ${account}’s live runs hold matches the broker’s positions` }
    case 'differs':
      return { tone: 'bad', word: `Differs · ${at}`, title: `What ${account}’s live runs hold differs from the broker’s positions, read twice` }
    case 'not_read':
      return { tone: 'warn', word: `Not read · ${at}`, title: 'The broker’s positions could not be read; they are read again next minute' }
  }
}

/** The next whole minute after the last match while the market is open (E2): "11:25:00". */
export function nextMatchWords(match: BrokerMatchView | undefined, marketOpen: boolean): string {
  if (!marketOpen) return 'when the market opens'
  if (!match) return 'once the account is logged in'
  const ms = toMs(match.at)
  return fmtTime(new Date(ms - (ms % 60_000) + 60_000).toISOString())
}

/**
 * The card's words for one account, or `null` while no live run on it is not stopped (the card then says that paper
 * runs are matched with the paper ledger).
 */
export function positionMatchWords(
  account: { account_id: string; name: string },
  published: Pick<RunsPublished, 'runs' | 'broker_matches' | 'market_open'>,
  positions: PositionRow[] | null,
  today: string,
): PositionMatchWords | null {
  const mine = published.runs.filter((r) => r.account_id === account.account_id && unstopped(r))
  const live = mine.filter((r) => r.mode === 'live')
  if (live.length === 0) return null
  const match = published.broker_matches.find((m) => m.account_id === account.account_id)
  const contracts = match?.contracts ?? []
  const rows: MatchRow[] = contracts
    .filter((c) => c.state !== 'not_from_app')
    .map((c) => {
      const difference = c.broker_units - c.runs_units
      return {
        key: `${c.segment}-${c.instrument_id}`,
        contract: c.contract,
        runs: signedUnits(c.runs_units),
        broker: signedUnits(c.broker_units),
        difference: difference === 0 || c.state === 'sat_out' ? null : signedUnits(difference),
        state: c.state,
      }
    })
  const foreign = contracts.filter((c) => c.state === 'not_from_app').map((c) => foreignName(c, positions))
  const paper = mine.length - live.length
  // Q-23: the runs the match put in needs attention; right after a difference, before the runs publish it, the runs
  // holding a differing contract
  let attention = live.filter((r) => r.attention?.code === 'broker_differs')
  if (attention.length === 0 && match?.outcome === 'differs') {
    const numbers = new Set(contracts.filter((c) => c.state === 'differs').flatMap((c) => c.runs))
    attention = live.filter((r) => numbers.has(r.run_number))
  }
  return {
    lamp: lampWords(match, account.name, today),
    rows,
    liveRuns: live.map((r) => ({ run_id: r.run_id, label: r.label, lots: lotsWords(r.lots) })),
    notFromApp: foreign.length ? foreign.join(', ') : null,
    paperRuns: paper === 0 ? 'none' : `${fmtInt(paper)}, matched with the paper ledger`,
    next: nextMatchWords(match, published.market_open),
    attention: attention.map((r) => ({ run_id: r.run_id, label: r.label })),
    notRead: match?.outcome === 'not_read' ? match.detail : null,
  }
}

/** "NIFTY ADC TF #2 needs attention. Nothing new opens on it." for one run or several. */
export function attentionWords(labels: string[]): { title: string; it: string } {
  if (labels.length === 1) return { title: `${labels[0]} needs attention.`, it: 'it' }
  const list = `${labels.slice(0, -1).join(', ')} and ${labels.at(-1)}`
  return { title: `${list} need attention.`, it: 'them' }
}

/** Placed by: the live run with its tag for an order (E4), found by the run number in the tag. */
export function placedByRun(runNumber: number | null, runs: RunCard[]): RunCard | null {
  if (runNumber === null) return null
  return runs.find((r) => r.run_number === runNumber) ?? null
}

/** Placed by for a net position (E4): the live runs holding the contract, from the account's last match. */
export function positionRuns(row: Pick<PositionRow, 'segment' | 'instrument_id'>, match: BrokerMatchView | undefined, runs: RunCard[]): { runs: RunCard[]; differs: boolean } {
  const contract = match?.contracts.find((c) => c.segment === row.segment && c.instrument_id === row.instrument_id)
  if (!contract) return { runs: [], differs: false }
  const holders = runs.filter((r) => contract.runs.includes(r.run_number))
  return { runs: holders, differs: contract.state === 'differs' }
}
