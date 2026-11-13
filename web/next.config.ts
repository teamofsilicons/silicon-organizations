import type { NextConfig } from "next";
const config: NextConfig = {
  output: "standalone",
  distDir: process.env.NEXT_DIST_DIR || ".next",
  poweredByHeader: false,
  async headers() {
    return [
      {
        source: "/:path*",
        headers: [
          { key: "X-Content-Type-Options", value: "nosniff" },
          { key: "X-Frame-Options", value: "DENY" },
          { key: "Referrer-Policy", value: "strict-origin-when-cross-origin" },
          // Browsers ignore this over plain HTTP, so local development is unaffected.
          { key: "Strict-Transport-Security", value: "max-age=63072000" },
        ],
      },
      {
        // Pages only: a header set here replaces the same header from a route
        // handler, and uploaded logos are served with their own sandbox policy.
        source: "/((?!api/).*)",
        headers: [
          // shortcut: only directives that need no script or style allow-list;
          // add a nonce-based script-src if this site ever renders untrusted HTML.
          {
            key: "Content-Security-Policy",
            value:
              "frame-ancestors 'none'; base-uri 'self'; form-action 'self'; object-src 'none'",
          },
        ],
      },
    ];
  },
};
export default config;
