import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// Tauri loads http://localhost:5173 in dev (src-tauri/tauri.conf.json).
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    // Rust build output is locked while cargo writes it (EBUSY on Windows) and is not frontend code.
    watch: { ignored: ["**/target/**", "**/src-tauri/**", "**/crates/**"] },
  },
});
