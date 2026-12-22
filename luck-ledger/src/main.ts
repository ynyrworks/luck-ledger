import "./app.css";
import { mount } from "svelte";
import App from "./App.svelte";
import { applySavedTheme } from "./lib/theme";

// 先用上次的佈景上色，設定載入後再套用正式的選擇
applySavedTheme();
const app = mount(App, { target: document.getElementById("app")! });
export default app;
