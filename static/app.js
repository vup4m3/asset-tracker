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
