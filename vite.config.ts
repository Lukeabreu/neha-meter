import { preprocessMeltUI, sequence } from "@melt-ui/pp";
import adapter from "@sveltejs/adapter-static";
import { sveltekit } from "@sveltejs/kit/vite";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";
import Icons from "unplugin-icons/vite";
import { defineConfig, type Plugin } from "vite";
import devtoolsJson from "vite-plugin-devtools-json";

function qaLiveReload(): Plugin {
  return {
    name: "neha-qa-live-reload",
    apply: "serve",
    handleHotUpdate({ file, server }) {
      if (!file.endsWith("/scripts/qa-live-mock.ts")) return;
      server.ws.send({ type: "full-reload", path: "*" });
    }
  };
}

export default defineConfig({
  plugins: [
    qaLiveReload(),
    devtoolsJson(),
    tailwindcss(),
    sveltekit({
      preprocess: sequence([vitePreprocess(), preprocessMeltUI({ svelteConfigPath: false })]),
      adapter: adapter({ fallback: "index.html" }),
      version: { pollInterval: 0 }
    }),
    Icons({ compiler: "svelte" })
  ],
  server: {
    port: 5174,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] }
  }
});
