/** @type {import('tailwindcss').Config} */
export default {
  content: ["./index.html", "./src/**/*.{ts,tsx}"],
  theme: {
    extend: {
      colors: {
        ledger: {
          navy: "#0b1b33",
          navyDeep: "#071224",
          paper: "#fdfcf8",
          ink: "#1a2433",
          rule: "#d8dce3",
          accent: "#b08d3c",
        },
        // Bank-portal neutrals (cool gray scale)
        portal: {
          bg: "#f4f6f9",
          card: "#ffffff",
          ink: "#101828",
          sub: "#475467",
          mute: "#98a2b3",
          rule: "#e4e7ec",
          navy: "#0a1526",
          navyHi: "#16233a",
          gold: "#b08d3c",
        },
        solana: {
          purple: "#9945ff",
          green: "#14f195",
        },
      },
      fontFamily: {
        sans: ["Inter", "system-ui", "-apple-system", "Segoe UI", "sans-serif"],
        ledger: ["'IBM Plex Mono'", "ui-monospace", "monospace"],
        mono: ["'IBM Plex Mono'", "ui-monospace", "monospace"],
      },
      fontSize: {
        "2xs": ["0.6875rem", { lineHeight: "1rem", letterSpacing: "0.04em" }],
      },
      boxShadow: {
        card: "0 1px 2px rgba(16,24,40,.04), 0 1px 3px rgba(16,24,40,.06)",
        lift: "0 4px 12px rgba(16,24,40,.08), 0 1px 3px rgba(16,24,40,.06)",
      },
    },
  },
  plugins: [],
};
