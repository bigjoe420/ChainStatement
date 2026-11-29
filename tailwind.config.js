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
      },
      fontFamily: {
        ledger: ["'IBM Plex Mono'", "ui-monospace", "monospace"],
      },
    },
  },
  plugins: [],
};
