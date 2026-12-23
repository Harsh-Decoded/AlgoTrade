RUNNING STRATEGIES SCREEN: APPROVED PREVIEW
Version 1 | Approved 2026-12-15 by Smit (owner) | Task ALG-8 | Standard 17.0 | Decision 0031

FILES
2026-12-15_v1_preview.html: the screen's ten states.
2026-12-15_v1_dialogs_preview.html: its dialogs, Stop new orders (header), the tray, Quit, and
four more states of the screen.
Both are the clickable previews the owner approved, saved unchanged inside a page wrapper that
supplies the light-theme colours the chat gave them (only their titles and the wrapper comments
differ from the copies attached in the chat). In the chat each was shown as a widget: the same
page with the styles, icons and helpers it does not use left out and its comment lines dropped,
so it fits the chat's size limit; both render the same. Open them in a browser. Fonts load from
a public CDN and fall back to system fonts offline. Throwaway mockup code: the app does not reuse
it.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-8_STRATEGY_RUNS_PAPER_TRADING.txt with its four previews (these two,
New strategy run and Paper trading in docs/design/screens/new-strategy-run, the Dashboard in
docs/design/screens/dashboard) and PICK 1-40, on 2026-12-15 at 17:26 UTC ("Approve all (8a)").
They belong to part 8a.
States shown: Holds Long; Holds Short (reversed at 09:15); Waiting for prices (Q-17, up to 10
seconds); No prices at 10 s (the change not made, the run keeps what it holds, alert, the next
message tries again); Waiting for fills; Waiting for login; Paused: margin short; Needs attention
(the roll cut off); Signals late; P&L unknown. In the dialogs file: Pause signals, Modify, Modify:
save, Stop & square off, Check positions, Stop new orders, New orders stopped (header menu), Allow
new orders, Square off everything, Tray, Quit; and the states Stopped (max loss), No runs yet,
Loading, Database down. At 1366 x 768 and 1920 x 1080, dated Tue 15 Dec 2026, a NIFTY expiry day
(next expiry Tue 22 Dec), client account CLIENT-04 on paper. All data in them is fake (runs NIFTY
ADC TF #1, NIFTY EMA Band #1, BANKNIFTY EMA Band #1, SENSEX ADC TF #1; made-up prices, times and
decision numbers; every P&L figure is worked out from the prices shown, in whole lots).

BUILT SCREEN COMPARED WITH THIS PREVIEW
Part 8a (2026-12-15) built every state and dialog of both preview files. Compared at 1366 x 768 and 1920 x 1080 with a debug build
of the app on a throwaway database, the in-memory key store and the pretend XTS, the app's clock
moved to Tue 15 Dec 2026 from 11:10 IST (an expiry day), client account CLIENT-04 on paper, the
strategies' messages sent to the app's own receiver (screenshots and 42 preview-above-built
pairs with the ALG-8a report). The figures, times and decision numbers are the pretend XTS's and
the screenshot run's; every message of that run carries the same "since" price (24,180.55), so
the Signal card shows it for each run.
States reached the real way: "Waiting for prices" and "No prices at 10 s" by the pretend XTS
sending only spot prices for a minute, so no option had traded in the last 60 seconds; "Paused:
margin short" by a run of 1,000 lots; "Signals late" by a strategy going quiet past its alert
time; "P&L unknown" by Market Data muted; "Waiting for login" by ending the broker session;
"Stopped" by Stop & square off; "Database down" by stopping the database. Not shot, and checked
by UI tests instead: Needs attention with Check positions (RunningView.test.tsx, runWords.test.ts;
the flow end to end in runs_service.rs g1_f4_...), Loading, and the tray menu (a desktop tray is
not available in the container; src-tauri tray.rs k1_k2_... and the e2e journey's Stop new
orders). They match the preview, with these differences:
- Text is a little larger than the preview's 13 px, as on every built screen (K-31), so a few
  lines wrap.
- Banners say the same facts in more general words: they do not name the candle, the
  calculator's lots and contract ("Margin ₹... needed, ₹... available, ₹... missing. The margin
  a trade needs is more than the paper ledger has available, so no order was sent. Add paper
  money or lower the lots with Modify, then Resume: the next message is matched."). "No prices
  at 10 s" says "Not done at 11:15:10: no fresh prices within 10 seconds" (preview: "Reverse
  not done: no fresh prices by 09:15:10"), and the light beside the name says "Holds Short ·
  change not made: no fresh prices" (preview: "Holds Long · reverse not done"). The waiting for
  fills banner does not name the order it waits for.
- The Scheduled card lists the timed actions of the run's settings (09:15 kept message, 09:16
  hedge sale, 13:30 roll, 15:15 hedge buy); it does not list the fill check ("09:15:14.260 Fill
  check of the CE sale") or "Next message: the reverse is tried again". A due action that waits
  (rule D7) shows "Waiting" in place of its time.
- The event log shows an operation's own lines ("Entering Long" with the margin check, "Holds
  Long" with each leg's lots, orders and price); it has no separate message line and no "Strike
  ... chosen" line for a message that started an operation. The strike's table is kept with the
  order intent (addendum D.4) for the records screens of part 8b.
- A run holding nothing says "Holds nothing." without when it was last squared off.
- The header's TradingView light is grey ("This PC only") because the screenshot run's messages
  come from this PC: the alert address needs the owner's domain (K-32).
Fixed after the comparison: a stopped run's name is followed by when it stopped and why
("Stopped Thu 10 Dec 14:22:06 · max loss reached"); "Max loss used" keeps its label on one line
and its figures in the preview's font. Fixed before the last screenshot run: the light words in
the preview's form ("Paused · margin short", "Paused by you", "Holds Long · signals late",
"Entering Long · waiting for fills"), the banner's pause time, Holds with the entry spot, the
hedge's expiry in the schedule, the roll named after the expiry it rolls to and shown from the
day the legs are entered, max loss used as "₹0 of ₹5,00,000", an empty schedule saying "Nothing
scheduled: it holds nothing", and Quit naming the runs that hold positions.

VERSION 2: THE MARGIN CHECK'S WORDS (ALG-17)
Version 2 | Approved 2026-12-23 by Smit (owner) | Task ALG-17 | Standard 17.0 | Decision 0046

FILE
2026-12-23_v2_margin-words_preview.html: the clickable preview of a run paused at the margin check, for
the brief .agent/briefs/ALG-16-18_CALENDAR_MARGIN_POSITIONS.txt, approved 2026-12-23 at 05:29 UTC
("Approve all three"). In the chat only its changed parts were shown: the red line over the paused run
and the alert, in the old and the new words. Open it in a browser; fonts load from a public CDN and
fall back to system fonts offline. Throwaway mockup code: the app does not reuse it. All data in it is
fake.

WHAT WAS APPROVED
Only words change; the layout stays. Views: the broker refused ("The broker refused the margin check:
Request Failed (e-calculatemargin-0003). No order was sent. Resume to try again: the next message is
matched."); no answer in 3 seconds ("The broker's margin calculator did not answer within 3 seconds.
...", the same second and third sentence); today's words (0.3.5), for comparison. The alert says the
same reason and "Nothing was sent and the run is paused."

BUILT SCREEN COMPARED WITH THIS PREVIEW
2026-12-23: the words are built as shown and proven by tests (runWords.test.ts for the red line, the
engine's x5_... and c6_... tests for the reason, the event log and the alert); no screenshot was made,
because nothing else of the screen changes. Two more reasons use the same sentence: the calculator could
not be reached, and an answer the app cannot read.
