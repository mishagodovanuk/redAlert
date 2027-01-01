import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  // Localhost only.
  server: { host: "127.0.0.1", port: 5173, strictPort: true },
  // Inlined assets would need a weaker CSP.
  build: { target: "es2024", assetsInlineLimit: 0, chunkSizeWarningLimit: 1600 }
});
