import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  // The central service in server/ has its own tests, run by Node.
  test: { environment: "jsdom", include: ["{src,licence-manager/src}/**/*.test.{ts,tsx}"] },
});
