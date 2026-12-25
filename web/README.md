# Organizations site

Last updated: 2026-12-26

## What this is

The site where people manage their organizations: a landing page, the signed-in workspace, invitation pages and the guides under `/docs`. It is a Next.js app that uses [`@teamofsilicons/silicon-ui`](https://www.npmjs.com/package/@teamofsilicons/silicon-ui), the same components as Silicon Accounts. The [product contract](../understanding/UNDERSTANDING.md) says what it must do.

## How it works

1. `app/page.tsx` looks for a sign-in. A visitor without one gets the landing page. For a signed-in person the server first reads their account and organization (`lib/server/preload.ts`), so the page arrives filled in.
2. **Sign in:** `app/auth/start` sends the browser to Accounts, and `app/auth/callback` exchanges the answer for tokens through the API.
3. `lib/server/session.ts` keeps those tokens encrypted on this server. The browser holds only a sealed cookie that finds them.
4. The page calls `/api/orgs/...` on this site. `app/api/orgs/[...path]/route.ts` adds the token and passes the request to the API. It refuses changes that come from another site, and blocks internal paths.
5. `lib/use-live-updates.ts` listens for "something changed" and reads the page's data again.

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

With the site running, `pnpm test:ux`, `test:recovery`, `test:handoff` and `test:creation-layout` check creating a Silicon in a real browser with prepared answers. Give the site and the script the same `ORGANIZATIONS_SESSION_KEY` and `ORGANIZATIONS_SESSION_DIR`, set `SCREENS_BASE` to the site, and point the site's `ORGANIZATIONS_API_URL` at a closed port. `pnpm screens` takes screenshots at two widths. `tsx scripts/page-weight.ts` reports what each page downloads.

## Settings and addresses

They are read in `lib/server/config.ts` and `lib/server/session.ts`.

| Setting | What it is |
| --- | --- |
| `ORGANIZATIONS_API_URL` | The API, called from this server |
| `ORGANIZATIONS_PUBLIC_URL` | This site, exactly as browsers see it |
| `ACCOUNTS_PUBLIC_URL` | Accounts, where people sign in |
| `ORGANIZATIONS_SESSION_KEY` | Secret. 32 random bytes as base64url; required in production |
| `ORGANIZATIONS_SESSION_DIR` | A private folder for sign-ins that survives releases |

## Where data is kept

Only sign-ins are kept here, as encrypted files in `ORGANIZATIONS_SESSION_DIR`. Everything else is in the API.

## Things that surprise people

- A new `ORGANIZATIONS_SESSION_KEY` or an empty session folder signs everyone out.
- Several servers need one shared session folder with file locking.
- A renewal of the sign-in is saved before it is sent, and repeated with the same key after a failure. A signed-out session leaves a marker, so an old cookie cannot bring it back.
- A Silicon's new key is shown once, in the dialog that made it, and is removed from memory afterwards.
- An invitation proof arrives from Accounts in a form post to `/auth/work-invite`, so it never appears in an address.
- The site stays in light mode and records no usage data.
- `/docs` shows the files in the main `docs/` folder. Change them there.
