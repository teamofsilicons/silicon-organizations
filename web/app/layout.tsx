import type { Metadata, Viewport } from "next";
import localFont from "next/font/local";
import "@teamofsilicons/silicon-ui/styles.css";
import "./globals.css";

// Allo (SIL OFL 1.1), the face of every Silicon product. This is its Latin cut at roundness 20, a quarter of the whole
// font's size; other scripts use the system face.
const allo = localFont({
  src: "../assets/fonts/allo/allo-latin.woff2",
  weight: "400 700",
  variable: "--font-allo",
  display: "swap",
});

export const metadata: Metadata = {
  title: {
    default: "Silicon Organizations",
    template: "%s · Silicon Organizations",
  },
  description: "Your organization, its people, teams and app access.",
  robots: { index: false, follow: false },
};
export const viewport: Viewport = {
  width: "device-width",
  initialScale: 1,
  viewportFit: "cover",
  themeColor: "#FCFCFC",
  colorScheme: "light",
};

export default function RootLayout({
  children,
}: {
  children: React.ReactNode;
}) {
  return (
    <html
      lang="en"
      suppressHydrationWarning
      data-theme="light"
      className={allo.variable}
    >
      <body>{children}</body>
    </html>
  );
}
