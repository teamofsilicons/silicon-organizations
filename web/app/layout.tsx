import type { Metadata } from "next";
import { Providers } from "@/components/providers";
import "@/components/silicon-ui/foundation.css";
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
export default function RootLayout({
  children,
}: {
  children: React.ReactNode;
}) {
  return (
    <html lang="en" data-theme="light" data-js="" suppressHydrationWarning>
      <body>
        <Providers>{children}</Providers>
      </body>
    </html>
  );
}
