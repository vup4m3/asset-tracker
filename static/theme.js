// 在頁面繪製前套用使用者選擇的主題，避免閃爍；必須在 <head> 中同步載入（不可 defer）。
// 沒有選擇時不設定，CSS 會跟隨系統的淺色／深色設定。
(function () {
  try {
    var theme = localStorage.getItem("theme");
    if (theme === "light" || theme === "dark") {
      document.documentElement.dataset.theme = theme;
    }
  } catch (e) {
    // localStorage 不可用（例如隱私模式）時，跟隨系統設定
  }
})();
