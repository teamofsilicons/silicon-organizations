# Organizations site

Last updated: 2026-12-29

## What this is

The site where people manage their organizations: a landing page, the signed-in workspace, invitation pages and the guides under `/docs`. It is a Next.js app that uses [`@teamofsilicons/silicon-ui`](https://www.npmjs.com/package/@teamofsilicons/silicon-ui), the same components as Silicon Accounts. The [product contract](../understanding/UNDERSTANDING.md) says what it must do.

## How it works

1. The site only draws pages. The sign-in and all data are at the [backend](../crates/server/README.md), and the pages call it themselves (`lib/api.ts`). The site never passes a request on.
2. **Sign in:** `/auth/start` and `/auth/callback` only redirect the browser to the backend, which talks to Accounts and gives the browser a cookie for its own address. No token ever reaches the browser or this site.
3. Beside that cookie the backend sets `so_signed_in` for this site. `app/page.tsx` looks for it: with it the server sends the app, without it the landing page. It proves nothing. If the sign-in has ended after all, the app says so, and the backend removes the cookie.
4. For live updates the page asks the backend for a ticket, then listens there (`lib/live-stream.ts`). A ticket opens one stream, once. After "something changed" the page reads its data again.

The site runs on Vercel.

The API decides every right. The site only shows what the API says a person may do.

| Folder | What is in it |
| --- | --- |
| `components/orgs` | The workspace: members, teams, contacts, settings, votes and logs |
| `components/landing` | The landing page |
| `lib` | Calls to the API, live updates, unfinished work |
| `lib/server` | Code that runs only on the server |
| `scripts` | Browser checks, screenshots, and the script that turns `../docs/*.md` into pages |

## Run and test

```sh
pnpm install
pnpm dev
pnpm typecheck && pnpm lint && pnpm test && pnpm build
```

The site opens at `http://localhost:8661` and needs the API; see [local development](../docs/development.md).

With the site running, `pnpm test:ux`, `test:recovery`, `test:handoff`, `test:creation-intent` and `test:creation-layout` check creating an organization and a Silicon in a real browser with prepared answers. They answer for the backend themselves. Set `SCREENS_BASE` to the site, and give the site a `SILICON_ORGANIZATIONS_BACKEND_URL` on a closed port. `pnpm screens` takes screenshots at two widths. `pnpm exec tsx scripts/page-weight.ts` reports what each page downloads.

## Settings and addresses

`lib/server/endpoints.ts` lists every address. They are read while the site runs, never while it builds, so one build works for any company. Only HTTPS is accepted, except on this computer.

| Setting | What it is |
| --- | --- |
| `SILICON_ORGANIZATIONS_BACKEND_URL` | The Organizations backend, as browsers reach it. Its host must be this site's host or one below it, or the sign-in cookies do not work |
| `SILICON_ACCOUNTS_BACKEND_URL`, `SILICON_ACCOUNTS_URL` | Only for the link to Accounts in the menu. A company with its own Accounts sets the first, and the page is asked there |
| `SILICON_BRIEFCASE_URL`, `SILICON_DEVELOPERS_URL`, `SILICON_WWW_URL` | Links that people open |

## Where data is kept

Nothing is kept here, and there are no secrets. Everything is in the backend.

## Things that surprise people

- On your own computer open both as `localhost`. `127.0.0.1` is another site to a browser, so the cookies would not arrive.
- The backend answers a page with cookies only when `SILICON_ORGANIZATIONS_URL` *there* is exactly this site's address. A preview on another address cannot sign in.
- `/api/orgs/logos/<id>` only redirects to the backend. Other apps saved such links before the backend had its own address.
- A Silicon's new key is shown once, in the dialog that made it, and is removed from memory afterwards.
- An invitation proof arrives from Accounts in a form post to `/auth/work-invite`, which sends the browser on to the backend with the same form. It never appears in an address.
- The site stays in light mode and records no usage data.
- `/docs` shows the files in the main `docs/` folder. Change them there.
