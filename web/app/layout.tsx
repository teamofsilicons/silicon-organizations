import type { Metadata } from "next";
import { Providers } from "@/components/providers";
import "@/components/silicon-ui/foundation.css";
import "@/styles/fonts.css";
import "@/styles/tokens.css";
import "@/styles/base.css";
import "@/styles/squircle.css";
import "./site.css";
export const metadata: Metadata = {
  title: {
    default: "Silicon Organizations",
    template: "%s · Silicon Organizations",
  },
  description: "Your organization, its people, teams and app access.",
  robots: { index: false, follow: false },
};
const themeBoot =
  "document.documentElement.dataset.theme=matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light'";
export default function RootLayout({
  children,
}: {
  children: React.ReactNode;
}) {
  return (
    <html lang="en" data-theme="light" data-js="" suppressHydrationWarning>
      <head>
        <script dangerouslySetInnerHTML={{ __html: themeBoot }} />
      </head>
      <body>
        <Providers>{children}</Providers>
      </body>
    </html>
  );
}
