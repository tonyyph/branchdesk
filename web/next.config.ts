import type { NextConfig } from "next";

// Static export: the site is plain HTML/CSS/JS in `out/`, no server needed.
const config: NextConfig = {
  output: "export",
  images: { unoptimized: true },
  reactStrictMode: true,
  poweredByHeader: false,
};

export default config;
