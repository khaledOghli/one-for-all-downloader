import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  // Inlined assets would need a looser content security policy.
  build: { target: "es2022", assetsInlineLimit: 0 },
  server: {
    port: 5183,
    strictPort: true,
    // The privacy policy is written once, in docs/, and shown in the app too.
    fs: { allow: [".", "../docs"] },
    proxy: { "/api": { target: "http://127.0.0.1:4870", changeOrigin: false } },
  },
});
