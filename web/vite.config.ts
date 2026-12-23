import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import { viteSingleFile } from "vite-plugin-singlefile";

// Two pages, built one at a time (`--mode setup` for the second), each into one HTML file that the .exe carries inside it.
export default defineConfig(({ mode }) => ({
  plugins: [react(), tailwindcss(), viteSingleFile()],
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  build: {
    target: "safari16.4",
    chunkSizeWarningLimit: 2000,
    outDir: mode === "setup" ? "dist-setup" : "dist",
    rollupOptions: { input: mode === "setup" ? "setup.html" : "index.html" },
  },
}));
