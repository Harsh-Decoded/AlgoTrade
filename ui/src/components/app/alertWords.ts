// The alert address and the Received tab in words (brief ALG-7 part 7b, approved preview
// docs/design/screens/tradingview-alerts): the alert address in one word with its note, the six set-up steps, the
// certificate, the allowed senders' note, the header's TradingView light (rule H1) and the Dashboard's Alert receiver
// signal, and the Received tab's rows and details. Pure, unit-tested.
import type { Tone } from '@/components/app/badges'
import type { LightTone } from '@/components/app/lights'
import { lightTone } from '@/components/app/marketWords'
import { dayAfter } from '@/components/app/strategyWords'
import { brand } from '@/lib/brand'
import type {
  AddressProblem,
  AlertAddressStatus,
  AlertAddressView,
  CertificateBrief,
  DnsCheck,
  Health,
  MessageBrief,
  MessageFacts,
  ReceivedRow,
  SenderKind,
  VersionState,
} from '@/lib/engine/types'
import { hostPort, resultOf, sideWord } from '@/lib/engine/words'
import { fmtClock, fmtDate, fmtDayTime, fmtHm, fmtInt, fmtMicros, fmtPrice, fmtShortDate, fmtTime, istDay, toMs } from '@/lib/format'

const MINUTE_MS = 60_000

/** "Mon 14 Dec 2026 16:12": a certificate's dates, next to words that say IST. */
export const dateMinute = (at: string) => `${fmtDate(istDay(at))} ${fmtHm(at)}`
/** "Mon 14 Dec 16:12": a moment of the last weeks. */
export const shortDateMinute = (at: string) => `${fmtShortDate(istDay(at))} ${fmtHm(at)}`
/** "Fri 12 Feb": a day of the coming or last weeks. */
const shortDay = (at: string) => fmtShortDate(istDay(at))

/** "11:24:01 IST" today, else "Mon 14 Dec, 15:30 IST". */
export const clockOrDay = (at: string, today: string) => (istDay(at) === today ? fmtClock(at) : fmtDayTime(at))
/** "08:40:15" today, else "Mon 14 Dec 08:40" (next to words that say IST, or none needed). */
const timeOrDay = (at: string, today: string) => (istDay(at) === today ? fmtTime(at) : shortDateMinute(at))
/** A planned time: "16:00" today, else "Mon 14 Dec 16:00". */
const minuteOrDay = (at: string, today: string) => (istDay(at) === today ? fmtHm(at) : shortDateMinute(at))

/** " (ADC TF, NIFTY)", or nothing when the message named neither. */
function about(message: Pick<MessageBrief, 'strategy' | 'instrument'>): string {
  const parts = [message.strategy, message.instrument].filter(Boolean)
  return parts.length ? ` (${parts.join(', ')})` : ''
}

/** A sentence ends with one full stop. */
const sentence = (text: string) => (/[.!?]$/.test(text.trim()) ? text.trim() : `${text.trim()}.`)

/** "9 days left", "1 day left", "less than a day left". */
export function daysLeftWords(days: number): string {
  if (days <= 0) return 'less than a day left'
  return days === 1 ? '1 day left' : `${days} days left`
}

/** When the market's next messages come: "at 09:16 IST tomorrow" (the 09:15 one-minute candle's message). */
export function nextMessagesWords(nextOpen: string, today: string): string {
  const day = istDay(nextOpen)
  const when = day === today ? 'today' : day === dayAfter(today) ? 'tomorrow' : `on ${fmtShortDate(day)}`
  return `at ${fmtHm(toMs(nextOpen) + MINUTE_MS)} IST ${when}`
}

/** What the market's clock says about the next message. */
export type MarketWhen = { today: string; marketOpen: boolean; nextOpen: string }

/** The alert address in one word on its tone, and the line under the address. */
export type Big = { tone: LightTone; word: string; note: string }

/** Why it does not work, as the line under the address says it. */
function problemNote(problem: AddressProblem): string {
  switch (problem.kind) {
    case 'port':
      return sentence(problem.text)
    case 'check_failed':
      return 'No certificate yet: Let’s Encrypt could not reach the address (step 5).'
    case 'no_certificate':
      return `No certificate yet (step 5). ${sentence(problem.text)}`
    case 'expired':
      return `The certificate ran out on ${dateMinute(problem.at)} IST, so TradingView cannot send. Get a new one in step 5.`
    case 'not_yet_valid':
      return `The certificate is valid only from ${dateMinute(problem.from)} IST: this PC’s clock is behind.`
    case 'key_missing':
      return 'The certificate’s private key is not in this computer’s key store. Get a new certificate in step 5.'
  }
}

/** The approved preview's states of the address card: Not set up, Waiting for the certificate, Getting, Not working, Ready, Working. */
export function addressBig(status: AlertAddressStatus, when: MarketWhen): Big {
  const s = status
  switch (s.state.state) {
    case 'not_set':
      return { tone: 'off', word: 'Not set up', note: `Until it is, alerts reach ${brand.product} only from this PC (${s.local_receiver}, for development tools).` }
    case 'ready':
      return { tone: 'off', word: 'Waiting for the certificate', note: 'Get the certificate in step 5; TradingView can send once it is in place.' }
    case 'getting':
      return { tone: 'warn', word: 'Getting the certificate', note: 'TradingView can send once the certificate is in place.' }
    case 'not_working':
      return { tone: 'bad', word: 'Not working', note: problemNote(s.state.problem) }
    case 'working': {
      const last = s.last_message
      if (s.renewal) {
        const lead = last ? `Last message ${clockOrDay(last.at, when.today)}${about(last)}.` : 'No message yet.'
        const end = s.certificate ? ` The certificate runs out on ${fmtDate(istDay(s.certificate.not_after))}.` : ''
        return { tone: 'warn', word: 'Working · renewal failing', note: lead + end }
      }
      if (!last) {
        const next = when.marketOpen ? 'messages come at each finished candle while the market is open' : `messages start ${nextMessagesWords(when.nextOpen, when.today)}`
        return { tone: 'ok', word: 'Ready', note: `No message yet; ${next}.` }
      }
      return { tone: 'ok', word: 'Working', note: `Last message ${clockOrDay(last.at, when.today)}${about(last)}, answered in ${fmtMicros(last.handled_us)}.` }
    }
  }
}

/** A set-up step's mark: done, attention, failed, not yet, or under way (a spinner). */
export type StepTone = LightTone | 'run'

export type StepWords = { tone: StepTone; sub: string }

/** Step 1, once saved: what the domain points to (rule F7). */
export function domainStep(dns: DnsCheck | null): StepWords {
  if (!dns) return { tone: 'off', sub: 'Not looked up yet. It needs a DNS A record to your static IPv4 address; TradingView does not send to IPv6.' }
  switch (dns.state) {
    case 'points_to': {
      const records = dns.addresses.length === 1 ? 'DNS A record' : 'DNS A records'
      return { tone: 'ok', sub: `Points to ${dns.addresses.join(', ')} (${records}). It must be your static IPv4 address; TradingView does not send to IPv6.` }
    }
    case 'ipv6_only':
      return { tone: 'bad', sub: 'It has IPv6 addresses only, and TradingView does not send to IPv6. Add a DNS A record to your static IPv4 address.' }
    case 'not_found':
      return {
        tone: 'warn',
        sub: `Not found from this PC: ${dns.problem}. Add a DNS A record to your static IPv4 address; a new record can take a while to be seen everywhere.`,
      }
  }
}

/** Step 2, once saved: the port on this PC (rule F3); `main` follows the port number. */
export function portStep(view: AlertAddressView, today: string): StepWords & { main: string } {
  const s = view.status
  if (s.state.state === 'not_working' && s.state.problem.kind === 'port')
    return { tone: 'bad', main: 'cannot listen', sub: `${sentence(s.state.problem.text)} Then press Check again.` }
  const sub = 'TradingView sends only to port 443 (or 80, which would carry the secret codes unencrypted), so the public port is 443.'
  if (!view.listening_since) return { tone: 'off', main: 'not listening', sub }
  const since = timeOrDay(view.listening_since, today)
  if (s.state.state === 'working') return { tone: 'ok', main: `listening for HTTPS since ${since}`, sub }
  return { tone: 'ok', main: `listening since ${since}; until the certificate is in place it answers only Let’s Encrypt’s check`, sub }
}

/** Steps 3 and 4: the router's forwarding and this PC's firewall, which only Let's Encrypt's check can prove. */
export function provedStep(view: AlertAddressView, which: 'router' | 'firewall'): StepWords {
  const s = view.status
  if (s.getting) return { tone: 'run', sub: 'Being checked by Let’s Encrypt now' }
  if (s.state.state === 'not_working' && s.state.problem.kind === 'check_failed')
    return { tone: 'warn', sub: which === 'router' ? 'Not proved: check this rule on your router' : 'Not proved: check this PC’s firewall' }
  if (view.proved_at) return { tone: 'ok', sub: `Proved by Let’s Encrypt’s check, ${shortDateMinute(view.proved_at)}` }
  return {
    tone: 'off',
    sub: which === 'router' ? 'On your internet router; Let’s Encrypt’s check proves it.' : `Windows asks the first time ${brand.product} listens; allow it for your network.`,
  }
}

/** Step 5's button: Get certificate, Cancel, Renew now (outlined while renewals fail, plain otherwise) or none. */
export type CertificateAction = 'get' | 'cancel' | 'renew' | 'renew_quiet' | null

export type CertificateStep = StepWords & {
  main: string
  action: CertificateAction
  /** the Subscriber Agreement box shows: no Let's Encrypt account yet (rule F4) */
  agreement: boolean
}

/** Step 5: the certificate (rules F4 and F8). */
export function certificateStep(view: AlertAddressView, today: string): CertificateStep {
  const s = view.status
  const agreement = view.agreed === null
  const get = (main: string, sub: string, tone: StepTone = 'bad'): CertificateStep => ({ tone, main, sub, action: 'get', agreement })
  const noRetry = `${brand.product} does not retry on its own.`
  switch (s.state.state) {
    case 'not_set':
      return { tone: 'off', main: '', sub: 'From Let’s Encrypt, once the domain and port are saved.', action: null, agreement: false }
    case 'ready':
      return get(`From Let’s Encrypt, free. ${brand.product} gets it and renews it through port 443.`, `No email is needed: ${brand.product} itself alerts you about renewals.`, 'off')
    case 'getting':
      return {
        tone: 'run',
        main: `Asking Let’s Encrypt for a certificate for ${s.domain ?? 'the alert domain'}`,
        sub: 'Let’s Encrypt now connects to it on port 443 from several places to check that it reaches this PC. Usually under a minute.',
        action: 'cancel',
        agreement: false,
      }
    case 'not_working': {
      const p = s.state.problem
      switch (p.kind) {
        case 'port':
          return { tone: 'off', main: 'Waits for the port on this PC (step 2).', sub: 'Let’s Encrypt’s check needs this PC to listen on the port.', action: null, agreement: false }
        case 'check_failed':
          return get(
            p.text,
            `Check the router and firewall rules above, then try again. Let’s Encrypt allows 5 failed checks an hour for one domain (${view.failed_checks} used); ${noRetry}`,
          )
        case 'no_certificate':
          return get(sentence(p.text), `${noRetry} Press Get certificate to try again.`)
        case 'expired':
          return get(`Ran out on ${dateMinute(p.at)} IST.`, 'Renewals failed until it ran out. Get a new one; TradingView can send once it is in place.')
        case 'not_yet_valid':
          return {
            tone: 'bad',
            main: `Valid only from ${dateMinute(p.from)} IST: this PC’s clock is behind.`,
            sub: 'Set this PC’s clock right; the certificate works from that time.',
            action: null,
            agreement: false,
          }
        case 'key_missing':
          return get('Its private key is not in this computer’s key store.', 'A key store that keeps keys in memory only forgets them when the app closes. Get a new certificate.')
      }
      break
    }
    case 'working': {
      const c = s.certificate
      if (!c) break
      if (s.getting)
        return {
          tone: 'run',
          main: `Renewing: asking Let’s Encrypt for a new certificate for ${c.domain}`,
          sub: 'The certificate in use stays until the new one is in place.',
          action: 'cancel',
          agreement: false,
        }
      if (s.renewal) {
        const r = s.renewal
        const next = r.next_try ? ` (next at ${minuteOrDay(r.next_try, today)})` : ''
        return {
          tone: 'warn',
          main: `Valid until ${dateMinute(c.not_after)} IST: ${daysLeftWords(c.days_left)}. Renewal failing since ${shortDay(r.since)}: ${sentence(r.reason)}`,
          sub: `${brand.product} retries every 6 hours${next}${r.alerting ? ' and alerts once a day' : ''}. Alerts keep arriving while the certificate is valid.`,
          action: 'renew',
          agreement: false,
        }
      }
      return {
        tone: 'ok',
        main: `${c.issuer} · valid until ${dateMinute(c.not_after)} IST`,
        sub: `Renews from ${fmtDate(istDay(c.renew_from))}, or earlier if Let’s Encrypt asks.`,
        action: 'renew_quiet',
        agreement: false,
      }
    }
  }
  return { tone: 'off', main: '', sub: '', action: null, agreement: false }
}

/** Steps 3 and 4: where the router sends public port 443, "192.168.1.20:8443", or "port 8443" when this PC's address on its network is not known. */
export const routerTarget = (lan: string | null, port: number) => (lan ? `${lan}:${port}` : `port ${port}`)

/** Step 5 while Let's Encrypt allows no more checks for the domain: when it does again. */
export function checksFreeWords(view: Pick<AlertAddressView, 'checks_free_at'>, today: string): string | null {
  if (!view.checks_free_at) return null
  return `Let’s Encrypt allows no more checks for this domain until ${clockOrDay(view.checks_free_at, today)}: 5 failed in the last hour.`
}

/** Step 6: TradingView's first message proves the rest. */
export function tradingViewStep(view: AlertAddressView, when: MarketWhen): StepWords {
  const twoFactor = 'Webhooks need two-factor sign-in on your TradingView account.'
  if (view.status.state.state !== 'working') return { tone: 'off', sub: twoFactor }
  const first = view.first_message
  if (!first) {
    const next = when.marketOpen
      ? 'Messages come at each finished candle while the market is open.'
      : `Messages start with the ${fmtHm(when.nextOpen)} candle, ${nextMessagesWords(when.nextOpen, when.today)}.`
    return { tone: 'off', sub: `No message yet. ${next} ${twoFactor}` }
  }
  return { tone: 'ok', sub: `First message ${shortDay(first.at)} ${fmtTime(first.at)}${about(first)}` }
}

/** The line under the allowed senders. */
export function sendersNote(view: Pick<AlertAddressView, 'dropped_today' | 'senders_are_tradingview'>): string {
  const d = view.dropped_today
  const lead =
    d.total > 0
      ? `Dropped today from other addresses: ${fmtInt(d.total)}, from ${d.addresses === 1 ? '1 address' : `${fmtInt(d.addresses)} addresses`} (logged once an hour per address).`
      : view.senders_are_tradingview
        ? 'TradingView’s four published addresses.'
        : 'Changed from TradingView’s four published addresses.'
  return `${lead} While a certificate is being got, Let’s Encrypt’s checks are let through for that handshake only.`
}

/** The certificate card's Valid line: its dates, and how many days it lasts. */
export function validWords(c: Pick<CertificateBrief, 'not_before' | 'not_after' | 'length_days'>): { main: string; sub: string } {
  return { main: `${dateMinute(c.not_before)} to ${dateMinute(c.not_after)} IST`, sub: c.length_days === 1 ? '1 day' : `${c.length_days} days` }
}

/** The certificate card's Renewal line (rule F8): failing since when and the next try, or when it renews. */
export function renewalLine(status: Pick<AlertAddressStatus, 'certificate' | 'renewal' | 'getting'>, today: string): { failing: boolean; main: string; sub: string } {
  if (status.getting?.kind === 'renewal') return { failing: false, main: 'Renewing now', sub: 'the certificate in use stays until the new one is in place' }
  const r = status.renewal
  if (r) return { failing: true, main: `Failing since ${shortDay(r.since)}`, sub: r.next_try ? `next try ${minuteOrDay(r.next_try, today)}` : '' }
  const c = status.certificate
  if (!c) return { failing: false, main: '', sub: '' }
  return { failing: false, main: `from ${fmtDate(istDay(c.renew_from))}`, sub: 'or earlier if Let’s Encrypt asks' }
}

/** The certificate card's Private key line. */
export function privateKeyWords(view: Pick<AlertAddressView, 'status' | 'key_store'>): string {
  const s = view.status
  if (s.state.state === 'not_working' && s.state.problem.kind === 'key_missing') return 'not in this computer’s key store'
  return view.key_store === 'memory' ? 'in memory only (development setting): gone when the app closes' : 'in this computer’s key store'
}

/** The certificate card's Let's Encrypt account line. */
export function accountWords(agreed: AlertAddressView['agreed']): string {
  return agreed ? `made ${dateMinute(agreed.at)}; Subscriber Agreement agreed then` : 'none yet: made with the next certificate, once you agree to the Subscriber Agreement'
}

/** The words of a problem in a few, for the Dashboard signal's detail. */
function problemShort(problem: AddressProblem, port: number | null): string {
  switch (problem.kind) {
    case 'port':
      return port === null ? 'Its port on this PC cannot be used' : `Port ${port} on this PC cannot be used`
    case 'check_failed':
      return 'Let’s Encrypt could not reach the address'
    case 'no_certificate':
      return 'No certificate yet'
    case 'expired':
      return `The certificate ran out on ${shortDay(problem.at)}`
    case 'not_yet_valid':
      return 'The certificate is not valid yet: check this PC’s clock'
    case 'key_missing':
      return 'The certificate’s private key is not in the key store'
  }
}

/**
 * The header's TradingView light (rule H1, PICK 26): red while the database is not reachable (alerts are refused),
 * else the engine's light; while only this PC can send, with the last alert's time (addendum F.3).
 */
export function tradingViewLight(health: Health | null, status: AlertAddressStatus | null, lastAlertAt: string | null): { tone: LightTone; detail: string } {
  if (!health) return { tone: 'off', detail: 'TradingView: starting' }
  if (health.receiver === 'refusing') return { tone: 'bad', detail: 'TradingView: refusing alerts, the database is not reachable' }
  const last = `last alert ${lastAlertAt ? fmtClock(lastAlertAt) : 'none'}`
  if (!status) return { tone: 'off', detail: `TradingView: listening on this PC only (${hostPort(health.receiver_address)}); ${last}` }
  if (status.light.code === 'this_pc_only') return { tone: 'off', detail: `${status.light.text}; ${last}` }
  return { tone: lightTone(status.light.level), detail: status.light.text }
}

/**
 * The status bar's newest event while renewals fail with fewer than 14 days left (rule F8, approved preview): the line
 * carries that after the event, in amber unless the event is already red.
 */
export function withRenewalFailing<L extends { text: string; tone?: 'warn' | 'bad' }>(line: L, status: Pick<AlertAddressStatus, 'renewal'> | null): L {
  if (!status?.renewal?.alerting) return line
  return { ...line, text: `${line.text}; certificate renewal failing`, tone: line.tone ?? 'warn' }
}

/** A Dashboard signal: its word on its tone, and the detail on hover. */
export type Signal = { word: string; tone: Tone; detail: string }

/** The Dashboard's Alert receiver signal in each state of the approved preview. */
export function receiverSignal(health: Health, status: AlertAddressStatus | null, today: string): Signal {
  if (health.receiver === 'refusing') return { word: 'Refusing alerts', tone: 'destructive', detail: 'The database is not reachable' }
  const local = `Listening on ${hostPort(health.receiver_address)} only`
  if (!status) return { word: 'This PC only', tone: 'neutral', detail: local }
  switch (status.state.state) {
    case 'not_set':
      return { word: 'This PC only', tone: 'neutral', detail: local }
    case 'ready':
      return { word: 'This PC only', tone: 'neutral', detail: `${local}; ${status.domain ?? 'the alert address'} waits for its certificate` }
    case 'getting':
      return { word: 'Getting certificate', tone: 'warning', detail: 'Let’s Encrypt is checking the address' }
    case 'not_working':
      return { word: 'Not working', tone: 'destructive', detail: problemShort(status.state.problem, status.port) }
    case 'working': {
      const quiet = status.quiet[0]
      if (quiet)
        return {
          word: `Late · ${quiet.strategy} ${quiet.instrument}`,
          tone: 'warning',
          detail: quiet.last_today ? `No accepted message since ${fmtClock(quiet.last_today)}` : 'No accepted message since the open',
        }
      if (status.renewal?.alerting && status.certificate)
        return { word: `Certificate · ${daysLeftWords(status.certificate.days_left)}`, tone: 'warning', detail: `Renewal failing since ${shortDay(status.renewal.since)}` }
      const last = status.last_message
      const domain = status.domain ?? 'the alert address'
      if (!last) return { word: 'Ready', tone: 'success', detail: `${domain}; no message yet` }
      if (istDay(last.at) !== today) return { word: 'Working', tone: 'success', detail: `${domain}; last message ${fmtDayTime(last.at)}` }
      return { word: `Receiving · ${fmtTime(last.at)}`, tone: 'success', detail: `${domain}; last message ${fmtClock(last.at)}` }
    }
  }
}

/** A time gap, as the checks say it: "1.1 s", "1 min 0 s", "11 min 20 s", "2 h 5 min". */
export function gapWords(ms: number): string {
  const tenths = Math.round(Math.max(0, ms) / 100)
  if (tenths < 600) return `${(tenths / 10).toFixed(1)} s`
  const secs = Math.round(ms / 1000)
  if (secs < 3600) return `${Math.floor(secs / 60)} min ${secs % 60} s`
  const mins = Math.round(ms / MINUTE_MS)
  return `${Math.floor(mins / 60)} h ${mins % 60} min`
}

/** The Received tab's Why: why a message was not followed (a late one says how late), or what its decision was. */
export function receivedWhy(row: ReceivedRow): string {
  if (row.outcome === 'ignored' && row.reason === 'late' && row.candle_end) return `late: ${gapWords(toMs(row.received_at) - toMs(row.candle_end))} after its candle ended`
  return resultOf(row).why
}

/**
 * The message as the details show it: a JSON object or array laid out one field to a line (the engine keeps it compact,
 * fields in order, the secret code's value replaced); anything else, such as a message that is not JSON, as it came.
 */
export function bodyText(body: string): string {
  try {
    const parsed: unknown = JSON.parse(body)
    return typeof parsed === 'object' && parsed !== null ? JSON.stringify(parsed, null, 2) : body
  } catch {
    return body
  }
}

/** Under a message counted early or late: the app decides when a candle ends by this PC's clock (K-30). */
export function clockHint(row: Pick<ReceivedRow, 'outcome' | 'reason'>): string | null {
  if (row.outcome !== 'ignored' || (row.reason !== 'late' && row.reason !== 'candle_not_finished')) return null
  return `${brand.product} decides when a candle ends by this PC’s clock: if messages often show as early or late, check that the clock is right.`
}

/** Who sent a message, in words. */
export const senderWord = (sender: SenderKind): string => ({ trading_view: 'TradingView', this_pc: 'This PC', other: 'Allowed sender' })[sender]

/** The details' Script version badge (rule E4); none when it is not checked. */
export function versionBadge(version: VersionState): { tone: Tone; word: string } | null {
  switch (version.state) {
    case 'newest_copy':
      return { tone: 'success', word: 'the newest copy' }
    case 'differs':
      return { tone: 'warning', word: `not the newest copy (${version.newest})` }
    case 'no_copy':
      return { tone: 'neutral', word: 'no script copy saved' }
    case 'not_checked':
      return null
  }
}

/** The details' Side line after the side: "was Short; Long since 09:42 at 24,180.55". */
export function sideFacts(row: Pick<ReceivedRow, 'side'>, facts: MessageFacts, today: string): string | null {
  const parts: string[] = []
  const previous = sideWord(facts.previous_side)
  if (previous) parts.push(`was ${previous}`)
  if (facts.side_since) {
    const since = istDay(facts.side_since) === today ? fmtHm(facts.side_since) : shortDateMinute(facts.side_since)
    const price = facts.side_since_price ? ` at ${fmtPrice(facts.side_since_price)}` : ''
    parts.push(`${sideWord(row.side) ?? 'this side'} since ${since}${price}`)
  }
  return parts.length ? parts.join('; ') : null
}
