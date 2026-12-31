INTERACTIVE API SCREEN: APPROVED PREVIEW
Version 1 | Approved 2026-12-15 by Smit (owner) | Task ALG-6 | Standard 17.0 | Decision 0028

FILE
2026-12-15_v1_preview.html: the clickable in-chat preview the owner approved, saved
unchanged inside a page wrapper that supplies the light-theme colours the chat gave it.
Open it in a browser. Fonts load from a public CDN and fall back to system fonts offline.
Throwaway mockup code: the app does not reuse it.

WHAT WAS APPROVED
The brief .agent/briefs/ALG-6_CLIENT_ACCOUNT_BROKER_LOGIN.txt with its two previews (this one
and docs/design/screens/client-accounts) and PICK 1-14, on 2026-12-15 at 04:27 UTC ("Approve
all"). This preview belongs to part 6b.
States shown: Logged in, No orders yet, Log in needed, Session ended, Refresh failed, No client
account, Log out, Dashboard signal; at 1366 x 768 and 1920 x 1080. All data in it is fake
(account CLIENT-04, client code DEMO412). Every broker order and position shows "Not from
AlgoTrade" until strategy runs place orders (step 5).

BUILT SCREEN COMPARED WITH THIS PREVIEW
Part 6b (2026-12-15) built every state of this preview. Compared at 1366 x 768 and 1920 x 1080
against two pretend XTS servers (one for Market Data, one for the account, so the account's
broker could be stopped and restarted), on the real clock for the day's states and with the
app's clock moved to the next morning at 08:45 IST for "Log in needed" (screenshots and 16
preview-above-built pairs with the ALG-6b report). States reached the real way: "Refresh failed"
by stopping the account's broker, "Session ended" by restarting it without the session, "No
orders yet" by logging in again to a broker with an empty book. They match the preview, with
these differences (known issue K-29):
- Without a session the Segments row says "known after the next login": the app learns the
  segments from each login and keeps them only with the session. The preview kept the last list.
- Right after a login the Session card says "Last check: not yet" until the first minute check;
  the banner of a failed refresh then leaves out "The session itself is still valid".
- The Log out button uses the theme's red-tinted destructive style (as Unlink does), not solid
  red, in the theme's narrower dialog; the status bar's warning line has an icon.
- Table rows are a little taller (the app's table component); the page header's description
  wraps to two lines at 1366 x 768 beside the buttons.
- Times, the client code (PRETEND01) and the server are the pretend XTS's; on the shifted-clock
  shot the Data light is amber because the pretend prices are from the day before.
Fixed after the comparison: a new login no longer shows the old session's failed check; the
morning reminder says "Log in from Client accounts or Interactive API" (this preview's words);
a connection failure reads "Connection refused" without the system's error number.

THE APP LOGS IN BY ITSELF (ALG-25, 2026-12-31)
The words that changed on this screen (the banner, the Session card with its new row "Next login", the session
log and the Log out question) are in docs/design/screens/client-accounts/2026-12-31_v4_preview.html, approved
2026-12-31; see that folder's README, version 4. Decision 0051.
