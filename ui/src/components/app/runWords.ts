// The strategy runs screens in words (brief ALG-8 part 8a; approved previews running-strategies, new-strategy-run,
// paper-trading and dashboard): signed rupees, lots with units, a run's lights, its banner, what it holds, its
// scheduled times, its event log's references and each run's decision on a message. Pure, unit-tested.
import type { LightTone } from './lights'
import { rupees } from './brokerWords'
import { durationWords } from './strategyWords'
import type { BrokerShare, EventView, LiveOrdersView, PositionLine, RunCard, RunDecisionLine, RunSettingsView, ScheduledAction, StartSetting } from '@/lib/engine/types'
import { decisionRef } from '@/lib/engine/words'
import { fmtClock, fmtHm, fmtInt, fmtPrice, fmtShortDate, fmtStrike, fmtTime, istDay, istParts, toMs } from '@/lib/format'

export { rupees }

const WEEKDAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat']

/** A signed amount of P&L (addendum F.5; standard 17.19): "+₹2,14,714.50", "−₹67,873.00", "₹0.00", with its colour. */
export function signedRupees(value: string): { text: string; tone: 'pos' | 'neg' | 'zero' } {
  const text = fmtPrice(value)
  if (text === '—') return { text, tone: 'zero' }
  if (text.startsWith('−')) return { text: `−₹${text.slice(1)}`, tone: 'neg' }
  if (/^[0,.]+$/.test(text)) return { text: `₹${text}`, tone: 'zero' }
  return { text: `+₹${text}`, tone: 'pos' }
}

/** Index points, signed: "+74.20", "−35.55". */
export function signedPoints(value: string): { text: string; tone: 'pos' | 'neg' | 'zero' } {
  const text = fmtPrice(value)
  if (text === '—' || /^[0,.]+$/.test(text)) return { text, tone: 'zero' }
  return text.startsWith('−') ? { text, tone: 'neg' } : { text: `+${text}`, tone: 'pos' }
}

/**
 * The sum of decimal amounts, exactly (standard 5.14: never binary floating point): "214714.50" + "-67873" →
 * "146841.50". `null` when any amount is unknown (rule E6).
 */
export function sumAmounts(values: (string | null)[]): string | null {
  if (values.some((v) => v === null)) return null
  const texts = values as string[]
  const scale = Math.max(2, ...texts.map((v) => (v.split('.')[1] ?? '').length))
  const total = texts.reduce((sum, v) => {
    const negative = v.trim().startsWith('-')
    const [whole = '0', fraction = ''] = v.trim().replace(/^[-+]/, '').split('.')
    const units = BigInt(`${whole || '0'}${fraction.padEnd(scale, '0')}`)
    return sum + (negative ? -units : units)
  }, 0n)
  const negative = total < 0n
  const digits = (negative ? -total : total).toString().padStart(scale + 1, '0')
  return `${negative ? '-' : ''}${digits.slice(0, -scale)}.${digits.slice(-scale)}`
}

/** "77 lots (5,005 units)"; "1 lot (65 units)"; "77 lots" while the lot size is not known. */
export function lotsWords(lots: number, units: number | null): string {
  const word = lots === 1 ? 'lot' : 'lots'
  return units === null ? `${fmtInt(lots)} ${word}` : `${fmtInt(lots)} ${word} (${fmtInt(units)} units)`
}

/** The missing-signal settings: "1 min 30 s, then square off after 5 min". */
export const watchWords = (s: Pick<RunSettingsView, 'alert_after_secs' | 'square_off_after_secs'>) =>
  `${durationWords(s.alert_after_secs)}, then square off after ${durationWords(s.square_off_after_secs)}`

/** The start setting (brief ALG-8 A6). */
export const startSettingWords = (s: StartSetting) =>
  s === 'enter_at_once' ? 'On: enters the current side at once' : 'Off: waits for a side that begins after the start'

/** The engine's light word as a light's tone (rule I3). */
export function lightTone(tone: RunCard['light']['tone']): LightTone {
  return tone === 'error' ? 'bad' : tone
}

/** The side in the plan's words: Long, Short, Flat. */
export function sideTitle(side: string | null): string | null {
  if (side === null) return null
  return side === 'long' ? 'Long' : side === 'short' ? 'Short' : side === 'flat' ? 'Flat' : side
}

/** A moment within the week, by the IST day it falls on: "13:30" today, "Wed 09:16" this week, "Tue 22 Dec 13:30". */
export function whenWords(at: string, today: string, withToday = false): string {
  const day = istDay(at)
  if (day === today) return withToday ? `Today ${fmtHm(at)}` : fmtHm(at)
  const days = day ? (Date.parse(`${day}T00:00:00Z`) - Date.parse(`${today}T00:00:00Z`)) / 86_400_000 : 99
  const x = istParts(new Date(toMs(at)))
  if (days > 0 && days < 7) return `${WEEKDAYS[x.wd]} ${fmtHm(at)}`
  return `${fmtShortDate(day)} ${fmtHm(at)}`
}

/** A moment to the second: "09:15:05" today, "Fri 11 Dec 10:31:02" another day. */
export function momentWords(at: string, today: string): string {
  return istDay(at) === today ? fmtTime(at) : `${fmtShortDate(istDay(at))} ${fmtTime(at)}`
}

/** An event's time in the log: "09:16:00.204" today, "Fri 10:31:02.374" another day. */
export function eventTime(at: string, today: string): string {
  const x = istParts(new Date(toMs(at)))
  const clock = `${fmtTime(at)}.${String(x.ms).padStart(3, '0')}`
  return istDay(at) === today ? clock : `${WEEKDAYS[x.wd]} ${clock}`
}

/** What started an event line's decision, after its number: " · timer"; nothing for a message or your action. */
export function eventTrigger(e: Pick<EventView, 'decision_id' | 'trigger'>): string {
  return e.decision_id !== null && e.trigger && e.trigger !== 'message' && e.trigger !== 'owner' ? ` · ${e.trigger.replaceAll('_', ' ')}` : ''
}

/** The first decision of a folded line ("D-5100 … D-5252"), when it has one. */
export const foldedFrom = (e: Pick<EventView, 'decision_id' | 'first_decision_id'>) =>
  e.first_decision_id !== null && e.first_decision_id !== e.decision_id ? e.first_decision_id : null

/** An event line's decision numbers and trigger: "D-5092", "D-5098 · timer", "D-5100 … D-5252". */
export function eventRef(e: Pick<EventView, 'decision_id' | 'first_decision_id' | 'trigger'>): string {
  if (e.decision_id === null) return ''
  const first = foldedFrom(e)
  const ids = first !== null ? `${decisionRef(first)} … ${decisionRef(e.decision_id)}` : decisionRef(e.decision_id)
  return `${ids}${eventTrigger(e)}`
}

/** "22 Dec 24300": the legs' expiry and strike. */
export function contractShort(line: Pick<PositionLine, 'expiry' | 'strike'>): string {
  const day = fmtShortDate(line.expiry).split(' ')
  return `${day.slice(1).join(' ')} ${fmtStrike(line.strike)}`
}

const legOf = (card: RunCard) => card.positions.find((p) => p.kind === 'call_leg' || p.kind === 'put_leg') ?? null

/** The signal card's "Holds" line: "Long in 15 Dec 24250 since Fri 11 Dec 10:31:02", "Opening Short in 22 Dec 24300". */
export function holdsWords(card: RunCard, today: string): string {
  const leg = legOf(card)
  if (card.state === 'needs_attention') return 'Unclear: see Check positions'
  const direction = card.state === 'long' ? 'Long' : card.state === 'short' ? 'Short' : null
  if (direction && leg) {
    const since = card.money.trade_entered_at ? ` since ${momentWords(card.money.trade_entered_at, today)}` : ''
    const spot = card.money.trade_entry_spot ? `, spot ${fmtPrice(card.money.trade_entry_spot)}` : ''
    return `${direction} in ${contractShort(leg)}${since}${spot}`
  }
  if (card.state.startsWith('entering_') && leg) return `Opening ${sideTitle(card.state.slice('entering_'.length))} in ${contractShort(leg)}`
  if (card.state === 'flat') return 'Nothing'
  return card.state_words
}

/** "11:24:01 · 11:23 candle · Long", with "(kept for the open)" for a message kept while the market was closed. */
export function lastMessageWords(card: RunCard, today: string): string {
  const s = card.signal
  if (!s.received_at) return 'None yet'
  const when = momentWords(s.received_at, today)
  const candle = s.candle_time ? ` · ${fmtHm(s.candle_time)} candle` : ''
  const side = sideTitle(s.side)
  const kept = s.kept ? ' (kept for the open)' : card.status !== 'following' ? ' (not followed)' : ''
  return `${when}${candle}${side ? ` · ${side}` : ''}${kept}`
}

/** "since Fri 11 Dec, 10:30 candle, NIFTY at 24,236.40". */
export function sideSinceWords(card: RunCard, today: string): string | null {
  const s = card.signal
  if (!s.side_since) return null
  const day = istDay(s.side_since) === today ? '' : `${fmtShortDate(istDay(s.side_since))}, `
  const price = s.side_since_price ? `, ${card.instrument} at ${fmtPrice(s.side_since_price)}` : ''
  return `since ${day}${fmtHm(s.side_since)} candle${price}`
}

/**
 * The signal card's light: on time, late, messages ended (from 15:30, while options still trade), market closed, or why
 * messages are not followed (rule I3, brief ALG-24 N4).
 */
export function signalLamp(card: RunCard, now: number, marketOpen: boolean): { tone: LightTone; word: string; title: string } {
  const s = card.signal
  if (card.status === 'stopped') return { tone: 'off', word: 'Stopped', title: 'Messages are not followed' }
  if (card.state === 'needs_attention') return { tone: 'bad', word: 'Needs attention', title: 'Messages are logged, not followed' }
  if (card.status === 'paused')
    return { tone: card.status_reason === 'by_owner' ? 'warn' : 'bad', word: 'Paused', title: 'Messages are logged, not followed' }
  if (s.watch === 'market_closed')
    return { tone: 'off', word: marketOpen ? 'Messages ended' : 'Market closed', title: 'The day’s last candle ends at 15:30 IST; the watch starts again at 09:15 IST' }
  if (s.watch === 'late') {
    const since = s.received_at ? Math.max(0, Math.floor((now - toMs(s.received_at)) / 1000)) : null
    return { tone: 'bad', word: since === null ? 'Late' : `Late ${durationWords(since)}`, title: s.received_at ? `No message since ${fmtClock(s.received_at)}` : 'No message yet' }
  }
  if (s.watch === 'off') return { tone: 'off', word: 'Off', title: 'The watch is off' }
  const ago = s.received_at ? Math.max(0, Math.floor((now - toMs(s.received_at)) / 1000)) : null
  const late = `late after ${durationWords(card.settings.alert_after_secs)}`
  return { tone: 'ok', word: 'On time', title: ago === null ? `No message yet today; ${late}` : `Last message ${durationWords(ago)} ago; ${late}` }
}

/** What a banner over the run offers: a button to the page or dialog that resolves it. */
export type BannerAction = 'check_positions' | 'log_in' | 'paper_trading' | 'market_data'

export type Banner = { tone: 'warning' | 'destructive'; icon: BannerIcon; title: string; body: string; action?: BannerAction }
export type BannerIcon = 'attention' | 'wallet' | 'hourglass' | 'login' | 'late' | 'prices' | 'paused' | 'stopped' | 'modify'

const PAUSE_BODY: Record<string, string> = {
  by_owner: 'Messages are logged and not followed, and the missing-signal watch is off. The hedge, the roll and max loss keep working. Resume: the next message is matched.',
  margin_short:
    'The margin a trade needs is more than the paper ledger has available, so no order was sent. Add paper money or lower the lots with Modify, then Resume: the next message is matched.',
  // rule X5: the event's own words come first and say what happened
  margin_not_checked: 'No order was sent. Resume to try again: the next message is matched.',
  order_failed: 'An order failed and nothing more was sent. See the event log, then Resume: the next message is matched.',
  signals_missing: 'No message came in time, so the position was squared off. Resume once TradingView sends again: the next message is matched.',
  positions_checked: 'Its positions were checked. Resume to follow the next message, or stop the run.',
  modifying: 'The run squares off first; then the new settings are saved and it starts again.',
}

/** The newest event of the log with words worth adding to a banner (the margin figures of a refusal). */
function newestDetail(events: EventView[], names: readonly string[]): string | null {
  return events.find((e) => names.includes(e.event) && e.detail)?.detail ?? null
}

/**
 * The words beside the run's name: its light's, and for a stopped run when it stopped and why, as the approved preview
 * writes them: "Stopped Thu 10 Dec 14:22:06 · max loss reached", "Stopped 11:19:14 · by you".
 */
export function headWords(card: RunCard, today: string): string {
  if (card.status !== 'stopped' || card.stopped_at === null) return card.light.words
  const why = card.status_reason === 'max_loss' ? 'max loss reached' : 'by you'
  return `Stopped ${momentWords(card.stopped_at, today)} · ${why}`
}

/**
 * A paused run's banner title with the time it paused, from the newest pause in the event log, as the approved preview
 * writes it: "Paused at 10:45:02: margin short", "Paused by you at 11:20:14". Without one, the status words.
 */
function pausedTitle(card: RunCard, events: EventView[], now: number): string {
  const paused = events.find((e) => e.event === 'run.paused' || e.event === 'run.margin_refused')
  if (!paused) return card.status_words
  const at = momentWords(paused.at, istDay(new Date(now).toISOString()) ?? '')
  if (card.status_reason === 'by_owner') return `Paused by you at ${at}`
  return `Paused at ${at}: ${card.status_words.replace(/^Paused:\s*/, '')}`
}

/**
 * The banner over the picked run, when something needs saying (approved preview's states): needs attention, paused,
 * waiting for prices, a change not made, waiting for the login or paper money, signals late, P&L unknown, waiting for
 * fills. `null` when the run is simply following.
 */
export function runBanner(card: RunCard, events: EventView[], now: number): Banner | null {
  if (card.status === 'stopped') return null
  if (card.state === 'needs_attention' && card.attention?.code === 'broker_differs')
    return {
      tone: 'destructive',
      icon: 'attention',
      title: 'Needs attention: the run’s record and the broker differ',
      body: `${card.broker_match?.outcome === 'differs' ? `${card.broker_match.words.replaceAll('-', '−')}${card.broker_match.at ? ` at ${fmtTime(card.broker_match.at)}` : ''}. ` : ''}Nothing new opens on this run and its timers wait; what it holds is kept as it is. Check positions shows both sides and what you can do.`,
      action: 'check_positions',
    }
  if (card.state === 'needs_attention')
    return {
      tone: 'destructive',
      icon: 'attention',
      title: `Needs attention: ${(card.attention?.words ?? 'the record and the paper ledger differ').replace(/\.$/, '')}`,
      body: 'Nothing is traded on this run and its timers are off until you check its positions.',
      action: 'check_positions',
    }
  if (card.modify_pending || card.status_reason === 'modifying')
    return { tone: 'warning', icon: 'modify', title: 'Modify: squaring off first', body: PAUSE_BODY.modifying! }
  if (card.status === 'paused') {
    const reason = card.status_reason ?? 'by_owner'
    const figures = reason === 'margin_short' || reason === 'margin_not_checked' ? newestDetail(events, ['run.margin_refused', 'run.paused']) : null
    return {
      tone: reason === 'by_owner' || reason === 'positions_checked' ? 'warning' : 'destructive',
      icon: reason === 'margin_short' ? 'wallet' : 'paused',
      title: pausedTitle(card, events, now),
      body: `${figures ? `${capitalise(figures)}. ` : ''}${PAUSE_BODY[reason] ?? PAUSE_BODY.by_owner!}`,
      action: reason === 'margin_short' ? 'paper_trading' : undefined,
    }
  }
  if (card.preparing) {
    const left = Math.max(0, Math.ceil((toMs(card.preparing.until) - now) / 1000))
    return {
      tone: 'warning',
      icon: 'hourglass',
      title: `${card.preparing.words}: waiting for fresh prices, ${left} s left`,
      body: `No strike within 4% of ATM has had a call and a put traded yet, so no strike can be chosen. The run checks again on every price update and acts the moment one qualifies. If none does by ${fmtTime(card.preparing.until)}, it opens nothing, keeps what it holds and sends an alert; the next message tries again, after the day’s last one the 09:15 open does.`,
    }
  }
  if (card.not_placed_at)
    return {
      tone: 'destructive',
      icon: 'prices',
      title: `Not done at ${fmtTime(card.not_placed_at)}: no fresh prices within 10 seconds`,
      body: `Nothing was opened or squared off: the run keeps what it holds. An alert was sent; ${card.signal.kept ? 'the last message is matched at 09:15' : 'the next message tries again'}.`,
    }
  if (card.waiting) {
    const code = card.waiting.code
    return {
      tone: 'warning',
      icon: code === 'waiting_for_paper_money' ? 'wallet' : code === 'waiting_for_broker_match' ? 'hourglass' : 'login',
      title: card.waiting.words,
      body:
        code === 'waiting_for_broker_match'
          ? `This live run sends no order until ${card.account_name}’s positions at the broker are read and matched with what it holds, a few seconds after the login; an action that falls due runs once they match.`
          : 'Until then this run sends no order, not even the 09:16 hedge sale; an action that falls due runs as soon as it can, until 15:30.',
      action:
        code === 'waiting_for_broker_login'
          ? 'log_in'
          : code === 'waiting_for_paper_money'
            ? 'paper_trading'
            : code === 'waiting_for_market_data' || code === 'waiting_for_instrument_list'
              ? 'market_data'
              : undefined,
    }
  }
  if (card.signal.watch === 'late') {
    const last = card.signal.received_at ? ` since ${fmtTime(card.signal.received_at)}` : ''
    const until = card.signal.square_off_at ? ` If none comes by ${fmtTime(card.signal.square_off_at)}, the legs and the hedge are squared off and the run pauses.` : ''
    return {
      tone: 'destructive',
      icon: 'late',
      title: `Signals late${card.signal.late_since ? ` since ${fmtTime(card.signal.late_since)}` : ''}`,
      body: `No message from ${card.strategy_name} on ${card.instrument}${last}. What it holds is kept and nothing new opens.${until}`,
    }
  }
  if (card.money.unknown)
    return {
      tone: 'destructive',
      icon: 'prices',
      title: 'P&L unknown',
      body: 'A held contract has no price, or Market Data is down. Nothing new opens, max loss cannot act on a guess, and the position is kept; fills and timers that need prices wait.',
    }
  if (card.roll_waits_for_message)
    return { tone: 'warning', icon: 'hourglass', title: 'The roll was not made', body: 'It had no fresh prices; the next message tries the roll again.' }
  if (card.positions.some((p) => p.waiting))
    return {
      tone: 'warning',
      icon: 'hourglass',
      title: `${card.state_words.replace(' (waiting for fills)', '')}: waiting for fills`,
      body: 'A paper order fills at once at the best bid or ask; with no price on its side it stays open and fills at the first one that comes. The run counts as holding its side only once both legs are filled.',
    }
  return null
}

const capitalise = (text: string) => text.charAt(0).toUpperCase() + text.slice(1)

/**
 * What a run holds, in full, for a confirmation (addendum F.4): "Long: NIFTY 15 Dec 24250 CE bought and PE sold, 77 lots
 * (5,005 units) each; no hedge now".
 */
export function holdsFullWords(card: RunCard): string {
  const call = card.positions.find((p) => p.kind === 'call_leg' && !p.waiting)
  const put = card.positions.find((p) => p.kind === 'put_leg' && !p.waiting)
  const hedge = card.positions.find((p) => p.kind === 'hedge' && !p.waiting)
  const others = card.positions.filter((p) => p.kind === 'other' || p.waiting)
  const parts: string[] = []
  if (call && put) {
    const direction = call.side === 'bought' ? 'Long' : 'Short'
    parts.push(`${direction}: ${call.contract} ${call.side} and ${put.option} ${put.side}, ${lotsWords(call.lots ?? card.lots, call.units)} each`)
    parts.push(hedge ? `hedge ${hedge.contract} ${hedge.side}` : 'no hedge now')
  } else {
    for (const p of [call, put, hedge, ...others].filter((p) => p !== undefined)) parts.push(`${p.contract} ${p.waiting ? 'order out' : p.side}, ${fmtInt(p.units)} units`)
  }
  return parts.length ? parts.join('; ') : 'Nothing'
}

/** The direction a run holds, "Long" or "Short"; `null` while it holds no whole position. */
export function heldDirection(card: Pick<RunCard, 'state'>): string | null {
  return card.state === 'long' || card.state === 'short' ? sideTitle(card.state) : null
}

/** What a run holds, short, for a dialog's first line: "Long in 15 Dec 24250, 77 lots", "nothing". */
export function holdsBrief(card: RunCard, today: string): string {
  if (card.state === 'flat') return 'nothing'
  const holds = holdsWords(card, today).replace(/ since .*$/, '')
  return card.state === 'needs_attention' ? 'unclear (see Check positions)' : `${holds}, ${fmtInt(card.lots)} ${card.lots === 1 ? 'lot' : 'lots'}`
}

/**
 * The order a square-off sends its orders in (plan p.18: the buy orders first): "the PE is bought back first, then the
 * CE sold"; "the CE is sold". A leg is named by its option, or by its expiry and strike when two lines share the option.
 * `null` when nothing is held.
 */
export function squareOffWords(lines: PositionLine[]): string | null {
  const held = lines.filter((p) => !p.waiting)
  const name = (p: PositionLine) => {
    if (p.kind === 'hedge') return 'the hedge'
    const twin = held.some((o) => o !== p && o.kind !== 'hedge' && o.option === p.option)
    return twin ? `the ${contractShort(p)} ${p.option}` : `the ${p.option}`
  }
  const and = (names: string[]) => (names.length <= 1 ? names.join('') : `${names.slice(0, -1).join(', ')} and ${names.at(-1)}`)
  const verb = (names: string[]) => (names.length > 1 ? 'are' : 'is')
  const buyBack = held.filter((p) => p.side === 'sold').map(name)
  const sell = held.filter((p) => p.side === 'bought').map(name)
  if (buyBack.length && sell.length) return `${and(buyBack)} ${verb(buyBack)} bought back first, then ${and(sell)} sold`
  if (buyBack.length) return `${and(buyBack)} ${verb(buyBack)} bought back`
  if (sell.length) return `${and(sell)} ${verb(sell)} sold`
  return null
}

/**
 * One run in a confirmation's list of runs (Stop new orders, Allow new orders, Square off everything, Quit): what it
 * holds, "Long · 77 lots", and where, "NIFTY · CLIENT-04 · 15 Dec 24250" (or why it is not following).
 */
export function runLineWords(card: RunCard): { holds: string; where: string } {
  const leg = legOf(card)
  const lots = `${fmtInt(card.lots)} ${card.lots === 1 ? 'lot' : 'lots'}`
  const direction = heldDirection(card)
  const holds =
    card.state === 'needs_attention'
      ? 'Unclear'
      : direction && leg
        ? `${direction} · ${lots}`
        : card.state.startsWith('entering_')
          ? `Opening ${sideTitle(card.state.slice('entering_'.length))} · ${lots}`
          : card.state === 'flat' && card.positions.length === 0
            ? 'Nothing'
            : card.state_words
  const why = card.status === 'following' ? (leg ? contractShort(leg) : null) : card.status_words.replace(/^Paused: /, 'paused, ').replace(/^Stopped/, 'stopped')
  return { holds, where: `${card.instrument} · ${card.account_name}${why ? ` · ${why}` : ''}` }
}

/** A run's position in a table: "NIFTY 15 Dec 24250 · 77 lots", "NIFTY 22 Dec 24300 · orders out", "Nothing". */
export function positionWords(card: RunCard): string {
  const leg = legOf(card)
  if (!leg) return card.positions.length ? card.positions.map((p) => p.contract).join(', ') : 'Nothing'
  const where = `${card.instrument} ${contractShort(leg)}`
  if (card.positions.some((p) => p.waiting)) return `${where} · orders out`
  return `${where} · ${fmtInt(card.lots)} ${card.lots === 1 ? 'lot' : 'lots'}`
}

/**
 * Max loss used (rule E5), as the approved preview writes it: the loss since start in rupees and paise against the
 * limit in whole rupees (PICK 2), with its share once above zero: "₹67,873.00 of ₹2,00,000 (34%)", "₹0 of ₹5,00,000".
 * Without prices max loss cannot act (rule E6).
 */
export function maxLossUsedWords(used: string | null, limit: string, percent: number | null): string {
  if (used === null) return 'cannot act without prices'
  const whole = `₹${fmtInt(Number(limit.split('.')[0]))}`
  if (Number(used) === 0) return `₹0 of ${whole}`
  return `${rupees(used)} of ${whole}${percent ? ` (${percent}%)` : ''}`
}

/** Whether a run holds anything or has orders out: Quit and Square off everything name these. */
export const holdsSomething = (card: RunCard) => card.positions.length > 0 || card.operation !== null

/**
 * Quit (brief ALG-8 K1): asks only while a run is not stopped, naming the runs that hold positions, because nothing is
 * watched once the app quits. `null`: every run is stopped (or there are none), so the app quits at once.
 */
export function quitQuestion(runs: RunCard[]): { holders: RunCard[]; held: string } | null {
  const live = runs.filter((r) => r.status !== 'stopped')
  if (live.length === 0) return null
  const holders = live.filter(holdsSomething)
  const held = holders.length === 0 ? 'No run holds a position.' : holders.length === 1 ? '1 run holds positions.' : `${holders.length} runs hold positions.`
  return { holders, held }
}

/** A position line's leg in words. */
export const legWords = (kind: PositionLine['kind']) => ({ call_leg: 'Call leg', put_leg: 'Put leg', hedge: 'Hedge', other: 'Other' })[kind]

/** The hedge row when the run holds no hedge: "None now · next bought at 15:15", "Off". */
export function noHedgeWords(card: RunCard): string {
  if (!card.settings.hedge_on) return 'Off'
  if (card.status === 'stopped') return 'None'
  return `None now · next bought at ${card.settings.hedge_buy_at}`
}

/** One run's decision on a message, for the Dashboard and Received: "NIFTY ADC TF #1: holds Long, nothing to do". */
export function decisionLineWords(line: RunDecisionLine): string {
  return `${line.label}: ${runDecisionWords(line)}${outcomeWords(line)}`
}

/** What became of the operation a run started on a message (brief ALG-8 B8): "; paused, short by ₹8,45,433.25". */
function outcomeWords(line: Pick<RunDecisionLine, 'action' | 'outcome' | 'missing' | 'detail'>): string {
  if (line.action === 'no_action' || line.outcome === 'placed') return ''
  switch (line.outcome) {
    case null:
      return '; preparing the orders'
    case 'margin_short':
      return line.missing ? `; paused, short by ${rupees(line.missing)}` : '; paused, margin short'
    case 'margin_not_checked':
      return '; paused, margin not checked'
    case 'not_placed':
      return line.detail ? `; nothing sent: ${line.detail}` : '; nothing sent'
  }
}

const HELD: Record<string, string> = { long: 'Long', short: 'Short', flat: 'nothing' }

/** What a run holds, in words: "Long", "Short", "nothing". */
export const heldWords = (held: string) => HELD[held] ?? held.replaceAll('_', ' ')

const NOT_FOLLOWED: Record<string, string> = {
  orders_pending: 'not followed, its orders are out',
  run_paused: 'not followed, paused',
  run_stopped: 'not followed, stopped',
  needs_attention: 'not followed, needs attention',
  new_orders_stopped: 'not followed, new orders are stopped',
  market_closed: 'kept for the 09:15 open',
  side_began_before_start: 'not entered, the side began before the run started',
  waiting_for_market_data: 'waits for Market Data',
  waiting_for_instrument_list: 'waits for today’s instrument list',
  waiting_for_broker_login: 'waits for the broker login',
  waiting_for_paper_money: 'waits for paper money',
  waiting_for_broker_match: 'waits for the match with the broker',
}

const SQUARE_OFF: Record<string, string> = {
  flat_signal: 'square off (Flat)',
  opposite_signal: 'square off (opposite side while new orders are stopped)',
}

/** "holds Long, nothing to do", "enter Long", "reverse to Short", "not followed, paused". */
export function runDecisionWords(line: Pick<RunDecisionLine, 'held' | 'action' | 'reason'>): string {
  if (line.action === 'no_action') {
    if (line.reason === 'same_side') return `holds ${heldWords(line.held)}, nothing to do`
    return NOT_FOLLOWED[line.reason] ?? `nothing to do (${line.reason.replaceAll('_', ' ')})`
  }
  if (line.action === 'square_off') return SQUARE_OFF[line.reason] ?? `square off (${line.reason.replaceAll('_', ' ')})`
  const m = /^(enter|reverse_to)_(long|short)$/.exec(line.action)
  if (m) return `${m[1] === 'enter' ? 'enter' : 'reverse to'} ${sideTitle(m[2]!)}`
  return line.action.replaceAll('_', ' ')
}

const ACTION_SHORT: Record<string, string> = { roll: 'roll', hedge_buy: 'buy hedge', hedge_sale: 'sell hedge', kept_message: 'match the kept message' }

/** Where a roll goes, from the engine's words "Roll to 22 Dec: …": " to 22 Dec"; empty for any other action. */
export function rollTo(action: Pick<ScheduledAction, 'kind' | 'what'>): string {
  const expiry = action.kind === 'roll' ? /^Roll to (\d{1,2} [A-Z][a-z]{2})\b/.exec(action.what)?.[1] : undefined
  return expiry ? ` to ${expiry}` : ''
}

/** The status bar's next timed action, short: "13:30 roll NIFTY ADC TF #1 to 22 Dec", "Wed 09:16 sell hedge NIFTY ADC TF #1". */
export function nextActionWords(action: ScheduledAction, today: string): string {
  const what = ACTION_SHORT[action.kind] ?? action.what.charAt(0).toLowerCase() + action.what.slice(1)
  return `${action.waits ? 'waiting: ' : `${whenWords(action.at, today)} `}${what} ${action.label}${rollTo(action)}`
}

// ---- Live runs (brief ALG-9 part 9a; approved preview live-trading/running strategies)

/** Units the broker or a run holds, signed: "+65", "−65", "0". */
export function signedUnits(units: number): string {
  if (units === 0) return '0'
  return units > 0 ? `+${fmtInt(units)}` : `−${fmtInt(-units)}`
}

/** A percent as typed: "1", "1.5" (the engine sends "1.0"). */
const percentWords = (value: string) => String(Number(value))

/** Brief ALG-23 L1, L4: the room, in %, of an order that goes out in place of a market order (the engine's
 * LAST_TRY_ROOM_PERCENT in crates/domain/src/live.rs). */
const LAST_TRY_ROOM = 2

/** The room, in %, of a live order's last try (ALG-23 L2, L3): 2%, or a Limit run's own `room` when that is larger. */
export function lastTryRoom(orderType: LiveOrdersView['order_type'], room: number): number {
  return orderType === 'limit' && room > LAST_TRY_ROOM ? room : LAST_TRY_ROOM
}

/**
 * How a live run's orders go, in a sentence (Q-22): "a limit with up to 1% room, sent again at the new best price after
 * 10 s and then once more with 2% room if not filled".
 */
export function liveOrdersSentence(live: LiveOrdersView): string {
  const wait = `${live.retry_after_secs} s`
  const last = `${lastTryRoom(live.order_type, Number(live.limit_room_percent))}% room`
  if (live.order_type === 'market') return `a limit with ${last}, sent once more if not filled in ${wait}`
  const room = `a limit with up to ${percentWords(live.limit_room_percent)}% room`
  if (live.retries_at_best === 0) return `${room}, then once more with ${last} if not filled in ${wait}`
  const times = live.retries_at_best === 1 ? '' : ` (up to ${live.retries_at_best} times)`
  return `${room}, sent again at the new best price after ${wait}${times} and then once more with ${last} if not filled`
}

/** The same, short, for Check positions: "a limit with up to 1% room, then the retries". */
export function liveOrdersShort(live: LiveOrdersView): string {
  return live.order_type === 'market' ? `a limit with ${LAST_TRY_ROOM}% room, then once more` : `a limit with up to ${percentWords(live.limit_room_percent)}% room, then the retries`
}

/** A live run's Broker match line (E6), as the line over its cards shows it. */
export function brokerMatchWords(card: RunCard, today: string): { tone: LightTone; word: string; more: string } | null {
  const line = card.broker_match
  if (card.mode !== 'live' || !line) return null
  if (card.operation)
    return { tone: 'off', word: 'Sits out while orders are out', more: 'the match leaves contracts with orders out at the broker until they finish' }
  const at = line.at ? ` · ${momentWords(line.at, today)}` : ''
  switch (line.outcome) {
    case 'matched':
      return { tone: 'ok', word: `Matches the broker${at}`, more: `checked every minute in market hours against ${card.account_name}’s positions` }
    case 'differs':
      return { tone: 'bad', word: `Differs from the broker${at}`, more: line.words.replaceAll('-', '−') }
    case 'not_read':
      return { tone: 'warn', word: `Not read${at}`, more: `${line.words}; it is read again next minute` }
    case 'waiting':
      return { tone: 'off', word: 'Not matched yet', more: line.words }
  }
}

/** The position card's light for a live run: held, waiting for fills, matching the broker or not. */
export function livePositionLamp(card: RunCard): { tone: LightTone; word: string; title: string } | null {
  if (card.mode !== 'live') return null
  if (card.positions.some((p) => p.waiting)) return { tone: 'warn', word: 'Not held until both legs fill', title: 'A position is never shown as held while its orders are out' }
  if (card.broker_match?.outcome === 'differs') return { tone: 'bad', word: 'Differs from the broker', title: card.broker_match.words }
  if (card.positions.length === 0) return { tone: 'ok', word: 'Holds nothing', title: 'No leg or hedge at the broker for this run' }
  if (card.broker_match?.outcome === 'matched') return { tone: 'ok', word: 'Matches the broker', title: 'What the broker holds matches what the run holds' }
  return { tone: 'ok', word: 'Held: both legs filled', title: 'The broker confirmed both fills' }
}

/** What a line holds, signed, in units: bought +, sold −. */
export const lineUnits = (line: Pick<PositionLine, 'side' | 'units'>) => (line.side === 'bought' ? line.units : -line.units)

/** A live line's "At the broker" figure and whether it differs from what the line holds. */
export function atTheBroker(line: PositionLine): { text: string; differs: boolean } | null {
  if (line.waiting || line.broker_units === null) return null
  return { text: signedUnits(line.broker_units), differs: line.broker_units !== lineUnits(line) }
}

/** "CE", "PE", or the contract without its instrument when two rows share an option: Check positions' square-off. */
function shareName(row: BrokerShare, rows: BrokerShare[]): string {
  const option = row.contract.split(' ').at(-1) ?? row.contract
  const twin = rows.some((o) => o !== row && o.contract.split(' ').at(-1) === option)
  return twin ? `the ${row.contract.split(' ').slice(1).join(' ')}` : `the ${option}`
}

/**
 * Check positions on a live run (E5): what squaring off sends to the broker for what it still holds for the run,
 * buy orders first: "The CE is sold at the broker: 1 lot, with the run’s live orders (a limit with up to 1% room, then
 * the retries)". `null` when the broker holds nothing for it.
 */
export function brokerSquareOffWords(rows: BrokerShare[], lotSize: number | null, live: LiveOrdersView | null): string | null {
  const held = rows.filter((r) => r.broker_units !== 0)
  if (held.length === 0) return null
  const buyBack = held.filter((r) => r.broker_units < 0)
  const sell = held.filter((r) => r.broker_units > 0)
  const names = (list: BrokerShare[]) => list.map((r) => shareName(r, held))
  const and = (list: string[]) => (list.length <= 1 ? list.join('') : `${list.slice(0, -1).join(', ')} and ${list.at(-1)}`)
  const verb = (list: string[]) => (list.length > 1 ? 'are' : 'is')
  const b = names(buyBack)
  const s = names(sell)
  const what =
    b.length && s.length ? `${and(b)} ${verb(b)} bought back first, then ${and(s)} sold` : b.length ? `${and(b)} ${verb(b)} bought back` : `${and(s)} ${verb(s)} sold`
  const lots = [...new Set(held.map((r) => Math.abs(r.broker_units)))].map((units) =>
    lotSize ? `${fmtInt(units / lotSize)} ${units / lotSize === 1 ? 'lot' : 'lots'}` : `${fmtInt(units)} units`,
  )
  const size = lots.length === 1 ? `${lots[0]}${held.length > 1 ? ' each' : ''}` : and(lots)
  const orders = live ? `, with the run’s live orders (${liveOrdersShort(live)})` : ''
  return `${what.charAt(0).toUpperCase()}${what.slice(1)} at the broker: ${size}${orders}`
}
