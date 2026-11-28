import {fileURLToPath} from "node:url";
import {defineConfig} from "vite";

export default defineConfig({
  define: {"process.env.NODE_ENV": JSON.stringify("production")},
  build: {
    target: "es2022",
    outDir: "generated",
    emptyOutDir: false,
    license: {fileName: "studio.bundle.licenses.md"},
    lib: {
      entry: fileURLToPath(new URL("./studio.js", import.meta.url)),
      name: "ConfigWitnessStudio",
      formats: ["iife"],
      fileName: () => "studio.bundle.js",
    },
  },
});
