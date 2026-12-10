// 純前端的小互動；需要伺服器資料的互動請用 htmx。

// 「沿用上月」：把按鈕上的上月金額（有持股時連同股數、投入成本）複製到對應的輸入框。
document.addEventListener("click", (event) => {
  const button = event.target.closest("button[data-carry]");
  if (!button) return;
  const d = button.dataset;
  [
    [d.target, d.carry],
    [d.quantityTarget, d.carryQuantity],
    [d.costTarget, d.carryCost],
  ].forEach(([id, value]) => {
    const input = id && document.getElementById(id);
    if (!input || value === undefined) return;
    input.value = value;
    input.dispatchEvent(new Event("input", { bubbles: true }));
  });
});

// 帳戶表單：只在選定的分類顯示相關欄位（例：標的只限「投資」）。
// 有錯誤訊息或已有值時一律顯示，避免藏住要修正的內容。
function syncCategoryFields() {
  const select = document.querySelector('select[name="category"]');
  if (!select) return;
  document.querySelectorAll("[data-show-for-category]").forEach((field) => {
    const filled = [...field.querySelectorAll("input")].some((i) => i.value.trim() !== "");
    const keep = field.querySelector(".error") || filled;
    const categories = field.dataset.showForCategory.split(" ");
    field.hidden = !keep && !categories.includes(select.value);
  });
}
document.addEventListener("change", (event) => {
  if (event.target.matches('select[name="category"]')) syncCategoryFields();
});
syncCategoryFields();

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
