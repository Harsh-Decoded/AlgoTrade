POSITIONS SCREEN: APPROVED PREVIEW
Version 1 | Approved 2026-12-16 by Smit (owner) | Task ALG-8 part 8b | Standard 17.0 | Decision 0032

FILE
2026-12-16_v1_preview.html: the clickable preview the owner approved, saved unchanged inside a
page wrapper that supplies the light-theme colours the chat gave it (only its title and the
wrapper comment differ from the copy attached in the chat). In the chat it was shown as a widget:
the same page with the styles, icons and helpers it does not use left out and its comment lines
dropped; both render the same. Open it in a browser. Fonts load from a public CDN and fall back
to system fonts offline. Throwaway mockup code: the app does not reuse it.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-8b_RECORDS.txt with its three previews (this one, Orders and Trades in
docs/design/screens/orders-and-trades, Trade history in docs/design/screens/trade-history) and
PICK 41-59, on 2026-12-16 at 02:53 UTC ("Approve all (8b)"). It belongs to part 8b.
States shown: Holding (two runs' legs and hedge, subtotals, the account's open P&L, the last minute
match); Reversing at the 09:15 open (a leg waiting for its fill with its fill check time, last
night's hedge "from trade 3, sold at 09:16"); P&L unknown (Market Data down, LTP as last seen with
its time); Needs attention (what the record and the paper ledger disagree on, in red, with Check
positions on Running strategies); Nothing open (Mon 7 Dec 2026); Loading; Database down. At 1366 x
768 and 1920 x 1080, dated Tue 15 Dec 2026, a NIFTY expiry day, client account CLIENT-04 on paper.
All data in it is fake (the runs and story of the approved 8a previews; made-up prices, times and
decision numbers; every P&L figure is worked out from the prices shown, in whole lots).

BUILT SCREEN COMPARED WITH THIS PREVIEW
Part 8b (2026-12-16) built every state of this preview.
Compared at 1366 x 768 and 1920 x 1080 with a debug build of the app on a throwaway database,
the in-memory key store and the pretend XTS, the app's clock moved to Tue 15 Dec 2026 from 11:05
IST (an expiry day), client account CLIENT-04 on paper, the strategies' messages sent to the
app's own receiver (screenshots and preview-above-built pairs with the ALG-8b report). The
figures, times and decision numbers are the pretend XTS's and the screenshot run's; the runs
started that morning, so their legs are on 22 Dec (on an expiry day new trades take the next
expiry).
States reached the real way: Nothing open (before any run traded); Holding (three runs holding);
Reversing (NIFTY ADC TF #1 reversing to Short while the pretend XTS sent no ask, its new legs
waiting for their fills); P&L unknown (Market Data muted); Database down (the database stopped).
Not shot, and checked by tests instead: Needs attention (crates/engine/tests/runs_service.rs
b5_..., PositionsView.test.tsx "B5: ..."), last night's hedge after a change at the 09:15 open
(paper day f1_..., PositionsView "B3, B4: ..."), a leg expiring today with its roll note
(PositionsView "B6: ..."), outside market hours and Loading (PositionsView). They match the
preview, with these differences (K-41):
- Text a little larger than the preview's 13 px, so rows are a little taller (as K-31).
- The big figures in medium weight, as on Paper trading.
- P&L unknown: each LTP as last seen with its time, but no last known total (the app keeps no
  total from before the prices stopped).
- While a run reverses, its old legs stay listed as held until their closing orders fill, and
  its new legs show as waiting; the closing order itself is on Orders (Open).
- Nothing open names the runs holding nothing, without when their last trade ended.
