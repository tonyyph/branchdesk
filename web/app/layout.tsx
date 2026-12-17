import type { Metadata, Viewport } from "next";
import localFont from "next/font/local";
import "./globals.css";

// Brand fonts, bundled (never from a CDN): Inter Variable for text, JetBrains Mono for data.
const sans = localFont({
  src: "../node_modules/@fontsource-variable/inter/files/inter-latin-wght-normal.woff2",
  variable: "--font-sans",
  weight: "100 900",
  display: "swap",
  fallback: ["-apple-system", "BlinkMacSystemFont", "Helvetica Neue", "Arial", "sans-serif"],
  adjustFontFallback: "Arial",
});
const mono = localFont({
  src: [
    { path: "../node_modules/@fontsource/jetbrains-mono/files/jetbrains-mono-latin-400-normal.woff2", weight: "400" },
    { path: "../node_modules/@fontsource/jetbrains-mono/files/jetbrains-mono-latin-600-normal.woff2", weight: "600" },
  ],
  variable: "--font-mono",
  display: "swap",
  preload: false,
  fallback: ["ui-monospace", "SF Mono", "Menlo", "monospace"],
});

const title = "Branchdesk — Find where the run went wrong";
const description =
  "A macOS debugging workspace for comparing runs and opening the evidence at the first observed difference.";

// Absolute share URLs need the real domain: set NEXT_PUBLIC_SITE_URL at build
// time (e.g. https://branchdesk.example). Without it, no canonical and no
// share image are emitted rather than wrong localhost URLs.
const siteUrl = process.env.NEXT_PUBLIC_SITE_URL;
const ogImage = { url: "/og.png", width: 1200, height: 630, alt: "Branchdesk — Find where the run went wrong" };

export const metadata: Metadata = {
  title,
  description,
  applicationName: "Branchdesk",
  icons: { icon: [{ url: "/icon-32.png", sizes: "32x32" }, { url: "/icon-192.png", sizes: "192x192" }], apple: "/apple-touch-icon.png" },
  ...(siteUrl
    ? {
        metadataBase: new URL(siteUrl),
        alternates: { canonical: "/" },
        openGraph: { title, description, type: "website", siteName: "Branchdesk", url: "/", images: [ogImage] },
        twitter: { card: "summary_large_image", title, description, images: [ogImage.url] },
      }
    : {
        openGraph: { title, description, type: "website", siteName: "Branchdesk" },
        twitter: { card: "summary", title, description },
      }),
};

export const viewport: Viewport = {
  themeColor: "#F7F9F6",
  width: "device-width",
  initialScale: 1,
  viewportFit: "cover",
};

export default function RootLayout({ children }: { children: React.ReactNode }) {
  return (
    <html lang="en" className={`${sans.variable} ${mono.variable}`}>
      <body>
        <a className="skip-link" href="#main">
          Skip to content
        </a>
        {children}
      </body>
    </html>
  );
}
