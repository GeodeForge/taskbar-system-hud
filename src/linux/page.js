"use strict";
// The meters' web page: live figures, and graphs of the log that zoom and move. It only reads from its own address.

// The page in five more languages, chosen from the browser's own list; English otherwise. Each text is found by its
// English form. The translations were made by machine, and the page says so. Kept as plain JSON for the test in lang.rs.
const WORDS = {
 "zh": {
  "Contact us": "联系我们",
  "the helper is not running": "辅助程序没有运行",
  "{0}: health cannot be read": "{0}：无法读取健康状况",
  "disk health cannot be read": "无法读取磁盘健康状况",
  "Docker or Podman does not answer": "Docker 或 Podman 没有响应",
  "Up {0} d {1} h": "已运行 {0} 天 {1} 小时",
  "Up {0} h {1} min": "已运行 {0} 小时 {1} 分钟",
  "Disk: read {0}, write {1}": "磁盘：读取 {0}，写入 {1}",
  "Updates waiting: {0}": "待安装的更新：{0}",
  "Restart needed": "需要重启",
  "Containers stopped: {0}": "已停止的容器：{0}",
  "Needs a look: {0}": "需要查看：{0}",
  "Top speed {0}": "最高网速 {0}",
  "Reading…": "正在读取…",
  "Download": "下载",
  "Upload": "上传",
  "Span": "时间段",
  "Live": "实时",
  "1 hour": "1 小时",
  "24 hours": "24 小时",
  "7 days": "7 天",
  "30 days": "30 天",
  "1 year": "1 年",
  "Zoom in": "放大",
  "Zoom out": "缩小",
  "Ctrl and scroll to zoom, drag to move, double-click to go back to live.": "按住 Ctrl 滚动可缩放，拖动可移动，双击返回实时。",
  "The readings as a table": "以表格显示读数",
  "Taskbar System HUD · this page only reads": "Taskbar System HUD · 此页面只读取数据",
  "Translated by machine and not yet checked by a native speaker.": "本译文由机器翻译，尚未经母语人士核对。",
  "Temperature": "温度",
  "Network": "网络",
  "Average": "平均",
  "In use": "已用",
  "CPU temperature": "CPU 温度",
  "GPU temperature": "GPU 温度",
  "{0} (shade: highest)": "{0}（阴影：最高）",
  "{0} over time; the table below has the figures": "{0} 随时间的变化；下方表格列出数值",
  "This computer does not show a processor temperature.": "这台电脑不显示处理器温度。",
  "Nothing logged in this span.": "此时间段没有记录。",
  " (highest {0})": "（最高 {0}）",
  "Time": "时间",
  "CPU highest %": "CPU 最高 %",
  "GPU highest %": "GPU 最高 %",
  "Download highest": "下载最高",
  "Upload highest": "上传最高",
  "{0} of {1} GB": "{0} / {1} GB",
  "The computer is not answering.": "这台电脑没有响应。"
 },
 "es": {
  "Contact us": "Contacto",
  "the helper is not running": "el ayudante no está en marcha",
  "{0}: health cannot be read": "{0}: no se puede leer su estado",
  "disk health cannot be read": "no se puede leer el estado de los discos",
  "Docker or Podman does not answer": "Docker o Podman no responde",
  "Up {0} d {1} h": "Encendido {0} d {1} h",
  "Up {0} h {1} min": "Encendido {0} h {1} min",
  "Disk: read {0}, write {1}": "Disco: lee {0}, escribe {1}",
  "Updates waiting: {0}": "Actualizaciones pendientes: {0}",
  "Restart needed": "Hay que reiniciar",
  "Containers stopped: {0}": "Contenedores detenidos: {0}",
  "Needs a look: {0}": "Conviene revisar: {0}",
  "Top speed {0}": "Velocidad máxima {0}",
  "Reading…": "Leyendo…",
  "Download": "Descarga",
  "Upload": "Subida",
  "Span": "Periodo",
  "Live": "En vivo",
  "1 hour": "1 hora",
  "24 hours": "24 horas",
  "7 days": "7 días",
  "30 days": "30 días",
  "1 year": "1 año",
  "Zoom in": "Acercar",
  "Zoom out": "Alejar",
  "Ctrl and scroll to zoom, drag to move, double-click to go back to live.": "Ctrl y desplazar para hacer zoom, arrastrar para mover, doble clic para volver a en vivo.",
  "The readings as a table": "Las lecturas en una tabla",
  "Taskbar System HUD · this page only reads": "Taskbar System HUD · esta página solo lee",
  "Translated by machine and not yet checked by a native speaker.": "Traducido por máquina y aún no revisado por un hablante nativo.",
  "Temperature": "Temperatura",
  "Network": "Red",
  "Average": "Media",
  "In use": "En uso",
  "CPU temperature": "Temperatura de CPU",
  "GPU temperature": "Temperatura de GPU",
  "{0} (shade: highest)": "{0} (sombra: máximo)",
  "{0} over time; the table below has the figures": "{0} a lo largo del tiempo; la tabla de abajo tiene las cifras",
  "This computer does not show a processor temperature.": "Este equipo no muestra la temperatura del procesador.",
  "Nothing logged in this span.": "Nada registrado en este periodo.",
  " (highest {0})": " (máximo {0})",
  "Time": "Hora",
  "CPU highest %": "CPU máximo %",
  "GPU highest %": "GPU máximo %",
  "Download highest": "Descarga máxima",
  "Upload highest": "Subida máxima",
  "{0} of {1} GB": "{0} de {1} GB",
  "The computer is not answering.": "El equipo no responde."
 },
 "de": {
  "Contact us": "Kontakt",
  "the helper is not running": "der Helfer läuft nicht",
  "{0}: health cannot be read": "{0}: Zustand nicht lesbar",
  "disk health cannot be read": "Zustand der Festplatten nicht lesbar",
  "Docker or Podman does not answer": "Docker oder Podman antwortet nicht",
  "Up {0} d {1} h": "Läuft seit {0} T. {1} Std.",
  "Up {0} h {1} min": "Läuft seit {0} Std. {1} Min.",
  "Disk: read {0}, write {1}": "Festplatte: liest {0}, schreibt {1}",
  "Updates waiting: {0}": "Wartende Updates: {0}",
  "Restart needed": "Neustart nötig",
  "Containers stopped: {0}": "Gestoppte Container: {0}",
  "Needs a look: {0}": "Bitte ansehen: {0}",
  "Top speed {0}": "Höchstgeschwindigkeit {0}",
  "Reading…": "Wird gelesen…",
  "Download": "Download",
  "Upload": "Upload",
  "Span": "Zeitraum",
  "Live": "Live",
  "1 hour": "1 Stunde",
  "24 hours": "24 Stunden",
  "7 days": "7 Tage",
  "30 days": "30 Tage",
  "1 year": "1 Jahr",
  "Zoom in": "Vergrößern",
  "Zoom out": "Verkleinern",
  "Ctrl and scroll to zoom, drag to move, double-click to go back to live.": "Strg und Scrollen zum Zoomen, Ziehen zum Verschieben, Doppelklick zurück zu Live.",
  "The readings as a table": "Die Messwerte als Tabelle",
  "Taskbar System HUD · this page only reads": "Taskbar System HUD · diese Seite liest nur",
  "Translated by machine and not yet checked by a native speaker.": "Maschinell übersetzt und noch nicht von Muttersprachlern geprüft.",
  "Temperature": "Temperatur",
  "Network": "Netzwerk",
  "Average": "Mittel",
  "In use": "Belegt",
  "CPU temperature": "CPU-Temperatur",
  "GPU temperature": "GPU-Temperatur",
  "{0} (shade: highest)": "{0} (Schattierung: Höchstwert)",
  "{0} over time; the table below has the figures": "{0} im Zeitverlauf; die Tabelle unten enthält die Zahlen",
  "This computer does not show a processor temperature.": "Dieser Computer zeigt keine Prozessortemperatur.",
  "Nothing logged in this span.": "In diesem Zeitraum nichts protokolliert.",
  " (highest {0})": " (höchstens {0})",
  "Time": "Zeit",
  "CPU highest %": "CPU höchstens %",
  "GPU highest %": "GPU höchstens %",
  "Download highest": "Download höchstens",
  "Upload highest": "Upload höchstens",
  "{0} of {1} GB": "{0} von {1} GB",
  "The computer is not answering.": "Der Computer antwortet nicht."
 },
 "fr": {
  "Contact us": "Nous contacter",
  "the helper is not running": "l'assistant ne tourne pas",
  "{0}: health cannot be read": "{0} : son état ne peut pas être lu",
  "disk health cannot be read": "l'état des disques ne peut pas être lu",
  "Docker or Podman does not answer": "Docker ou Podman ne répond pas",
  "Up {0} d {1} h": "Allumé depuis {0} j {1} h",
  "Up {0} h {1} min": "Allumé depuis {0} h {1} min",
  "Disk: read {0}, write {1}": "Disque : lit {0}, écrit {1}",
  "Updates waiting: {0}": "Mises à jour en attente : {0}",
  "Restart needed": "Redémarrage nécessaire",
  "Containers stopped: {0}": "Conteneurs arrêtés : {0}",
  "Needs a look: {0}": "À vérifier : {0}",
  "Top speed {0}": "Débit maximal {0}",
  "Reading…": "Lecture…",
  "Download": "Réception",
  "Upload": "Envoi",
  "Span": "Période",
  "Live": "En direct",
  "1 hour": "1 heure",
  "24 hours": "24 heures",
  "7 days": "7 jours",
  "30 days": "30 jours",
  "1 year": "1 an",
  "Zoom in": "Zoom avant",
  "Zoom out": "Zoom arrière",
  "Ctrl and scroll to zoom, drag to move, double-click to go back to live.": "Ctrl et molette pour zoomer, glisser pour déplacer, double-clic pour revenir en direct.",
  "The readings as a table": "Les mesures sous forme de tableau",
  "Taskbar System HUD · this page only reads": "Taskbar System HUD · cette page ne fait que lire",
  "Translated by machine and not yet checked by a native speaker.": "Traduit par machine et pas encore relu par un locuteur natif.",
  "Temperature": "Température",
  "Network": "Réseau",
  "Average": "Moyenne",
  "In use": "Utilisée",
  "CPU temperature": "Température du processeur",
  "GPU temperature": "Température du GPU",
  "{0} (shade: highest)": "{0} (ombre : maximum)",
  "{0} over time; the table below has the figures": "{0} au fil du temps ; le tableau ci-dessous donne les valeurs",
  "This computer does not show a processor temperature.": "Cet ordinateur n'indique pas la température du processeur.",
  "Nothing logged in this span.": "Rien d'enregistré sur cette période.",
  " (highest {0})": " (maximum {0})",
  "Time": "Heure",
  "CPU highest %": "CPU maximum %",
  "GPU highest %": "GPU maximum %",
  "Download highest": "Réception maximale",
  "Upload highest": "Envoi maximal",
  "{0} of {1} GB": "{0} sur {1} GB",
  "The computer is not answering.": "L'ordinateur ne répond pas."
 },
 "ja": {
  "Contact us": "お問い合わせ",
  "the helper is not running": "ヘルパーが動作していません",
  "{0}: health cannot be read": "{0}: 状態を読み取れません",
  "disk health cannot be read": "ディスクの状態を読み取れません",
  "Docker or Podman does not answer": "Docker または Podman が応答しません",
  "Up {0} d {1} h": "稼働 {0} 日 {1} 時間",
  "Up {0} h {1} min": "稼働 {0} 時間 {1} 分",
  "Disk: read {0}, write {1}": "ディスク: 読み取り {0}、書き込み {1}",
  "Updates waiting: {0}": "待機中の更新: {0}",
  "Restart needed": "再起動が必要",
  "Containers stopped: {0}": "停止中のコンテナー: {0}",
  "Needs a look: {0}": "要確認: {0}",
  "Top speed {0}": "最高速度 {0}",
  "Reading…": "読み込み中…",
  "Download": "ダウンロード",
  "Upload": "アップロード",
  "Span": "期間",
  "Live": "ライブ",
  "1 hour": "1 時間",
  "24 hours": "24 時間",
  "7 days": "7 日",
  "30 days": "30 日",
  "1 year": "1 年",
  "Zoom in": "拡大",
  "Zoom out": "縮小",
  "Ctrl and scroll to zoom, drag to move, double-click to go back to live.": "Ctrl を押しながらスクロールで拡大縮小、ドラッグで移動、ダブルクリックでライブに戻ります。",
  "The readings as a table": "測定値を表で表示",
  "Taskbar System HUD · this page only reads": "Taskbar System HUD · このページは読み取りのみです",
  "Translated by machine and not yet checked by a native speaker.": "機械翻訳です。ネイティブ スピーカーによる確認はまだです。",
  "Temperature": "温度",
  "Network": "ネットワーク",
  "Average": "平均",
  "In use": "使用中",
  "CPU temperature": "CPU 温度",
  "GPU temperature": "GPU 温度",
  "{0} (shade: highest)": "{0} (網掛け: 最高)",
  "{0} over time; the table below has the figures": "{0} の推移。数値は下の表にあります",
  "This computer does not show a processor temperature.": "このコンピューターはプロセッサの温度を表示しません。",
  "Nothing logged in this span.": "この期間の記録はありません。",
  " (highest {0})": " (最高 {0})",
  "Time": "時刻",
  "CPU highest %": "CPU 最高 %",
  "GPU highest %": "GPU 最高 %",
  "Download highest": "ダウンロード最高",
  "Upload highest": "アップロード最高",
  "{0} of {1} GB": "{1} GB 中 {0} GB",
  "The computer is not answering.": "コンピューターが応答しません。"
 }
};
// END WORDS
const LANG = (() => {
  for (const tag of navigator.languages || [navigator.language || "en"]) {
    const parts = String(tag).toLowerCase().split(/[-_]/);
    if (parts[0] === "en") return "en";
    // Traditional Chinese has no translation, so it is not given the simplified one.
    if (parts[0] === "zh" && (parts.includes("hant") || (!parts.includes("hans") && parts.some((p) => ["tw", "hk", "mo"].includes(p))))) continue;
    if (WORDS[parts[0]]) return parts[0];
  }
  return "en";
})();
/** The text in the page's language, with {0}, {1} and so on replaced by the figures. */
function tr(en, ...figures) {
  const text = (WORDS[LANG] && WORDS[LANG][en]) || en;
  return text.replace(/\{(\d)\}/g, (all, i) => (figures[i] ?? all));
}

const charts = [
  { id: "cpu", title: "CPU", unit: "%", max: 100, series: [{ key: "cpu", most: "cpuMost", name: tr("Average"), color: "--s1", soft: "--s1soft" }] },
  { id: "ram", title: "RAM", unit: "%", max: 100, series: [{ key: "ram", name: tr("In use"), color: "--s1" }] },
  // The GPU's chart and line show only once this computer has reported a graphics processor.
  { id: "gpu", title: "GPU", unit: "%", max: 100, optional: true, series: [{ key: "gpu", most: "gpuMost", name: tr("Average"), color: "--s1", soft: "--s1soft" }] },
  { id: "heat", title: tr("Temperature"), unit: "°C", series: [
    { key: "cpuHeat", name: "CPU", tip: tr("CPU temperature"), color: "--s1" },
    { key: "gpuHeat", name: "GPU", tip: tr("GPU temperature"), color: "--s2", optional: true } ] },
  { id: "net", title: tr("Network"), unit: "B/s", rate: true, series: [
    { key: "down", most: "downMost", name: tr("Download"), color: "--s1", soft: "--s1soft" },
    { key: "up", most: "upMost", name: tr("Upload"), color: "--s2", soft: "--s2soft" } ] },
];

let span = 600;          // seconds shown
let end = null;          // null: up to now, following it
let live = true;         // the last ten minutes, every second
let data = { columns: [], rows: [] };
let hover = null;
let fetching = 0;
let heatShown = false;   // whether this computer has shown a processor temperature since the page opened
let gpuShown = false;    // whether it has reported a graphics processor
let topSpeed = null;     // the top download speed, while its check is on
const shown = (x) => !x.optional || gpuShown;
const LONGEST = 366 * 86400;

const $ = (id) => document.getElementById(id);
const css = (name) => getComputedStyle(document.documentElement).getPropertyValue(name).trim();

function rate(v) {
  if (v == null) return "–";
  const units = ["B/s", "KB/s", "MB/s", "GB/s"];
  let i = 0;
  while (v >= 1000 && i < units.length - 1) { v /= 1024; i++; }
  return (v >= 100 || i === 0 ? v.toFixed(0) : v.toFixed(1)) + " " + units[i];
}
const percent = (v) => (v == null ? "–" : v.toFixed(0) + "%");
const gb = (b) => (b / 1073741824).toFixed(1);

function figure(chart, v) {
  if (v == null) return "–";
  if (chart.rate) return rate(v);
  return chart.unit === "%" ? v.toFixed(1) + "%" : v.toFixed(0) + " " + chart.unit;
}

function when(t, withDate) {
  const d = new Date(t * 1000);
  const time = d.toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: span <= 300 ? "2-digit" : undefined });
  return withDate ? d.toLocaleDateString([], { weekday: "short", day: "numeric", month: "short" }) + " " + time : time;
}

function build() {
  const holder = $("charts");
  for (const c of charts) {
    const box = document.createElement("div");
    box.className = c.optional ? "chart gpu-only" : "chart";
    box.hidden = !shown(c);
    const h = document.createElement("h2");
    h.textContent = c.title;
    if (c.series.length > 1 || c.series[0].most) {
      for (const s of c.series) {
        const key = document.createElement("span");
        key.className = s.optional ? "key gpu-only" : "key";
        key.hidden = !shown(s);
        const sw = document.createElement("span");
        sw.className = "swatch";
        sw.style.background = `var(${s.color})`;
        key.append(sw, document.createTextNode(s.most ? tr("{0} (shade: highest)", s.name) : s.name));
        h.append(key);
      }
    }
    const canvas = document.createElement("canvas");
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", tr("{0} over time; the table below has the figures", c.title));
    c.canvas = canvas;
    box.append(h, canvas);
    holder.append(box);
    attach(canvas);
  }
}

function column(name) { return data.columns.indexOf(name); }

function range() {
  const now = Date.now() / 1000;
  const to = end ?? now;
  return [to - span, to];
}

function draw() {
  const [from, to] = range();
  const ratio = window.devicePixelRatio || 1;
  for (const c of charts) {
    if (!shown(c)) continue;
    const cv = c.canvas;
    const w = cv.clientWidth, h = cv.clientHeight;
    if (cv.width !== Math.round(w * ratio) || cv.height !== Math.round(h * ratio)) {
      cv.width = Math.round(w * ratio); cv.height = Math.round(h * ratio);
    }
    const g = cv.getContext("2d");
    g.setTransform(ratio, 0, 0, ratio, 0, 0);
    g.clearRect(0, 0, w, h);
    const left = 54, right = w - 8, top = 6, bottom = h - 20;
    const x = (t) => left + ((t - from) / (to - from)) * (right - left);
    // The scale: fixed for percent, otherwise from the highest value in view.
    let most = c.max ?? 0;
    if (!c.max) {
      for (const row of data.rows) {
        if (row[0] < from || row[0] > to) continue;
        for (const s of c.series) for (const k of [s.key, s.most]) {
          const i = column(k); if (i >= 0 && row[i] != null) most = Math.max(most, row[i]);
        }
      }
      if (c.rate && topSpeed != null) most = Math.max(most, topSpeed);
      most = c.rate ? Math.max(most * 1.1, 1024) : Math.max(Math.ceil(most / 10) * 10, 10);
    }
    const y = (v) => bottom - (v / most) * (bottom - top);
    g.font = "11px system-ui, sans-serif";
    g.fillStyle = css("--ink2");
    g.strokeStyle = css("--grid");
    g.lineWidth = 1;
    for (let k = 0; k <= 4; k++) {
      const v = (most * k) / 4, yy = Math.round(y(v)) + 0.5;
      g.beginPath(); g.moveTo(left, yy); g.lineTo(right, yy); g.stroke();
      g.textAlign = "right"; g.textBaseline = "middle";
      g.fillText(c.rate ? rate(v).replace(" ", "") : v.toFixed(0) + (c.unit === "%" ? "%" : ""), left - 6, yy);
    }
    g.textBaseline = "top";
    const withDate = span > 86400 * 1.5;
    const ticks = Math.max(2, Math.floor((right - left) / (withDate ? 170 : 120)));
    for (let k = 0; k <= ticks; k++) {
      const t = from + ((to - from) * k) / ticks;
      g.textAlign = k === 0 ? "left" : k === ticks ? "right" : "center";
      g.fillText(when(t, withDate), x(t), bottom + 4);
    }
    if (c.rate && topSpeed != null) {
      // Dotted, so it is told from the lines by more than its colour.
      g.strokeStyle = css("--ink2");
      g.setLineDash([2, 4]);
      const yy = Math.round(y(topSpeed)) + 0.5;
      g.beginPath(); g.moveTo(left, yy); g.lineTo(right, yy); g.stroke();
      g.setLineDash([]);
    }
    const step = data.step || 1;
    let any = false;
    for (const s of c.series) {
      if (!shown(s)) continue;
      const iv = column(s.key), im = s.most ? column(s.most) : -1;
      if (iv < 0) continue;
      // The highest values as a soft shade above the average line.
      if (im >= 0) {
        g.fillStyle = css(s.soft);
        g.globalAlpha = 0.45;
        for (const row of data.rows) {
          if (row[im] == null || row[0] + step < from || row[0] > to) continue;
          const x0 = x(row[0]), x1 = Math.max(x(row[0] + step), x0 + 1);
          g.fillRect(x0, y(row[im]), x1 - x0, bottom - y(row[im]));
        }
        g.globalAlpha = 1;
      }
      g.strokeStyle = css(s.color);
      g.lineWidth = 2;
      g.lineJoin = "round";
      g.beginPath();
      let last = null;
      for (const row of data.rows) {
        const v = row[iv];
        if (row[0] < from - step || row[0] > to + step) continue;
        // A gap in the log leaves a gap in the line.
        if (v == null || (last != null && row[0] - last > step * 3)) { last = v == null ? null : row[0]; if (v != null) g.moveTo(x(row[0]), y(v)); continue; }
        if (last == null) g.moveTo(x(row[0]), y(v)); else g.lineTo(x(row[0]), y(v));
        last = row[0]; any = true;
      }
      g.stroke();
    }
    if (!any) {
      g.fillStyle = css("--ink2"); g.textAlign = "center"; g.textBaseline = "middle";
      g.fillText(c.id === "heat" && !heatShown ? tr("This computer does not show a processor temperature.") : tr("Nothing logged in this span."), (left + right) / 2, (top + bottom) / 2);
    }
    if (hover != null && hover >= from && hover <= to) {
      g.strokeStyle = css("--ink2"); g.lineWidth = 1;
      g.beginPath(); g.moveTo(Math.round(x(hover)) + 0.5, top); g.lineTo(Math.round(x(hover)) + 0.5, bottom); g.stroke();
    }
    c.geometry = { left, right, from, to };
  }
}

function nearest(t) {
  let best = null, gap = Infinity;
  for (const row of data.rows) { const d = Math.abs(row[0] - t); if (d < gap) { gap = d; best = row; } }
  return gap <= Math.max((data.step || 1) * 2, span / 200) ? best : null;
}

function showTip(ev, t) {
  const row = nearest(t), tip = $("tip");
  if (!row) { tip.style.display = "none"; return; }
  const lines = [when(row[0], true)];
  for (const c of charts) for (const s of c.series) {
    if (!shown(c) || !shown(s)) continue;
    const i = column(s.key); if (i < 0) continue;
    let text = `${s.tip || (c.series.length > 1 ? s.name : c.title)}: ${figure(c, row[i])}`;
    const m = s.most ? column(s.most) : -1;
    if (m >= 0 && row[m] != null && data.step > 1) text += tr(" (highest {0})", figure(c, row[m]));
    lines.push(text);
  }
  tip.textContent = "";
  lines.forEach((l, k) => { const d = document.createElement("div"); d.textContent = l; if (k === 0) d.style.fontWeight = "600"; tip.append(d); });
  tip.style.display = "block";
  const pad = 14, r = tip.getBoundingClientRect();
  tip.style.left = Math.min(ev.clientX + pad, innerWidth - r.width - 4) + "px";
  tip.style.top = Math.min(ev.clientY + pad, innerHeight - r.height - 4) + "px";
}

function timeAt(canvas, clientX) {
  const c = charts.find((c) => c.canvas === canvas), g = c.geometry, b = canvas.getBoundingClientRect();
  const share = Math.min(Math.max((clientX - b.left - g.left) / (g.right - g.left), 0), 1);
  return g.from + share * (g.to - g.from);
}

function setSpan(seconds, newEnd) {
  const now = Date.now() / 1000;
  span = Math.min(Math.max(seconds, 60), LONGEST);
  end = newEnd == null || newEnd >= now - 1 ? null : Math.max(newEnd, now - LONGEST + span);
  live = end == null && span <= 600;
  data.live = false;  // a new span is fetched whole
  for (const b of document.querySelectorAll(".bar button[data-span]")) b.setAttribute("aria-pressed", String(Number(b.dataset.span) === span && end == null));
  load();
}

function attach(canvas) {
  let dragging = null;
  // Plain scrolling moves the page; with Ctrl held it zooms the graphs.
  canvas.addEventListener("wheel", (ev) => {
    if (!ev.ctrlKey) return;
    ev.preventDefault();
    const t = timeAt(canvas, ev.clientX), [from, to] = range();
    const k = ev.deltaY < 0 ? 0.8 : 1.25, newSpan = Math.min(Math.max(span * k, 60), LONGEST);
    const share = (t - from) / (to - from);
    setSpan(newSpan, t + (1 - share) * newSpan);
  }, { passive: false });
  canvas.addEventListener("pointerdown", (ev) => { dragging = { x: ev.clientX, end: range()[1] }; canvas.setPointerCapture(ev.pointerId); });
  canvas.addEventListener("pointermove", (ev) => {
    if (dragging) {
      const g = charts.find((c) => c.canvas === canvas).geometry;
      const moved = ((ev.clientX - dragging.x) / (g.right - g.left)) * span;
      end = Math.min(dragging.end - moved, Date.now() / 1000);
      live = false;
      draw();
      return;
    }
    hover = timeAt(canvas, ev.clientX); draw(); showTip(ev, hover);
  });
  canvas.addEventListener("pointerup", () => { if (dragging) { dragging = null; setSpan(span, end); } });
  canvas.addEventListener("pointerleave", () => { hover = null; $("tip").style.display = "none"; draw(); });
  canvas.addEventListener("dblclick", () => setSpan(600, null));
}

async function get(path) {
  const r = await fetch(path, { cache: "no-store" });
  if (!r.ok) throw new Error(r.status);
  return r.json();
}

// The log's rows, each an average over its step, as one row a second in the live view's columns, from `from` up to
// but not including `before`.
function fromLog(log, columns, from, before) {
  const at = columns.map((name) => log.columns.indexOf(name));
  const step = log.step || 10;
  const rows = [];
  for (const row of log.rows) {
    for (let k = 0; k < step; k++) {
      const t = row[0] + k;
      if (t <= from || t >= before) continue;
      rows.push(at.map((i, n) => (n === 0 ? t : i >= 0 ? row[i] : null)));
    }
  }
  return rows;
}

async function load() {
  const mine = ++fetching;
  try {
    let fresh;
    if (live) {
      // Only the seconds since the last row are asked for; the rows older than the span are let go.
      const last = data.live && data.rows.length ? data.rows[data.rows.length - 1][0] : null;
      const now = Date.now() / 1000;
      const seconds = last == null ? Math.round(span) : Math.min(Math.round(span), Math.max(Math.ceil(now - last) + 2, 2));
      const got = await get(`/recent?seconds=${seconds}`);
      if (mine !== fetching) return;
      const kept = last == null ? [] : data.rows;
      const newest = kept.length ? kept[kept.length - 1][0] : -Infinity;
      let rows = kept.concat(got.rows.filter((r) => r[0] > newest));
      // After a restart the live readings hold only the seconds since; the rest of the span comes from the log.
      const first = rows.length ? rows[0][0] : now;
      if (last == null && first - (now - span) > 15) {
        try {
          const old = await get(`/history?from=${Math.floor(now - span)}&to=${Math.floor(first)}`);
          if (mine !== fetching) return;
          rows = fromLog(old, got.columns, now - span, first).concat(rows);
        } catch (_) { /* the live readings alone */ }
      }
      const oldest = (rows.length ? rows[rows.length - 1][0] : now) - span;
      fresh = { columns: got.columns, rows: rows.filter((r) => r[0] > oldest), live: true };
    } else {
      const [from, to] = range();
      const f = Math.floor(from), t = Math.min(Math.ceil(to), f + LONGEST);
      fresh = await get(`/history?from=${f}&to=${t}`);
    }
    if (mine !== fetching) return;
    data = fresh;
    draw();
    table();
  } catch (_) { /* the next tick tries again */ }
}

function table() {
  const holder = $("table");
  if (!holder.parentElement.open) return;
  const t = document.createElement("table");
  const names = { cpu: "CPU %", cpuMost: tr("CPU highest %"), ram: "RAM %", cpuHeat: "CPU °C", gpu: "GPU %", gpuMost: tr("GPU highest %"), gpuHeat: "GPU °C", down: tr("Download"), downMost: tr("Download highest"), up: tr("Upload"), upMost: tr("Upload highest") };
  const head = t.insertRow();
  for (const c of data.columns) { const th = document.createElement("th"); th.textContent = c === "at" ? tr("Time") : names[c] || c; head.append(th); }
  const rows = data.rows.slice(-300);
  for (const row of rows) {
    const line = t.insertRow();
    row.forEach((v, i) => {
      const name = data.columns[i];
      line.insertCell().textContent = i === 0 ? when(v, true) : name.startsWith("down") || name.startsWith("up") ? rate(v) : v == null ? "–" : v.toFixed(1);
    });
  }
  holder.replaceChildren(t);
}

/** What the tiles do not show: uptime, disk activity, waiting updates and stopped containers, as far as it is known. */
function more(n) {
  const said = [];
  if (n.uptime != null) {
    const days = Math.floor(n.uptime / 86400), hours = Math.floor((n.uptime % 86400) / 3600), minutes = Math.floor((n.uptime % 3600) / 60);
    said.push(days > 0 ? tr("Up {0} d {1} h", days, hours) : tr("Up {0} h {1} min", hours, minutes));
  }
  if (n.diskRead != null) said.push(tr("Disk: read {0}, write {1}", rate(n.diskRead), rate(n.diskWrite)));
  if (n.updates > 0) said.push(tr("Updates waiting: {0}", n.updates));
  if (n.restart) said.push(tr("Restart needed"));
  const stopped = (n.containers || []).filter((c) => c.state === "stopped").map((c) => c.name);
  if (stopped.length) said.push(tr("Containers stopped: {0}", stopped.length > 5 ? stopped.length : stopped.join(", ")));
  return said;
}

/** The names of what is in trouble, by the same marks as the alerts (drives.rs). */
function trouble(n) {
  const low = (n.drives || []).filter((d) => d.low);
  const ill = [...(n.disks || []), ...(n.arrays || [])].filter((d) => d.health !== "good");
  const failed = (n.containers || []).filter((c) => c.state !== "stopped");
  const blind = { disks: tr("disk health cannot be read"), containers: tr("Docker or Podman does not answer") };
  blind.helper = tr("the helper is not running");
  const unseen = (b) => blind[b] || (b.startsWith("disk ") ? tr("{0}: health cannot be read", b.slice(5)) : "");
  return [...(n.blind || []).map(unseen).filter(Boolean), ...low.map((d) => `${d.name} (${gb(d.free)} GB)`), ...ill.map((d) => d.name), ...failed.map((c) => c.name)];
}

async function tick() {
  try {
    const n = await get("/now");
    $("host").textContent = n.host || "Taskbar System HUD";
    $("about").textContent = [n.processor, n.memory && n.memory + " RAM", n.connection].filter(Boolean).join(" · ");
    $("t-cpu").textContent = percent(n.cpu);
    $("t-heat").textContent = n.cpuHeat == null ? " " : n.cpuHeat.toFixed(0) + " °C";
    if (n.cpuHeat != null) heatShown = true;
    if (n.gpu != null && !gpuShown) {
      gpuShown = true;
      for (const e of document.querySelectorAll(".gpu-only")) e.hidden = false;
    }
    $("t-gpu").textContent = percent(n.gpu);
    $("t-gpu2").textContent = [n.gpuHeat == null ? null : n.gpuHeat.toFixed(0) + " °C", n.gpuTotal ? tr("{0} of {1} GB", gb(n.gpuUsed), gb(n.gpuTotal)) : null].filter(Boolean).join(" · ") || " ";
    $("t-ram").textContent = percent(n.ram);
    $("t-ram2").textContent = n.ramTotal ? tr("{0} of {1} GB", gb(n.ramUsed), gb(n.ramTotal)) : " ";
    $("t-down").textContent = rate(n.down);
    topSpeed = n.netTop ?? null;
    $("t-top").textContent = topSpeed == null ? " " : tr("Top speed {0}", rate(topSpeed));
    $("more").textContent = more(n).join(" · ");
    const look = trouble(n);
    $("trouble").textContent = look.length ? "⚠ " + tr("Needs a look: {0}", look.join(", ")) : "";
    $("t-up").textContent = rate(n.up);
    document.title = `${n.host || "Taskbar System HUD"} · CPU ${percent(n.cpu)}`;
  } catch (_) { $("about").textContent = tr("The computer is not answering."); }
  if (live) load(); else if (end == null && Date.now() % 30000 < 1000) load(); else draw();
}

for (const b of document.querySelectorAll(".bar button[data-span]")) b.addEventListener("click", () => setSpan(Number(b.dataset.span), null));
$("zoom-in").addEventListener("click", () => { const [, to] = range(); setSpan(span * 0.5, end == null ? null : to - span * 0.25); });
$("zoom-out").addEventListener("click", () => { const [, to] = range(); setSpan(span * 2, end == null ? null : to + span * 0.5); });
document.querySelector("details").addEventListener("toggle", table);
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", draw);
addEventListener("resize", draw);
for (const t of document.querySelectorAll(".tile .small")) if (t.textContent === "bytes a second") t.textContent = " ";
document.documentElement.lang = { en: "en", zh: "zh-Hans", es: "es", de: "de", fr: "fr", ja: "ja" }[LANG];
for (const e of document.querySelectorAll("[data-t]")) e.textContent = tr(e.textContent);
for (const e of document.querySelectorAll("[data-t-label]")) e.setAttribute("aria-label", tr(e.getAttribute("aria-label")));
if (LANG !== "en") $("machine").textContent = tr("Translated by machine and not yet checked by a native speaker.");
build();
tick();
setInterval(tick, 1000);
