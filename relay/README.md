# The report relay

A small Cloudflare Worker between Studio and Sentry (part of #2147). Studio sends a report here; the relay checks it, counts it, adds Sentry's key and passes it on. The key is in the relay only, so no user's PC holds it and it can be changed without a Studio update.

Studio's side is Help > Report a problem > Send to DoD Studio: `native/src/problem_report/` (`envelope.rs` writes a report, `relay.rs` posts it and reads the answer, `outbox.rs` keeps one that didn't arrive).

## What it takes

`POST /api/1/envelope/`, the same path Sentry's own libraries post to. The body is one Sentry envelope: one event, up to 10 attachments (files or a minidump), and the small note of lost reports that Sentry's own libraries add, if any (Studio's reports have none). Anything else is refused.

| Limit | Value | Where |
|---|---|---|
| One report | 10 MB | `src/relay.mjs` |
| One event | 1 MB | `src/envelope.mjs` |
| One sender | 5 reports and 10 MB in 10 minutes | `src/caps.mjs` |
| Everyone together | 100 reports and 30 MB a day (UTC) | `src/caps.mjs` |

A post counts by the size it declares once its headers pass, also when its body is then refused or breaks off part way, so a retry may have to wait. One refused for its headers (too large, no length) does not count.

The daily cap is what protects Sentry's free quota (5,000 errors and 1 GB of attachments a month) from junk: the relay's address is in a public app, so anyone can post to it. Someone who fills the cap also stops real reports until midnight UTC; Save report still works then. A sender is an IPv4 address or an IPv6 /64, and one alone can fill the day in about 20 minutes: stopping that would mean remembering addresses for longer.

A refusal is JSON with a fixed `error` word (`src/relay.mjs`), and a `Retry-After` header when waiting helps.

What the code that sends to it has to do:
- **Set a `User-Agent`.** Cloudflare's Browser Integrity Check, always on for `workers.dev`, can refuse a request without one before the relay runs ([workers.dev](https://developers.cloudflare.com/workers/configuration/routing/workers-dev/)).
- **Compress the logs before attaching them,** so a report with every log fits in 10 MB. The request itself must not be compressed.
- **Read the answer itself, and keep the report unless it is a 200.** The 200 must name this report's ID: a network's sign-in page can answer 200 too.
- **Send nothing but the report.** Sessions, traces and other items Sentry's libraries can add are refused.

## What it keeps

Users read this in the root README's [Privacy](../README.md#privacy) and in the report dialog (`studio/src/strings/report.js`): change all three together.

- **Sender's address:** counted in memory for 10 minutes at most. It is not stored or logged, and Sentry gets `0.0.0.0` in its place.
- **Stored:** the day's number of reports and bytes, nothing else.
- **Logs:** off (`observability` in `wrangler.toml`).

## Putting it live

Everything runs on Cloudflare's free plan, and works in a phone's browser. Menu names are Cloudflare's and Sentry's as of 2026-12.

1. **Cloudflare, Compute > Workers & Pages:** next to **Your subdomain**, choose **Change** and pick a name. It becomes part of the address in the app, so choose one you are happy for people to see.
2. **Same page, Create application > GitHub:** connect GitHub, give it only this repository, and pick it.
3. **On the set-up page:**
   - Project name: `dod-studio-relay`
   - Branch: `dev`. Cloudflare picks `main` by itself, which has no `relay/` until a release; if the page has no branch field, let the first build fail, set **Settings > Build > Production branch** to `dev`, and push a commit to `dev`, which starts a new build (retrying the failed one may build `main` again).
   - Root directory: `relay`
   - Build command: empty
   - Deploy command: `npx wrangler@4.177.0 deploy`
   - Preview builds (other branches): off

   Then **Save and Deploy**.
4. **Sentry, Settings > Projects > the project > Security & Privacy:** turn on **Prevent Storing of IP Addresses**, and leave the data scrubbers on and **Store Minidumps As Attachments** off. Then, under **Client Keys (DSN)**, copy the DSN.
5. **Cloudflare, the `dod-studio-relay` Worker > Settings > Variables and Secrets > Add:** type **Secret** (not Text, which shows the key to anyone who opens the page), name `SENTRY_DSN`, value the DSN. Then **Deploy**.
6. **Open the relay's address,** `https://dod-studio-relay.<your subdomain>.workers.dev`: it says `"ready":true` once the DSN is in and reads as one.
7. **The Worker's Settings > Build > Build watch paths:** include `relay/*` only, so other pushes don't redeploy it.

From a PC instead of steps 2, 3 and 7, in this folder: `npx wrangler@4.177.0 deploy`, which opens a browser to sign in.

- **To change the key:** edit `SENTRY_DSN` to the new DSN, then revoke the old key in Sentry.
- **To delete a report someone asks about:** search the Sentry project for `report_id:<the ID Studio showed>` and delete the issue it is in. Sentry deletes whole issues, not one event of them (as of 2026-12), so other reports of the same crash go with it.
- **To switch the relay off:** delete `SENTRY_DSN`. It answers 503 and Studio keeps its reports.

## Working on it

No packages to install. The tests run on Node alone:

    node --test "relay/tests/*.test.mjs"

To run it as Cloudflare does, put `SENTRY_DSN="https://<key>@<host>/<project>"` in `relay/.dev.vars` (ignored by git) and run `npx wrangler@4.177.0 dev` here. A report sent to it goes to that Sentry project.

A Studio built on this PC (`npm run tauri dev`, or any build whose source tree is still there) sends reports only where `DOD_STUDIO_REPORT_RELAY` says, so a test can't reach the real relay by accident. For one run with `wrangler dev`, set it to `http://127.0.0.1:8787/api/1/envelope/` before starting Studio. Without it, Send now says so and the report stays.
