# The report relay

A small Cloudflare Worker between Studio and Sentry (part of #2147). Studio sends a report here; the relay checks it, counts it, adds Sentry's key and passes it on. The key is in the relay only, so no user's PC holds it and it can be changed without a Studio update.

Nothing sends to it yet: Studio's Send button is a later step of #2147.

## What it takes

`POST /api/1/envelope/`, which is where the `sentry` crate posts with the DSN `https://<anything>@<relay address>/1`. The body is one Sentry envelope: one event, and up to 10 attachments (files or a minidump). Anything else is refused.

| Limit | Value | Where |
|---|---|---|
| One report | 20 MB | `src/relay.mjs` |
| One event | 1 MB | `src/envelope.mjs` |
| One sender | 5 reports a minute | `src/caps.mjs` |
| Everyone together | 100 reports and 100 MB a day (UTC) | `src/caps.mjs` |

The daily cap is what protects Sentry's free quota (5,000 errors and 1 GB of attachments a month) from junk: the relay's address is in a public app, so anyone can post to it. Someone who fills the cap also stops real reports until midnight UTC; Save report still works then.

A refusal is JSON with a fixed `error` word (`src/relay.mjs`), and a `Retry-After` header when waiting helps.

What the code that sends to it has to do:
- **Set a `User-Agent`.** Cloudflare's Browser Integrity Check, always on for `workers.dev`, can refuse a request without one before the relay runs ([workers.dev](https://developers.cloudflare.com/workers/configuration/routing/workers-dev/)). `reqwest` sends none by default.
- **Compress the logs before attaching them,** so a report with every log fits in 20 MB. The request itself must not be compressed.

## What it keeps

- **Sender's address:** counted in memory for a minute at most. It is not stored, logged or passed to Sentry.
- **Stored:** the day's number of reports and bytes, nothing else.
- **Logs:** off (`observability` in `wrangler.toml`).

## Putting it live

Everything runs on Cloudflare's free plan, and works in a phone's browser. Menu names are Cloudflare's and Sentry's as of 2026-12.

1. **Cloudflare, Compute > Workers & Pages:** next to **Your subdomain**, choose **Change** and pick a name. It becomes part of the address in the app, so choose one you are happy for people to see.
2. **Same page, Create application > GitHub:** connect GitHub, give it only this repository, and pick it.
3. **On the set-up page:**
   - Project name: `dod-studio-relay`
   - Branch: `dev`
   - Root directory: `relay`
   - Build command: empty
   - Deploy command: `npx wrangler@4.177.0 deploy`
   - Builds for other branches: off

   Then **Save and Deploy**.
4. **Sentry, Settings > Projects > the project > Client Keys (DSN):** copy the DSN.
5. **Cloudflare, the `dod-studio-relay` Worker > Settings > Variables and Secrets > Add:** type **Secret**, name `SENTRY_DSN`, value the DSN. Then **Deploy**.
6. **Open the relay's address:** it says `"ready":true` once the DSN is in and reads as one.
7. **The Worker's Settings > Build > Build watch paths:** include `relay/*` only, so other pushes don't redeploy it.

From a PC instead of steps 2, 3 and 7, in this folder: `npx wrangler@4.177.0 deploy`, which opens a browser to sign in.

- **To change the key:** add the new DSN as `SENTRY_DSN` again, then revoke the old key in Sentry.
- **To switch the relay off:** delete `SENTRY_DSN`. It answers 503 and Studio keeps its reports.

## Working on it

No packages to install. The tests run on Node alone:

    node --test "relay/tests/*.test.mjs"

To run it as Cloudflare does, put `SENTRY_DSN="https://<key>@<host>/<project>"` in `relay/.dev.vars` (ignored by git) and run `npx wrangler@4.177.0 dev` here. A report sent to it goes to that Sentry project.
