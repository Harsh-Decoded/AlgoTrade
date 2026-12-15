// The alert address and the Received tab in words (brief ALG-7 part 7b test plan): every state of the approved preview
// (docs/design/screens/tradingview-alerts), named after its rule. Sample values only (the preview's own).
import { describe, expect, it } from 'vitest'
import { brand } from '@/lib/brand'
import type { AlertAddressView } from '@/lib/engine/types'
import { addressStatus, addressView, certificateBrief, databaseLost, healthy, notSetStatus, notSetView, readyView, receivedRow } from '@/test/rows'
import {
  accountWords,
  addressBig,
  certificateStep,
  checksFreeWords,
  bodyText,
  clockHint,
  daysLeftWords,
  domainStep,
  gapWords,
  nextMessagesWords,
  portStep,
  privateKeyWords,
  provedStep,
  receivedWhy,
  receiverSignal,
  renewalLine,
  routerTarget,
  sendersNote,
  senderWord,
  sideFacts,
  tradingViewLight,
  tradingViewStep,
  validWords,
  versionBadge,
  withRenewalFailing,
  type MarketWhen,
} from './alertWords'

const TODAY = '2026-12-15'
const OPEN: MarketWhen = { today: TODAY, marketOpen: true, nextOpen: '2026-12-16T03:45:00Z' }
/** Mon 14 Dec after the close: the market opens on Tue 15 Dec at 09:15 IST. */
const CLOSED: MarketWhen = { today: '2026-12-14', marketOpen: false, nextOpen: '2026-12-15T03:45:00Z' }

const gettingView = (): AlertAddressView =>
  readyView({
    status: addressStatus({
      state: { state: 'getting' },
      light: { level: 'warn', code: 'getting', text: 'TradingView: getting the certificate for alerts.yourdomain.example' },
      getting: { kind: 'first', since: '2026-12-14T10:41:02Z' },
      certificate: null,
      last_message: null,
    }),
  })

const failedView = (over: Partial<AlertAddressView> = {}): AlertAddressView =>
  readyView({
    status: addressStatus({
      light: { level: 'error', code: 'not_working', text: 'TradingView: the alert address is not working: Let’s Encrypt could not reach it' },
      state: {
        state: 'not_working',
        problem: { kind: 'check_failed', text: 'Let’s Encrypt could not reach alerts.yourdomain.example: “Timeout during connect (likely firewall problem)”', at: '2026-12-14T10:41:48Z' },
      },
      certificate: null,
      last_message: null,
    }),
    failed_checks: 1,
    agreed: { at: '2026-12-14T10:41:01Z', terms_url: null },
    ...over,
  })

/** Fri 5 Mar 2027 10:02 IST: renewals failing since Fri 12 Feb, 9 days left. */
const renewFailing = (alerting: boolean) =>
  addressStatus({
    certificate: certificateBrief({ days_left: alerting ? 9 : 20 }),
    renewal: { since: '2027-02-12T10:42:00Z', reason: 'could not reach Let’s Encrypt from this PC (connection timed out)', next_try: '2027-03-05T10:30:00Z', alerting },
    last_message: { at: '2027-03-05T04:32:01Z', strategy: 'ADC TF', instrument: 'NIFTY', handled_us: 3000 },
  })

describe('the alert address in one word (Setup tab, rule F7)', () => {
  it('not set up: alerts come only from this PC', () => {
    expect(addressBig(notSetStatus(), CLOSED)).toEqual({ tone: 'off', word: 'Not set up', note: `Until it is, alerts reach ${brand.product} only from this PC (127.0.0.1:8442, for development tools).` })
  })
  it('saved, then getting the certificate', () => {
    expect(addressBig(readyView().status, CLOSED)).toEqual({ tone: 'off', word: 'Waiting for the certificate', note: 'Get the certificate in step 5; TradingView can send once it is in place.' })
    expect(addressBig(gettingView().status, CLOSED)).toMatchObject({ tone: 'warn', word: 'Getting the certificate' })
  })
  it('not working: why, in a sentence', () => {
    expect(addressBig(failedView().status, CLOSED)).toEqual({ tone: 'bad', word: 'Not working', note: 'No certificate yet: Let’s Encrypt could not reach the address (step 5).' })
    const port = addressStatus({ state: { state: 'not_working', problem: { kind: 'port', text: 'Port 8443 on this PC is used by another program. Close it or choose another port.' } } })
    expect(addressBig(port, OPEN).note).toBe('Port 8443 on this PC is used by another program. Close it or choose another port.')
    const expired = addressStatus({ state: { state: 'not_working', problem: { kind: 'expired', at: '2027-03-14T10:42:00Z' } } })
    expect(addressBig(expired, OPEN).note).toBe('The certificate ran out on Sun 14 Mar 2027 16:12 IST, so TradingView cannot send. Get a new one in step 5.')
  })
  it('working: the last message and how fast it was answered; Ready before the first', () => {
    expect(addressBig(addressStatus(), OPEN)).toEqual({ tone: 'ok', word: 'Working', note: 'Last message 11:24:01 IST (ADC TF, NIFTY), answered in 3 ms.' })
    expect(addressBig(addressStatus({ last_message: null }), CLOSED)).toEqual({ tone: 'ok', word: 'Ready', note: 'No message yet; messages start at 09:16 IST tomorrow.' })
    expect(addressBig(addressStatus({ last_message: null }), OPEN).note).toBe('No message yet; messages come at each finished candle while the market is open.')
  })
  it('f8 working while renewals fail: amber with when the certificate runs out', () => {
    expect(addressBig(renewFailing(true), { ...OPEN, today: '2027-03-05' })).toEqual({
      tone: 'warn',
      word: 'Working · renewal failing',
      note: 'Last message 10:02:01 IST (ADC TF, NIFTY). The certificate runs out on Sun 14 Mar 2027.',
    })
  })
})

describe('the set-up steps (rules F3, F4, F7)', () => {
  it('step 1: what the domain points to', () => {
    expect(domainStep(addressView().dns)).toEqual({ tone: 'ok', sub: 'Points to 203.0.113.24 (DNS A record). It must be your static IPv4 address; TradingView does not send to IPv6.' })
    expect(domainStep({ state: 'ipv6_only', checked_at: '2026-12-14T10:40:31Z' }).tone).toBe('bad')
    expect(domainStep({ state: 'not_found', problem: 'no such name', checked_at: '2026-12-14T10:40:31Z' }).sub).toBe(
      'Not found from this PC: no such name. Add a DNS A record to your static IPv4 address; a new record can take a while to be seen everywhere.',
    )
    expect(domainStep(null).tone).toBe('off')
  })
  it('step 2: listening, and what it answers before the certificate', () => {
    expect(portStep(addressView(), TODAY)).toMatchObject({ tone: 'ok', main: 'listening for HTTPS since 08:40:15' })
    expect(portStep(readyView(), '2026-12-14').main).toBe('listening since 16:10:30; until the certificate is in place it answers only Let’s Encrypt’s check')
    const inUse = addressView({
      status: addressStatus({ state: { state: 'not_working', problem: { kind: 'port', text: 'Port 8443 on this PC is used by another program. Close it or choose another port.' } } }),
      listening_since: null,
    })
    expect(portStep(inUse, TODAY)).toEqual({ tone: 'bad', main: 'cannot listen', sub: 'Port 8443 on this PC is used by another program. Close it or choose another port. Then press Check again.' })
  })
  it('steps 3 and 4: proved only by Let’s Encrypt’s check', () => {
    expect(provedStep(readyView(), 'router')).toEqual({ tone: 'off', sub: 'On your internet router; Let’s Encrypt’s check proves it.' })
    expect(provedStep(readyView(), 'firewall').sub).toBe(`Windows asks the first time ${brand.product} listens; allow it for your network.`)
    expect(provedStep(gettingView(), 'router')).toEqual({ tone: 'run', sub: 'Being checked by Let’s Encrypt now' })
    expect(provedStep(failedView(), 'router')).toEqual({ tone: 'warn', sub: 'Not proved: check this rule on your router' })
    expect(provedStep(failedView(), 'firewall')).toEqual({ tone: 'warn', sub: 'Not proved: check this PC’s firewall' })
    expect(provedStep(addressView(), 'router')).toEqual({ tone: 'ok', sub: 'Proved by Let’s Encrypt’s check, Mon 14 Dec 16:12' })
    expect(routerTarget('192.168.1.20', 8443)).toBe('192.168.1.20:8443')
    expect(routerTarget(null, 8443)).toBe('port 8443')
  })
  it('f4 step 5 before the certificate: Get certificate, and the Subscriber Agreement once', () => {
    expect(certificateStep(notSetView(), '2026-12-14')).toMatchObject({ tone: 'off', action: null, sub: 'From Let’s Encrypt, once the domain and port are saved.' })
    expect(certificateStep(readyView(), '2026-12-14')).toEqual({
      tone: 'off',
      main: `From Let’s Encrypt, free. ${brand.product} gets it and renews it through port 443.`,
      sub: `No email is needed: ${brand.product} itself alerts you about renewals.`,
      action: 'get',
      agreement: true,
    })
    expect(certificateStep(gettingView(), '2026-12-14')).toMatchObject({ tone: 'run', action: 'cancel', main: 'Asking Let’s Encrypt for a certificate for alerts.yourdomain.example' })
  })
  it('f4 step 5 failed: Let’s Encrypt’s own words, the checks used, and no retry on its own', () => {
    expect(certificateStep(failedView(), '2026-12-14')).toEqual({
      tone: 'bad',
      main: 'Let’s Encrypt could not reach alerts.yourdomain.example: “Timeout during connect (likely firewall problem)”',
      sub: `Check the router and firewall rules above, then try again. Let’s Encrypt allows 5 failed checks an hour for one domain (1 used); ${brand.product} does not retry on its own.`,
      action: 'get',
      agreement: false,
    })
    expect(checksFreeWords(failedView(), '2026-12-14')).toBeNull()
    expect(checksFreeWords(failedView({ failed_checks: 5, checks_free_at: '2026-12-14T11:31:48Z' }), '2026-12-14')).toBe(
      'Let’s Encrypt allows no more checks for this domain until 17:01:48 IST: 5 failed in the last hour.',
    )
  })
  it('f8 step 5 working, renewing, and renewals failing', () => {
    expect(certificateStep(addressView(), TODAY)).toEqual({
      tone: 'ok',
      main: 'Let’s Encrypt · valid until Sun 14 Mar 2027 16:12 IST',
      sub: 'Renews from Fri 12 Feb 2027, or earlier if Let’s Encrypt asks.',
      action: 'renew_quiet',
      agreement: false,
    })
    const renewing = addressView({ status: addressStatus({ getting: { kind: 'renewal', since: '2027-02-12T10:42:00Z' } }) })
    expect(certificateStep(renewing, TODAY)).toMatchObject({ tone: 'run', action: 'cancel', sub: 'The certificate in use stays until the new one is in place.' })
    expect(certificateStep(addressView({ status: renewFailing(true) }), '2027-03-05')).toEqual({
      tone: 'warn',
      main: 'Valid until Sun 14 Mar 2027 16:12 IST: 9 days left. Renewal failing since Fri 12 Feb: could not reach Let’s Encrypt from this PC (connection timed out).',
      sub: `${brand.product} retries every 6 hours (next at 16:00) and alerts once a day. Alerts keep arriving while the certificate is valid.`,
      action: 'renew',
      agreement: false,
    })
    expect(certificateStep(addressView({ status: renewFailing(false) }), '2027-03-05').sub).toBe(
      `${brand.product} retries every 6 hours (next at 16:00). Alerts keep arriving while the certificate is valid.`,
    )
  })
  it('step 6: TradingView’s first message, or when messages start', () => {
    expect(tradingViewStep(addressView(), OPEN)).toEqual({ tone: 'ok', sub: 'First message Tue 15 Dec 09:16:01 (ADC TF, NIFTY)' })
    expect(tradingViewStep(addressView({ first_message: null }), CLOSED).sub).toBe(
      'No message yet. Messages start with the 09:15 candle, at 09:16 IST tomorrow. Webhooks need two-factor sign-in on your TradingView account.',
    )
    expect(tradingViewStep(readyView(), CLOSED)).toEqual({ tone: 'off', sub: 'Webhooks need two-factor sign-in on your TradingView account.' })
  })
})

describe('the certificate and the allowed senders (rules F5, F8)', () => {
  it('the certificate card’s lines', () => {
    expect(validWords(certificateBrief())).toEqual({ main: 'Mon 14 Dec 2026 16:12 to Sun 14 Mar 2027 16:12 IST', sub: '90 days' })
    expect(renewalLine(addressStatus(), TODAY)).toEqual({ failing: false, main: 'from Fri 12 Feb 2027', sub: 'or earlier if Let’s Encrypt asks' })
    expect(renewalLine(renewFailing(true), '2027-03-05')).toEqual({ failing: true, main: 'Failing since Fri 12 Feb', sub: 'next try 16:00' })
    expect(privateKeyWords(addressView())).toBe('in this computer’s key store')
    expect(privateKeyWords(addressView({ key_store: 'memory' }))).toBe('in memory only (development setting): gone when the app closes')
    expect(accountWords(addressView().agreed)).toBe('made Mon 14 Dec 2026 16:11; Subscriber Agreement agreed then')
    expect(accountWords(null)).toBe('none yet: made with the next certificate, once you agree to the Subscriber Agreement')
  })
  it('f5 the senders’ note: dropped today, or TradingView’s four', () => {
    expect(sendersNote(addressView())).toBe(
      'Dropped today from other addresses: 41, from 7 addresses (logged once an hour per address). While a certificate is being got, Let’s Encrypt’s checks are let through for that handshake only.',
    )
    expect(sendersNote(notSetView())).toBe('TradingView’s four published addresses. While a certificate is being got, Let’s Encrypt’s checks are let through for that handshake only.')
    expect(sendersNote(notSetView({ senders_are_tradingview: false }))).toMatch(/^Changed from TradingView’s four published addresses\./)
  })
})

describe('f8 the status bar while renewals fail (approved preview)', () => {
  const line = { text: 'alert ADC TF NIFTY Long, no action' }
  it('the newest event carries the failing renewal, in amber, once fewer than 14 days are left', () => {
    expect(withRenewalFailing(line, renewFailing(true))).toEqual({ text: 'alert ADC TF NIFTY Long, no action; certificate renewal failing', tone: 'warn' })
    expect(withRenewalFailing({ text: 'alert rejected, ADC TF NIFTY wrong secret code', tone: 'bad' as const }, renewFailing(true)).tone).toBe('bad')
  })
  it('nothing added before then, without a renewal failing, or before the status has loaded', () => {
    expect(withRenewalFailing(line, renewFailing(false))).toEqual(line)
    expect(withRenewalFailing(line, addressStatus())).toEqual(line)
    expect(withRenewalFailing(line, null)).toEqual(line)
  })
})

describe('h1 the header’s TradingView light and the Dashboard’s Alert receiver signal', () => {
  it('red while the database is not reachable, whatever the address says', () => {
    expect(tradingViewLight(databaseLost, addressStatus(), null)).toEqual({ tone: 'bad', detail: 'TradingView: refusing alerts, the database is not reachable' })
    expect(receiverSignal(databaseLost, addressStatus(), TODAY)).toEqual({ word: 'Refusing alerts', tone: 'destructive', detail: 'The database is not reachable' })
  })
  it('grey this PC only, with the last alert from this PC (addendum F.3)', () => {
    expect(tradingViewLight(healthy, notSetStatus(), '2026-12-14T10:11:10Z')).toEqual({ tone: 'off', detail: 'TradingView: listening on this PC only (127.0.0.1:8442); last alert 15:41:10 IST' })
    expect(receiverSignal(healthy, notSetStatus(), TODAY)).toEqual({ word: 'This PC only', tone: 'neutral', detail: 'Listening on 127.0.0.1:8442 only' })
    expect(receiverSignal(healthy, readyView().status, TODAY).detail).toBe('Listening on 127.0.0.1:8442 only; alerts.yourdomain.example waits for its certificate')
  })
  it('the engine’s light otherwise', () => {
    expect(tradingViewLight(healthy, addressStatus(), null)).toEqual({ tone: 'ok', detail: 'TradingView: alerts arrive at alerts.yourdomain.example; last message 11:24:01 IST' })
    expect(tradingViewLight(healthy, gettingView().status, null)).toEqual({ tone: 'warn', detail: 'TradingView: getting the certificate for alerts.yourdomain.example' })
    expect(tradingViewLight(healthy, failedView().status, null)).toEqual({ tone: 'bad', detail: 'TradingView: the alert address is not working: Let’s Encrypt could not reach it' })
  })
  it('each signal state of the preview', () => {
    expect(receiverSignal(healthy, gettingView().status, TODAY)).toEqual({ word: 'Getting certificate', tone: 'warning', detail: 'Let’s Encrypt is checking the address' })
    expect(receiverSignal(healthy, failedView().status, TODAY)).toEqual({ word: 'Not working', tone: 'destructive', detail: 'Let’s Encrypt could not reach the address' })
    const quiet = addressStatus({ quiet: [{ strategy: 'EMA Band', instrument: 'BANKNIFTY', last_today: '2026-12-15T05:35:02Z' }] })
    expect(receiverSignal(healthy, quiet, TODAY)).toEqual({ word: 'Late · EMA Band BANKNIFTY', tone: 'warning', detail: 'No accepted message since 11:05:02 IST' })
    expect(receiverSignal(healthy, renewFailing(true), '2027-03-05')).toEqual({ word: 'Certificate · 9 days left', tone: 'warning', detail: 'Renewal failing since Fri 12 Feb' })
    expect(receiverSignal(healthy, renewFailing(false), '2027-03-05').word).toBe('Receiving · 10:02:01')
    expect(receiverSignal(healthy, addressStatus(), TODAY)).toEqual({ word: 'Receiving · 11:24:01', tone: 'success', detail: 'alerts.yourdomain.example; last message 11:24:01 IST' })
    expect(receiverSignal(healthy, addressStatus(), '2026-12-16')).toEqual({ word: 'Working', tone: 'success', detail: 'alerts.yourdomain.example; last message Tue 15 Dec, 11:24 IST' })
    expect(receiverSignal(healthy, addressStatus({ last_message: null }), TODAY)).toEqual({ word: 'Ready', tone: 'success', detail: 'alerts.yourdomain.example; no message yet' })
  })
})

describe('the Received tab’s words (rules C1-C10, E4)', () => {
  it('a late message says how late; the rest say why or what was decided', () => {
    const late = receivedRow({ outcome: 'ignored', reason: 'late', decision_id: null, decision: null, received_at: '2026-12-15T05:26:20.412Z', candle_end: '2026-12-15T05:15:00Z' })
    expect(receivedWhy(late)).toBe('late: 11 min 20 s after its candle ended')
    expect(receivedWhy(receivedRow())).toBe('no strategy runs yet')
    expect(receivedWhy(receivedRow({ outcome: 'ignored', reason: 'duplicate', decision_id: 400, decision: null }))).toBe('same candle as D-400')
    expect(clockHint(late)).toBe(`${brand.product} decides when a candle ends by this PC’s clock: if messages often show as early or late, check that the clock is right.`)
    expect(clockHint(receivedRow())).toBeNull()
  })
  it('the message one field to a line when it is JSON, as it came otherwise', () => {
    expect(bodyText('{"secret":"[redacted]","side":"Long"}')).toBe('{\n  "secret": "[redacted]",\n  "side": "Long"\n}')
    expect(bodyText('side=long&secret=[redacted]')).toBe('side=long&secret=[redacted]')
    expect(bodyText('"Long"')).toBe('"Long"')
    expect(bodyText('')).toBe('')
  })
  it('gaps as the checks say them', () => {
    expect(gapWords(1_100)).toBe('1.1 s')
    expect(gapWords(60_000)).toBe('1 min 0 s')
    expect(gapWords(680_000)).toBe('11 min 20 s')
    expect(gapWords(7_500_000)).toBe('2 h 5 min')
  })
  it('who sent it, the side facts and the script version', () => {
    expect(['trading_view', 'this_pc', 'other'].map((s) => senderWord(s as 'trading_view'))).toEqual(['TradingView', 'This PC', 'Allowed sender'])
    const facts = { previous_side: 'short', side_since: '2026-12-15T04:12:00Z', side_since_price: '24180.5500', script_version: '2026-12-14.1', version: { state: 'newest_copy' as const } }
    expect(sideFacts(receivedRow(), facts, TODAY)).toBe('was Short; Long since 09:42 at 24,180.55')
    expect(sideFacts(receivedRow(), { ...facts, previous_side: null, side_since: null }, TODAY)).toBeNull()
    expect(versionBadge({ state: 'newest_copy' })).toEqual({ tone: 'success', word: 'the newest copy' })
    expect(versionBadge({ state: 'differs', newest: '2026-12-15.1' })).toEqual({ tone: 'warning', word: 'not the newest copy (2026-12-15.1)' })
    expect(versionBadge({ state: 'not_checked' })).toBeNull()
  })
  it('days and the next messages', () => {
    expect([daysLeftWords(0), daysLeftWords(1), daysLeftWords(9)]).toEqual(['less than a day left', '1 day left', '9 days left'])
    expect(nextMessagesWords('2026-12-15T03:45:00Z', '2026-12-14')).toBe('at 09:16 IST tomorrow')
    expect(nextMessagesWords('2026-12-15T03:45:00Z', '2026-12-15')).toBe('at 09:16 IST today')
    expect(nextMessagesWords('2026-12-21T03:45:00Z', '2026-12-18')).toBe('at 09:16 IST on Mon 21 Dec')
  })
})
