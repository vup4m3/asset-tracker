// 圖表：資料由伺服器放在旁邊表格的 data-* 屬性中（表格同時是圖例與表格檢視），
// 這裡只負責畫，不做任何計算。顏色取自 app.css 的變數，切換淺色／深色時重畫。
(() => {
  if (!window.Chart) return;

  const css = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

  const rowsOf = (canvas) => {
    const table = document.getElementById(canvas.dataset.table);
    return table ? [...table.querySelectorAll("tbody tr[data-value]")] : [];
  };

  const builders = {
    // 資產配置：環狀圖。扇形之間以 2px 的底色間隔分開。
    donut(canvas) {
      const rows = rowsOf(canvas);
      return new Chart(canvas, {
        type: "doughnut",
        data: {
          labels: rows.map((r) => r.dataset.label),
          datasets: [
            {
              data: rows.map((r) => Number(r.dataset.value)),
              backgroundColor: rows.map((r) => css(`--series-${r.dataset.series}`)),
              borderColor: css("--surface"),
              borderWidth: 2,
              hoverOffset: 6,
            },
          ],
        },
        options: {
          responsive: true,
          maintainAspectRatio: false,
          cutout: "62%",
          animation: false,
          plugins: {
            legend: { display: false },
            tooltip: {
              callbacks: {
                title: () => "",
                label: (ctx) => rows[ctx.dataIndex].dataset.tooltip,
              },
            },
          },
        },
      });
    },
  };

  let charts = [];

  function refresh() {
    Chart.defaults.color = css("--muted");
    Chart.defaults.borderColor = css("--border");
    Chart.defaults.font.family = getComputedStyle(document.body).fontFamily;
    charts.forEach((c) => c.destroy());
    charts = [...document.querySelectorAll("canvas[data-chart]")]
      .map((canvas) => builders[canvas.dataset.chart]?.(canvas))
      .filter(Boolean);
  }

  refresh();
  new MutationObserver(refresh).observe(document.documentElement, {
    attributes: true,
    attributeFilter: ["data-theme"],
  });
  window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", refresh);
})();
