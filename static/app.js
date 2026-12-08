// 純前端的小互動；需要伺服器資料的互動請用 htmx。

// 「沿用上月」：把按鈕上的上月金額複製到同列的輸入框。
document.addEventListener("click", (event) => {
  const button = event.target.closest("button[data-carry]");
  if (!button) return;
  const input = document.getElementById(button.dataset.target);
  if (!input) return;
  input.value = button.dataset.carry;
  input.dispatchEvent(new Event("input", { bubbles: true }));
});

// 淺色／深色切換：以目前實際顯示的主題為準切換，選擇存在 localStorage（見 theme.js）。
document.addEventListener("click", (event) => {
  if (!event.target.closest("[data-theme-toggle]")) return;
  const root = document.documentElement;
  const current =
    root.dataset.theme ||
    (window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light");
  const next = current === "dark" ? "light" : "dark";
  root.dataset.theme = next;
  try {
    localStorage.setItem("theme", next);
  } catch (e) {
    // 無法儲存時，只在這一頁生效
  }
});
