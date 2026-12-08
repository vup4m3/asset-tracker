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

    // 趨勢：每條線對應表頭有 data-series 的一欄；沒有快照的月份為 null，折線斷開。
    line(canvas) {
      const table = document.getElementById(canvas.dataset.table);
      const rows = rowsOf(canvas);
      const headers = [...table.querySelectorAll("thead th")];
      const surface = css("--surface");
      const datasets = headers
        .map((th, col) => ({ th, col }))
        .filter(({ th }) => th.dataset.series)
        .map(({ th, col }) => {
          const color = css(`--series-${th.dataset.series}`);
          const cells = rows.map((r) => (r.cells.length > col ? r.cells[col] : null));
          const usable = (c) => c && c.dataset.value !== undefined;
          return {
            label: th.dataset.label,
            data: cells.map((c) => (usable(c) ? Number(c.dataset.value) : null)),
            texts: cells.map((c) => (usable(c) ? c.textContent.trim() : "")),
            borderColor: color,
            backgroundColor: color,
            borderWidth: 2,
            borderJoinStyle: "round",
            borderCapStyle: "round",
            pointRadius: 4,
            pointHoverRadius: 6,
            pointBorderColor: surface,
            pointBorderWidth: 2,
            spanGaps: false,
          };
        });
      const thousands = new Intl.NumberFormat("en-US");
      return new Chart(canvas, {
        type: "line",
        data: { labels: rows.map((r) => r.dataset.month), datasets },
        options: {
          responsive: true,
          maintainAspectRatio: false,
          animation: false,
          interaction: { mode: "index", intersect: false },
          scales: {
            x: { grid: { display: false } },
            y: {
              beginAtZero: true,
              ticks: { callback: (v) => thousands.format(v) },
              grid: { color: css("--border") },
              border: { display: false },
            },
          },
          plugins: {
            // 圖例在 HTML（.chart-legend），與表格欄位的線段標記一致
            legend: { display: false },
            tooltip: {
              filter: (item) => item.raw !== null,
              callbacks: {
                label: (ctx) => `${ctx.dataset.label}：${ctx.dataset.texts[ctx.dataIndex]}`,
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
