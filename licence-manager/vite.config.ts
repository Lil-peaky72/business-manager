import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

/** The developer's own program. It shares the look and small pieces of the customers' one. */
export default defineConfig({
  root: import.meta.dirname,
  plugins: [react()],
  clearScreen: false,
  build: { outDir: "dist", emptyOutDir: true },
  server: { port: 1421, strictPort: true, fs: { allow: [".."] } },
});
