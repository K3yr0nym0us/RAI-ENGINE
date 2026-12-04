import { defineConfig, externalizeDepsPlugin } from 'electron-vite'

// The native Rust launcher is the UI; Electron only runs the headless main
// process (updater/installer/supervisor).
export default defineConfig({
  main: {
    plugins: [externalizeDepsPlugin()],
  },
})
