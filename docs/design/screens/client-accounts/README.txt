CLIENT ACCOUNTS SCREEN: APPROVED PREVIEW
Version 1 | Approved 2026-12-15 by Smit (owner) | Task ALG-6 | Standard 17.0 | Decision 0028

FILE
2026-12-15_v1_preview.html: the clickable in-chat preview the owner approved, saved
unchanged inside a page wrapper that supplies the light-theme colours the chat gave it.
Open it in a browser. Fonts load from a public CDN and fall back to system fonts offline.
Throwaway mockup code: the app does not reuse it.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-6_CLIENT_ACCOUNT_BROKER_LOGIN.txt with its two previews (this one
and docs/design/screens/interactive-api) and PICK 1-14, on 2026-12-15 at 04:27 UTC ("Approve
all"). This preview belongs to part 6a.
States shown: Logged in, No account yet, Add account, Login window, Dealer key, Login finished,
Login refused, Login cancelled, Log in needed, Header picker, Account menu, Edit, Unlink; at
1366 x 768 and 1920 x 1080. The first set-up states are dated Mon 14 Dec 2026 after the close,
the daily ones Tue 15 Dec 2026. All data in it is fake (accounts CLIENT-04 and CLIENT-07,
client codes DEMO412 and DEMO733, server https://xts.examplebroker.in).
The login window is drawn as its frame only: the broker's own page is theirs and is not drawn.

BUILT SCREEN COMPARED WITH THIS PREVIEW
Part 6a (2026-12-15) built every state of this preview. Compared at 1366 x 768 and 1920 x 1080
against the pretend XTS, with the app's clock moved from Mon 14 Dec 16:12 IST (set-up states) to
Tue 15 Dec 08:45 IST (the daily ones), and the pretend login page filled in the login window as
a person would (screenshots with the ALG-6a report): they match the preview, with these
differences (known issue K-26):
- The login window is a real window, 960 x 720, centred over the app, so it covers the waiting
  dialog; the preview drew its frame beside it. Its title reads "Log in to CLIENT-04 — <page
  address without the part after ?>".
- "Open Interactive API" (finished login) and the row's "Interactive API" appear since part 6b
  built that screen (2026-12-15); each opens it for that account. Log out asks first since 6b
  (the Interactive API preview's Log out question).
- Notes use the app's bordered note box, as on the Market Data screen; the preview's are grey.
- With several accounts needing a login, each has its own banner.
- "in AlgoTrade's login window" instead of "in an AlgoTrade login window": the product name is
  configurable (decision 0022), so the sentence needs no article.
Fixed to match the preview after the comparison: the account name's weight, full-width client
rows in the dealer pick with the picked one outlined, and the plain closing note of "How the
daily login works".

VERSION 2: THE API VERSION BESIDE THE SERVER (ALG-12)
Version 2 | Approved 2026-12-18 by Smit (owner) | Task ALG-12 | Standard 17.0 | Decision 0041

FILE
2026-12-18_v2_preview.html: the clickable preview the owner approved on 2026-12-18 at 05:41 UTC
("Approve all (ALG-12)") with the brief .agent/briefs/ALG-12_API_VERSION.txt (rules V1 to V10,
PICK 138 to 146), saved unchanged as the full page; in the chat it was shown as a widget with its
unused styles and icons left out, and both render the same. Open it in a browser; fonts load from
a public CDN and fall back to system fonts offline. Throwaway mockup code: the app does not reuse
it.

WHAT WAS APPROVED
Views: Add a client account (API version beside Interactive API server, filled with
interactive_1.0.1, with the help text "From your broker. Leave it empty to send none."); refused at
the host lookup (the owner's case of 18 Dec: both fields marked, "Check the server address and the
API version."); Add with an http:// server (the amber line under the whole row); Edit after a
broker upgrade (interactive_1.0.3, a made-up later name, with the Live trading section of
docs/design/screens/live-trading); the account history ("Account added ... API version
interactive_1.0.1", "Account changed: API version interactive_1.0.1 → interactive_1.0.3"). Every
other part of the screen stays as in version 1 and the previews named there.
Sample: Fri 18 Dec 2026, a first account CLIENT-01 on https://xts.examplebroker.in. All data in it
is fake.

AS BUILT (2026-12-18, ALG-12)
The form follows the preview: the server and API version share one row (the version 11rem wide,
as the preview's 176 px), each with its help text while adding; with http:// typed the amber line
runs under the whole row and the server's help text goes; a refused host lookup marks both fields
red and shows the broker's words under the form with "Login refused." in bold and the trace id.
The preview's Edit leaves out the Return URL row and the closing note to fit its frame; the built
Edit keeps them, as version 1 approved. After Save in Edit, the toast says "The changes are in
use." (it said "The new name and return URL are in use.").

VERSION 3: "LOG IN WITH" THE KEY AND SECRET (ALG-13)
Version 3 | Approved 2026-12-18 by Smit (owner) | Task ALG-13 | Standard 17.0 | Decision 0042

FILE
2026-12-18_v3_preview.html: the clickable preview the owner approved on 2026-12-18 at 11:39 UTC
("Approved all") with the brief .agent/briefs/ALG-13_KEY_AND_SECRET_LOGIN.txt (rules W1 to W12,
PICK 147 to 149), saved unchanged as the full page; in the chat it was shown as a widget with its
unused styles and icons left out, and both render the same. Open it in a browser; fonts load from
a public CDN and fall back to system fonts offline. Throwaway mockup code: the app does not reuse
it.

WHAT WAS APPROVED
Views: Add a client account with "Log in with" ("Key and secret" picked, no Return URL); Logging
in with the key and secret (no login window opens); Pick the client (a dealer key with one
client); Logged in (a key without BSE F&O: "Cannot trade: BSE F&O"); Refused (the key and secret
marked); "Broker's login page" picked (the Return URL and the note that the app cannot read that
page's answer yet, K-57); Edit (a changed choice is saved at once). Every other part of the screen
stays as in versions 1 and 2 and the previews named there.
Sample: Fri 18 Dec 2026, a first account CLIENT-01 on https://xts.examplebroker.in, client DEMO101.
All data in it is fake.
AS BUILT (2026-12-18, ALG-13)
The form follows the preview: "Log in with" sits under the key and secret, its two choices side by
side with their lines, in the app's choice boxes (as "Start from" on the strategy form). With "Key
and secret" there is no Return URL; the description, the footer line ("Logs in with the key and
secret: no login page.") and the closing note say what Log in does. With "Broker's login page" the
Return URL shows with the amber note (K-57), and the closing note keeps its sentence on the password
and TOTP, as the preview's note on that view says. Logging in shows the preview's dialog (the
server in mono type, Cancel login greyed); the pick and the finished login are as built before,
with the pick's new words (W10). Not drawn in the preview, built to fit it:
- Edit and Link again show the account's own choice; Edit with the broker's page shows the Return
  URL and the note, as Add does.
- While the press is answered the Log in button says "Logging in" (the broker's page: "Opening the
  broker's page", as before).
- Words that assumed the page now follow the account's choice: the empty page's line drops "then
  log in on the broker's page" (the preview's empty page); "How the daily login works" names both
  ways; the banners, the Log out question and the 09:15 reminder say "with its key and secret" in
  place of the password and TOTP; with an http:// server the amber line names no login page.

VERSION 4: THE APP LOGS IN BY ITSELF, WITH A SWITCH (ALG-25)
Version 4 | Approved 2026-12-31 by Smit (owner) | Task ALG-25 | Standard 17.0 | Decision 0051

FILES
2026-12-31_v4_preview.html: the changed words at eight moments of Fri 1 Jan 2027 (08:25 logged in; before
08:25; 08:26 no answer; 11:21 no answer; the broker refuses; the session ended and is back; ended three
times; you logged out), each on the header's Broker light, the Dashboard, Client accounts, Interactive API
and in the alert. Approved on the card with the brief .agent/briefs/ALG-25_INTERACTIVE_LOGS_IN_BY_ITSELF.txt
(2026-12-31, 05:29 UTC, option B: "Build it, with a switch per account").
2026-12-31_v4_switch_preview.html: the switch "Log in by itself" under "Log in with" on the account's form
(rule J11, PICK 156), shown after that choice with a card of its own; approved 2026-12-31, 06:08 UTC, "Yes, on
from the start" (Q-38).
Both are saved unchanged as full pages; throwaway mockup code. All data in them is fake (account CLIENT-01).

AS BUILT (2026-12-31, ALG-25)
Every moment has the preview's words (ui/src/components/app/appLoginWords.test.ts checks them one by one).
Not drawn in the preview, built to fit it:
- While a try is under way the banner says "AlgoTrade is trying again now, then every 30 seconds at most.";
  during the very first try there is no banner.
- After the close the login column says "Logs in at 08:25" with the next trading day and no banner.
- The Log out question starts "AlgoTrade stops logging in now." while the app is trying.
- "How the daily login works" adds that "Log in by itself" in Edit turns this off, and the refused banner on
  Interactive API says where Edit is ("with Edit on Client accounts").
- An account whose login is yours says "today, by you" as its next login.
