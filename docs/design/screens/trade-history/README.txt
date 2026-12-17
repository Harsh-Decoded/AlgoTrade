TRADE HISTORY SCREEN: APPROVED PREVIEW
Version 1 | Approved 2026-12-16 by Smit (owner) | Task ALG-8 part 8b | Standard 17.0 | Decision 0032

FILE
2026-12-16_v1_preview.html: the clickable preview the owner approved, saved unchanged inside a
page wrapper that supplies the light-theme colours the chat gave it (only its title and the
wrapper comment differ from the copy attached in the chat). In the chat it was shown as a widget:
the same page with the styles, icons and helpers it does not use left out and its comment lines
dropped; both render the same. Open it in a browser. Fonts load from a public CDN and fall back
to system fonts offline. Throwaway mockup code: the app does not reuse it.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-8b_RECORDS.txt with its three previews (this one, Positions in
docs/design/screens/positions, Orders and Trades in docs/design/screens/orders-and-trades) and
PICK 41-59, on 2026-12-16 at 02:53 UTC ("Approve all (8b)"). It belongs to part 8b.
States shown: Finished trades (results cards per run, the trades, the total line that ties them to
the paper ledger's booked P&L); One run picked; A trade opened (its entry, rolls, hedges and exit,
each with what it booked); Roll log; The roll log's other outcomes (not rolled for want of fresh
prices, then rolled at the next message; margin short; rolls stopped); No finished trade yet (Mon
7 Dec 2026); Loading; Database down. At 1366 x 768 and 1920 x 1080, dated Tue 15 Dec 2026, client
account CLIENT-04 on paper. All data in it is fake (the runs and story of the approved 8a previews:
eight finished trades and two open ones; every figure is worked out from the prices shown and ties
to the 8a previews' figures).

BUILT SCREEN COMPARED WITH THIS PREVIEW
Part 8b (2026-12-16) built every state of this preview.
Compared at 1366 x 768 and 1920 x 1080 with a debug build of the app on a throwaway database,
the in-memory key store and the pretend XTS, the app's clock moved to Tue 15 Dec 2026 from 11:05
IST (an expiry day), client account CLIENT-04 on paper, the strategies' messages sent to the
app's own receiver (screenshots and preview-above-built pairs with the ALG-8b report). The
figures, times and decision numbers are the pretend XTS's and the screenshot run's; the runs
started that morning, so their legs are on 22 Dec (on an expiry day new trades take the next
expiry).
States reached the real way: No finished trade yet (before any trade ended); Finished trades
(three trades of two runs, with the total line tied to the paper ledger); One run picked (its
card marked, the total line the run's own); A trade opened (its entry and exit with what each
leg booked); the Roll log tab (empty: no run held an expiring contract that day); Database down.
Not shot, and checked by tests instead: roll log rows and their outcomes (paper day
sample_expiry_week_... in crates/engine/tests/paper_days.rs, TradeHistoryView.test.tsx "the roll
log: ..." and "the roll log's other outcomes ..."), a trade with hedges and a roll in its detail
(paper day sample_expiry_week_..., historyWords.test.ts), an entry that never held and lines of no
trade (TradeHistoryView, crates/domain/src/trades.rs e3_...), a total that does not add up, and
Loading. They match the preview, with these differences (K-41):
- Text a little larger than the preview's 13 px, so rows are a little taller (as K-31).
- The run, side, result and date pickers are the design system's select, grey-filled.
- An opened trade's row is grey (the design system's expanded row; preview: blue).
- Shorter words: "Max loss" (preview "Max loss reached (₹1,00,000)"); "Reversed to Short"
  without "at the open"; a roll's "Rolled" line without the time held; a hedge line without
  "about 3% below spot"; the entry line without its candle.
- With a side or result filter the total line is hidden (it is about every trade).

VERSION 2: LIVE ROWS | Approved 2026-12-17 by Smit (owner) | Task ALG-9 part 9b | Decision 0039
FILE
2026-12-17_v2_live-rows_preview.html: the clickable preview the owner approved on 2026-12-17 at
13:54 UTC ("Approve all (http first, then 9b)") with the brief
.agent/briefs/ALG-9b_ALG-11_LIVE_RECORDS_AND_HTTP_ADDRESSES.txt (rules A to E, PICK 118 to 136),
saved unchanged as the full page; in the chat it was shown as a widget with its unused styles and
icons left out, and both render the same. Open it in a browser; fonts load from a public CDN and
fall back to system fonts offline. Throwaway mockup code: the app does not reuse it.
WHAT WAS APPROVED
Views: finished trades with all modes (results per run with each mode, LIVE and PAPER totals and
tie lines, never added); live only; a live trade opened (each order's type, price, try, the
broker's order and trade numbers); the roll log; live roll outcomes (examples: rolled, and "Not
completed: an order failed").
Sample: Thu 17 Dec 2026, client account CLIENT-04, the stories of the 8b and 9a previews: NIFTY ADC
TF #1 and NIFTY EMA Band #1 on paper, NIFTY ADC TF #2 live with 1 lot from 09:58 (NIFTY lot 65,
tick 0.05). All data in it is fake, and every figure is checked by a script with the previews'
sources in the owner's project files (design/ALG-9b/src/story9b.py). The loading, empty and
database-down states stay as in version 1.
AS BUILT (2026-12-17, ALG-9 part 9b)
Part 9b built every view of this preview: finished trades with all modes and the Mode filter
(results per run with each mode, LIVE and PAPER totals and tie lines, never added), live only, a
live trade opened (each order's type, price and try, the broker's order and trade numbers), the
roll log with each mode, and live roll outcomes. Checked by tests (TradeHistoryView.test.tsx,
historyWords.test.ts, crates/engine/tests/live_records.rs); no screenshots (the owner's word of
2026-12-16). Differences:
- The tie line leaves out a "booked inside" part that is zero and keeps 8b's "(hedges and rolls so
  far)".
- The entry line and the results "now" keep 8b's words; every live order shows its try, the first
  one too.
- The roll summary says "from {date}"; the range hint and its buttons read "This paper period" and
  "Since going live".
- A trade without a hedge has no Hedge line, and its last line says "no hedge".
- A roll's "to" cell shows the new strike; a failed live roll's words follow the order's state:
  the broker's words for a rejection, "not filled after try 3 of 3", "not at the broker by its
  tag", "was not sent".
- A failed live roll whose closing order failed says "the run needs attention" (preview "the run
  paused"): part 9a's rule C6 makes a run need attention when a closing order fails; a failed
  opening order still says "the run paused".
