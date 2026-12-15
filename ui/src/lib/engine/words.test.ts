import { describe, expect, it } from 'vitest'
import { accepted, receipt } from '@/test/rows'
import { decisionRef, eventLine, reasonWords, resultOf, sideWord } from './words'

describe('sideWord', () => {
  it('names the three sides in the plan’s words and keeps anything else as sent', () => {
    expect(sideWord('long')).toBe('Long')
    expect(sideWord(' SHORT ')).toBe('Short')
    expect(sideWord('Flat')).toBe('Flat')
    expect(sideWord('up')).toBe('up')
    expect(sideWord(null)).toBeNull()
  })
})

describe('reasonWords', () => {
  const why = (reason: string, decision_id: number | null = null) => reasonWords({ reason, decision_id })
  it('names the alert a duplicate or older candle refers to', () => {
    expect(decisionRef(1044)).toBe('D-1044')
    expect(why('duplicate', 1044)).toBe('same candle as D-1044')
    expect(why('older_candle', 1044)).toBe('older candle than D-1044')
    expect(why('older_candle')).toBe('older candle')
  })
  it('says why a request was rejected, field by field', () => {
    expect(why('wrong_secret')).toBe('wrong secret code')
    expect(why('unknown_strategy')).toBe('unknown strategy')
    expect(why('invalid_json')).toBe('not JSON')
    expect(why('body_too_large')).toBe('body over 4 KB')
    expect(why('missing_candle_time')).toBe('no candle time')
    expect(why('missing_secret')).toBe('no secret code')
    expect(why('invalid_side')).toBe('bad side')
    expect(why('something_new')).toBe('something new')
  })
  it('words the checks of strategies and their alert rows (brief ALG-7 rules C3 to C7)', () => {
    expect(why('retired_strategy')).toBe('retired strategy')
    expect(why('no_secret_code')).toBe('secret code not on this PC')
    expect(why('side_not_sent')).toBe('side not sent')
    expect(why('not_mapped')).toBe('not mapped')
    expect(why('not_on_candles')).toBe('not on the strategy’s candles')
    expect(why('candle_not_finished')).toBe('candle not finished')
    expect(why('late')).toBe('late')
    expect(why('missing_script_version')).toBe('no script version')
    expect(why('invalid_script_version')).toBe('bad script version')
    expect(why('missing_side_since')).toBe('no side since')
    expect(why('invalid_side_since_price')).toBe('bad side since price')
    expect(why('missing_previous_side')).toBe('no previous side')
  })
})

describe('resultOf and eventLine', () => {
  it('shows an accepted alert as pending until its decision arrives, then as the decision', () => {
    const pending = accepted({ decision: null })
    expect(resultOf(pending)).toEqual({ badge: 'Accepted', tone: 'neutral', why: 'decision pending' })
    expect(eventLine(pending)).toBe('alert DEMO NIFTY Long, deciding')
    const decided = accepted()
    expect(resultOf(decided)).toEqual({ badge: 'No action', tone: 'neutral', why: 'no strategy runs yet' })
    expect(eventLine(decided)).toBe('alert DEMO NIFTY Long, no action')
  })
  it('shows ignored as a warning and rejected as destructive, with the reason', () => {
    const duplicate = receipt({ outcome: 'ignored', reason: 'duplicate', decision_id: 7 })
    expect(resultOf(duplicate)).toEqual({ badge: 'Ignored', tone: 'warning', why: 'same candle as D-7' })
    expect(eventLine(duplicate)).toBe('alert ignored, same candle again')
    const wrong = receipt({ outcome: 'rejected', reason: 'wrong_secret' })
    expect(resultOf(wrong)).toEqual({ badge: 'Rejected', tone: 'destructive', why: 'wrong secret code' })
    expect(eventLine(wrong)).toBe('alert rejected, wrong secret code')
  })
  it('names the strategy and instrument a rejected alert named', () => {
    expect(eventLine(receipt({ outcome: 'rejected', reason: 'not_mapped', strategy: 'ADC TF', instrument: 'BANKNIFTY' }))).toBe('alert rejected, ADC TF BANKNIFTY not mapped')
    expect(eventLine(receipt({ outcome: 'rejected', reason: 'wrong_secret', strategy: 'ADC TF', instrument: null }))).toBe('alert rejected, ADC TF wrong secret code')
  })
})
