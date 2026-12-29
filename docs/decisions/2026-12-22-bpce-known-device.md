# ADR: a Caisse d'Épargne or Banque Populaire login starts from the last one's browser

> Date: 2026-12-22
> Status: Proposed

## Context

The bank asks for a Sécur'Pass approval at every Picsou login, when the member's own browser is not
asked for one. Each login opened an empty browser and threw it away, so the bank met an unknown device every
time. The login even required the approval page: a bank that signed the member in without it was
read as a changed page.

The bank session itself is short: it lives a few minutes once the member stops using it.

## Decision

1. **Keep what a browser keeps.** A finished login stores the bank's lasting cookies (more than a
   day left) and local storage in the session state, under `device`. The next login's browser
   starts from it. Session cookies, and those with a day left or less, are not kept.
2. **The bank decides.** After the keypad, the client space and the approval page are both
   expected. Nothing answers, skips or hides an approval the bank asks for.
3. **Stored with the session.** It is encrypted with it, outlives an expired session, and goes with
   a disconnect. No schema change.
4. **Never a condition.** An unreadable device, one the browser refuses, or one that does not lead to
   the login page within 25 seconds starts from an empty browser, before anything is typed. When
   the login then ends on a page the sidecar does not know, the device is forgotten and the next
   attempt starts from a new one. A finished login whose storage cannot be read is stored without a
   device.
5. **One device per member and bank**, like a browser: signing in with another identifier or
   regional bank starts from it too.
6. **No keep-alive.** The sign-out of an inactive member is the bank's protection of an unattended
   session. Picsou does not feign activity to hold a session open.

## Consequences

- A reconnection can take the keypad alone, once the bank knows the device. When it does, and for
  how long, is the bank's choice. Seen live on 2026-12-29, in one series of logins per bank: no
  approval at the second login for Caisse d'Épargne, at the third for Banque Populaire. This does
  not tell how many another member will be asked for.
- A scheduled import still needs a session signed in shortly before. The device alone does not
  sign in.
- A copy of the database and its key holds a device the bank knows. The password is not in it.

## Alternatives considered

- **Renewing the session around the clock.** It works against the bank's inactivity rule, and adds
  hundreds of requests a day per member. Rejected, like in the
  [scheduled sidecars ADR](./2026-12-14-scheduled-sidecars.md).
- **Storing the password for an unattended login**, as BoursoBank does. The
  [Caisse d'Épargne ADR](./2026-10-07-caisse-epargne-httpx-sidecar.md) rejected it, in part because
  an approval was needed anyway. If the kept device removes that need, it deserves a decision of
  its own. Left open.
- **Copying the cookies of the member's own browser.** It would impersonate another device.
  Rejected.
