"use strict";
// The meters' web page: live figures, and graphs of the log that zoom and move. It only reads from its own address.

// The page in five more languages, chosen from the browser's own list; English otherwise. Each text is found by its
// English form. The translations were made by machine, and the page says so. Kept as plain JSON for the test in lang.rs.
const WORDS = {
 "zh": {
  "Only the last 300 rows are shown here.": "这里只显示最后 300 行。",
  "The log also keeps a diary of what changed. The diary holds the names of your computers and devices.": "日志还附有变化记录，记下发生了哪些变化。变化记录中有你的电脑和设备的名称。",
  "{0}: {1}% of its rated life used": "{0}：已用额定寿命的 {1}%",
  "Diary": "变化记录",
  "Earlier": "更早",
  "Later": "更晚",
  "Day": "日",
  "Month": "月",
  "Date": "日期",
  "Contact us": "联系我们",
  "the helper is not running": "辅助程序未运行",
  "{0}: health cannot be read": "{0}：无法读取健康状况",
  "disk health cannot be read": "无法读取磁盘健康状况",
  "Docker or Podman does not answer": "Docker 或 Podman 没有响应",
  "Running for {0} d {1} h": "已运行 {0} 天 {1} 小时",
  "Running for {0} h {1} min": "已运行 {0} 小时 {1} 分钟",
  "Disk: read {0}, write {1}": "磁盘：读取 {0}，写入 {1}",
  "Updates waiting: {0}": "待安装的更新：{0}",
  "Restart needed": "需要重启",
  "Battery {0}%": "电池 {0}%",
  "battery worn ({0}%)": "电池老化（{0}%）",
  "Battery {0}%, plugged in": "电池 {0}%，已接通电源",
  "UPS {0}%, on mains power": "UPS {0}%，市电正常",
  "UPS {0}%, power out": "UPS {0}%，已停电",
  "Some readings are missing now.": "部分读数目前缺失。",
  "Containers stopped: {0}": "已停止的容器：{0}",
  "Needs attention: {0}": "需要注意：{0}",
  "Top speed {0}": "最高网速 {0}",
  "Loading…": "正在加载…",
  "Download": "下载",
  "Upload": "上传",
  "Period shown": "显示的时间段",
  "Live": "实时",
  "1 hour": "1 小时",
  "24 hours": "24 小时",
  "7 days": "7 天",
  "30 days": "30 天",
  "1 year": "1 年",
  "Zoom in": "放大",
  "Zoom out": "缩小",
  "Hold Ctrl and scroll to zoom. Drag to move. Double-click to go back to live.": "按住 Ctrl 并滚动可缩放。拖动可移动。双击可返回实时。",
  "The readings as a table": "以表格显示读数",
  "Taskbar System HUD · this page shows readings and changes nothing": "Taskbar System HUD · 此页面只显示读数，不更改任何内容",
  "Translated by machine and not yet checked by a native speaker.": "本译文由机器翻译，尚未经母语人士核对。",
  "Power": "功耗",
  "Power about {0}": "功耗约 {0}",
  "Energy used: about {0}": "用电量：约 {0}",
  "Energy used in the {1} with a power reading: about {0}": "有功耗读数的 {1} 内的用电量：约 {0}",
  "{0} h {1} min": "{0} 小时 {1} 分钟",
  "{0} min": "{0} 分钟",
  "Measured for the whole computer, by its battery or its own power meter.": "整台电脑的实测值，来自电池或电脑自带的功率计。",
  "Estimated: the processor and graphics report the power they use. The rest was learned while on battery.": "估算值：处理器和显卡报告自身的功耗。其余部分由电池供电时的数据推算。",
  "Estimated: the processor and graphics report the power they use. The rest is a typical amount.": "估算值：处理器和显卡报告自身的功耗。其余部分为典型值。",
  "Rough estimate: it is worked out only from how busy the processor is. Nothing is measured.": "粗略估算：仅根据处理器的繁忙程度推算。没有任何实测。",
  "Worked out in more than one way: measured, or estimated from the chips or the processor's load.": "得出方式不止一种：实测，或根据芯片或处理器负载估算。",
  "Temperature": "温度",
  "Network": "网络",
  "Average": "平均",
  "In use": "已用",
  "CPU temperature": "CPU 温度",
  "GPU temperature": "GPU 温度",
  "{0} (shaded: highest)": "{0}（阴影：最高）",
  "{0} over time. The table below has the numbers.": "{0} 随时间的变化。下方表格列出了数值。",
  "This computer does not show a processor temperature.": "这台电脑不显示处理器温度。",
  "There are no readings in this period.": "此时间段内没有读数。",
  " (highest {0})": "（最高 {0}）",
  "Time": "时间",
  "CPU highest %": "CPU 最高 %",
  "GPU highest %": "GPU 最高 %",
  "Download highest": "下载最高",
  "Upload highest": "上传最高",
  "{0} of {1} GB": "{0} / {1} GB",
  "The computer is not answering.": "这台电脑没有响应。",
  "Router": "路由器",
  "Internet": "互联网",
  "{0}: no answer": "{0}：没有响应",
  "{0}: not known": "{0}：未知",
  "{0}: works": "{0}：正常",
  "{0} {1} ms": "{0} {1} 毫秒",
  "{0} {1} ms ({2}% lost)": "{0} {1} 毫秒（丢失 {2}%）",
  "{0}: not running": "{0}：未运行",
  "Running: {0}": "正在运行：{0}",
  "Computers": "电脑",
  "No answer yet": "尚无响应",
  "No answer for {0} min": "已有 {0} 分钟无响应",
  "No answer for {0} h {1} min": "已有 {0} 小时 {1} 分钟无响应",
  "No answer for {0} d {1} h": "已有 {0} 天 {1} 小时无响应",
  "Antivirus off": "防病毒软件已关闭",
  "Antivirus needs attention": "防病毒软件需要注意",
  "Firewall off": "防火墙已关闭"
 },
 "es": {
  "Only the last 300 rows are shown here.": "Aquí se muestran solo las últimas 300 filas.",
  "The log also keeps a diary of what changed. The diary holds the names of your computers and devices.": "El registro lleva también un diario de lo que cambió. El diario contiene los nombres de sus equipos y dispositivos.",
  "{0}: {1}% of its rated life used": "{0}: {1}% de su vida útil prevista usado",
  "Diary": "Diario",
  "Earlier": "Anterior",
  "Later": "Siguiente",
  "Day": "Día",
  "Month": "Mes",
  "Date": "Fecha",
  "Contact us": "Contacto",
  "the helper is not running": "el ayudante no está en ejecución",
  "{0}: health cannot be read": "{0}: no se puede leer su estado",
  "disk health cannot be read": "no se puede leer el estado de los discos",
  "Docker or Podman does not answer": "Docker o Podman no responde",
  "Running for {0} d {1} h": "Encendido hace {0} d {1} h",
  "Running for {0} h {1} min": "Encendido hace {0} h {1} min",
  "Disk: read {0}, write {1}": "Disco: lee {0}, escribe {1}",
  "Updates waiting: {0}": "Actualizaciones pendientes: {0}",
  "Restart needed": "Hay que reiniciar",
  "Battery {0}%": "Batería {0}%",
  "battery worn ({0}%)": "batería desgastada ({0}%)",
  "Battery {0}%, plugged in": "Batería {0}%, enchufado",
  "UPS {0}%, on mains power": "UPS {0}%, con corriente",
  "UPS {0}%, power out": "UPS {0}%, sin corriente",
  "Some readings are missing now.": "Ahora faltan algunas lecturas.",
  "Containers stopped: {0}": "Contenedores detenidos: {0}",
  "Needs attention: {0}": "Requiere atención: {0}",
  "Top speed {0}": "Velocidad máxima {0}",
  "Loading…": "Cargando…",
  "Download": "Descarga",
  "Upload": "Subida",
  "Period shown": "Periodo mostrado",
  "Live": "En vivo",
  "1 hour": "1 hora",
  "24 hours": "24 horas",
  "7 days": "7 días",
  "30 days": "30 días",
  "1 year": "1 año",
  "Zoom in": "Acercar",
  "Zoom out": "Alejar",
  "Hold Ctrl and scroll to zoom. Drag to move. Double-click to go back to live.": "Mantenga presionada la tecla Ctrl y desplácese para hacer zoom. Arrastre para mover. Haga doble clic para volver a En vivo.",
  "The readings as a table": "Las lecturas en una tabla",
  "Taskbar System HUD · this page shows readings and changes nothing": "Taskbar System HUD · esta página muestra lecturas y no cambia nada",
  "Translated by machine and not yet checked by a native speaker.": "Traducido por máquina y aún no revisado por un hablante nativo.",
  "Power": "Consumo",
  "Power about {0}": "Consumo: unos {0}",
  "Energy used: about {0}": "Energía usada: unos {0}",
  "Energy used in the {1} with a power reading: about {0}": "Energía usada en el tiempo con lectura de consumo ({1}): unos {0}",
  "{0} h {1} min": "{0} h {1} min",
  "{0} min": "{0} min",
  "Measured for the whole computer, by its battery or its own power meter.": "Medido para todo el equipo, por su batería o su propio medidor de consumo.",
  "Estimated: the processor and graphics report the power they use. The rest was learned while on battery.": "Estimado: el procesador y el chip gráfico informan de su consumo. El resto se aprendió al usar la batería.",
  "Estimated: the processor and graphics report the power they use. The rest is a typical amount.": "Estimado: el procesador y el chip gráfico informan de su consumo. El resto es una cantidad típica.",
  "Rough estimate: it is worked out only from how busy the processor is. Nothing is measured.": "Estimación aproximada: se calcula solo a partir de la carga del procesador. No se mide nada.",
  "Worked out in more than one way: measured, or estimated from the chips or the processor's load.": "Obtenido de más de una forma: medido, o estimado a partir de los chips o de la carga del procesador.",
  "Temperature": "Temperatura",
  "Network": "Red",
  "Average": "Promedio",
  "In use": "En uso",
  "CPU temperature": "Temperatura de la CPU",
  "GPU temperature": "Temperatura de la GPU",
  "{0} (shaded: highest)": "{0} (sombreado: máximo)",
  "{0} over time. The table below has the numbers.": "{0} a lo largo del tiempo. La tabla de abajo tiene los números.",
  "This computer does not show a processor temperature.": "Este equipo no muestra la temperatura del procesador.",
  "There are no readings in this period.": "No hay lecturas en este periodo.",
  " (highest {0})": " (máximo {0})",
  "Time": "Hora",
  "CPU highest %": "CPU máximo %",
  "GPU highest %": "GPU máximo %",
  "Download highest": "Descarga máxima",
  "Upload highest": "Subida máxima",
  "{0} of {1} GB": "{0} de {1} GB",
  "The computer is not answering.": "El equipo no responde.",
  "Router": "Router",
  "Internet": "Internet",
  "{0}: no answer": "{0}: sin respuesta",
  "{0}: not known": "{0}: no se sabe",
  "{0}: works": "{0}: funciona",
  "{0} {1} ms": "{0} {1} ms",
  "{0} {1} ms ({2}% lost)": "{0} {1} ms ({2}% perdido)",
  "{0}: not running": "{0}: no está en ejecución",
  "Running: {0}": "En ejecución: {0}",
  "Computers": "Equipos",
  "No answer yet": "Aún sin respuesta",
  "No answer for {0} min": "Sin respuesta: {0} min",
  "No answer for {0} h {1} min": "Sin respuesta: {0} h {1} min",
  "No answer for {0} d {1} h": "Sin respuesta: {0} d {1} h",
  "Antivirus off": "Antivirus desactivado",
  "Antivirus needs attention": "Antivirus requiere atención",
  "Firewall off": "Firewall desactivado"
 },
 "de": {
  "Only the last 300 rows are shown here.": "Hier stehen nur die letzten 300 Zeilen.",
  "The log also keeps a diary of what changed. The diary holds the names of your computers and devices.": "Zum Protokoll gehört auch ein Tagebuch darüber, was sich geändert hat. Das Tagebuch enthält die Namen Ihrer Computer und Geräte.",
  "{0}: {1}% of its rated life used": "{0}: {1} % der vorgesehenen Lebensdauer verbraucht",
  "Diary": "Tagebuch",
  "Earlier": "Früher",
  "Later": "Später",
  "Day": "Tag",
  "Month": "Monat",
  "Date": "Datum",
  "Contact us": "Kontakt",
  "the helper is not running": "das Hilfsprogramm läuft nicht",
  "{0}: health cannot be read": "{0}: Zustand nicht lesbar",
  "disk health cannot be read": "Zustand der Datenträger nicht lesbar",
  "Docker or Podman does not answer": "Docker oder Podman antwortet nicht",
  "Running for {0} d {1} h": "Läuft seit {0} T. {1} Std.",
  "Running for {0} h {1} min": "Läuft seit {0} Std. {1} Min.",
  "Disk: read {0}, write {1}": "Datenträger: liest {0}, schreibt {1}",
  "Updates waiting: {0}": "Updates stehen aus: {0}",
  "Restart needed": "Neustart nötig",
  "Battery {0}%": "Akku {0} %",
  "battery worn ({0}%)": "Akku verschlissen ({0} %)",
  "Battery {0}%, plugged in": "Akku {0} %, am Stromnetz",
  "UPS {0}%, on mains power": "USV {0} %, am Stromnetz",
  "UPS {0}%, power out": "USV {0} %, Stromausfall",
  "Some readings are missing now.": "Einige Messwerte fehlen zurzeit.",
  "Containers stopped: {0}": "Gestoppte Container: {0}",
  "Needs attention: {0}": "Braucht Aufmerksamkeit: {0}",
  "Top speed {0}": "Höchstgeschwindigkeit {0}",
  "Loading…": "Wird geladen…",
  "Download": "Download",
  "Upload": "Upload",
  "Period shown": "Gezeigter Zeitraum",
  "Live": "Live",
  "1 hour": "1 Stunde",
  "24 hours": "24 Stunden",
  "7 days": "7 Tage",
  "30 days": "30 Tage",
  "1 year": "1 Jahr",
  "Zoom in": "Vergrößern",
  "Zoom out": "Verkleinern",
  "Hold Ctrl and scroll to zoom. Drag to move. Double-click to go back to live.": "Zum Zoomen Strg halten und scrollen. Zum Verschieben ziehen. Zurück zu „Live“ mit Doppelklick.",
  "The readings as a table": "Die Messwerte als Tabelle",
  "Taskbar System HUD · this page shows readings and changes nothing": "Taskbar System HUD · diese Seite zeigt Messwerte und ändert nichts",
  "Translated by machine and not yet checked by a native speaker.": "Maschinell übersetzt und noch nicht von Muttersprachlern geprüft.",
  "Power": "Stromverbrauch",
  "Power about {0}": "Stromverbrauch etwa {0}",
  "Energy used: about {0}": "Verbrauchte Energie: etwa {0}",
  "Energy used in the {1} with a power reading: about {0}": "Verbrauchte Energie: etwa {0} (Stromverbrauch bekannt für {1})",
  "{0} h {1} min": "{0} Std. {1} Min.",
  "{0} min": "{0} Min.",
  "Measured for the whole computer, by its battery or its own power meter.": "Für den ganzen Computer gemessen, von seinem Akku oder seinem eigenen Strommesser.",
  "Estimated: the processor and graphics report the power they use. The rest was learned while on battery.": "Geschätzt: Prozessor und Grafik melden ihren Verbrauch. Der Rest wurde im Akkubetrieb gelernt.",
  "Estimated: the processor and graphics report the power they use. The rest is a typical amount.": "Geschätzt: Prozessor und Grafik melden ihren Verbrauch. Der Rest ist ein typischer Wert.",
  "Rough estimate: it is worked out only from how busy the processor is. Nothing is measured.": "Grobe Schätzung: Sie wird nur aus der Auslastung des Prozessors berechnet. Nichts ist gemessen.",
  "Worked out in more than one way: measured, or estimated from the chips or the processor's load.": "Auf mehrere Arten ermittelt: gemessen, oder aus den Chips oder der Auslastung des Prozessors geschätzt.",
  "Temperature": "Temperatur",
  "Network": "Netzwerk",
  "Average": "Durchschnitt",
  "In use": "Belegt",
  "CPU temperature": "CPU-Temperatur",
  "GPU temperature": "GPU-Temperatur",
  "{0} (shaded: highest)": "{0} (schattiert: Höchstwert)",
  "{0} over time. The table below has the numbers.": "{0} im Zeitverlauf. Die Tabelle unten enthält die Zahlen.",
  "This computer does not show a processor temperature.": "Dieser Computer zeigt keine Prozessortemperatur.",
  "There are no readings in this period.": "In diesem Zeitraum gibt es keine Messwerte.",
  " (highest {0})": " (Höchstwert {0})",
  "Time": "Zeit",
  "CPU highest %": "CPU, Höchstwert %",
  "GPU highest %": "GPU, Höchstwert %",
  "Download highest": "Download, Höchstwert",
  "Upload highest": "Upload, Höchstwert",
  "{0} of {1} GB": "{0} von {1} GB",
  "The computer is not answering.": "Der Computer antwortet nicht.",
  "Router": "Router",
  "Internet": "Internet",
  "{0}: no answer": "{0}: keine Antwort",
  "{0}: not known": "{0}: nicht bekannt",
  "{0}: works": "{0}: in Ordnung",
  "{0} {1} ms": "{0} {1} ms",
  "{0} {1} ms ({2}% lost)": "{0} {1} ms ({2} % verloren)",
  "{0}: not running": "{0}: läuft nicht",
  "Running: {0}": "Läuft: {0}",
  "Computers": "Computer",
  "No answer yet": "Noch keine Antwort",
  "No answer for {0} min": "Keine Antwort: {0} Min.",
  "No answer for {0} h {1} min": "Keine Antwort: {0} Std. {1} Min.",
  "No answer for {0} d {1} h": "Keine Antwort: {0} T. {1} Std.",
  "Antivirus off": "Virenschutz aus",
  "Antivirus needs attention": "Virenschutz braucht Aufmerksamkeit",
  "Firewall off": "Firewall aus"
 },
 "fr": {
  "Only the last 300 rows are shown here.": "Seules les 300 dernières lignes sont affichées ici.",
  "The log also keeps a diary of what changed. The diary holds the names of your computers and devices.": "Le journal tient aussi un carnet de ce qui a changé. Ce carnet contient les noms de vos ordinateurs et appareils.",
  "{0}: {1}% of its rated life used": "{0} : {1} % de sa durée de vie prévue utilisés",
  "Diary": "Carnet",
  "Earlier": "Avant",
  "Later": "Après",
  "Day": "Jour",
  "Month": "Mois",
  "Date": "Date",
  "Contact us": "Nous contacter",
  "the helper is not running": "le programme auxiliaire n'est pas en marche",
  "{0}: health cannot be read": "{0} : son état ne peut pas être lu",
  "disk health cannot be read": "l'état des disques ne peut pas être lu",
  "Docker or Podman does not answer": "Docker ou Podman ne répond pas",
  "Running for {0} d {1} h": "En marche depuis {0} j {1} h",
  "Running for {0} h {1} min": "En marche depuis {0} h {1} min",
  "Disk: read {0}, write {1}": "Disque : lit {0}, écrit {1}",
  "Updates waiting: {0}": "Mises à jour : {0}",
  "Restart needed": "Redémarrage requis",
  "Battery {0}%": "Batterie {0} %",
  "battery worn ({0}%)": "batterie usée ({0} %)",
  "Battery {0}%, plugged in": "Batterie {0} %, sur secteur",
  "UPS {0}%, on mains power": "Onduleur {0} %, sur secteur",
  "UPS {0}%, power out": "Onduleur {0} %, coupure de courant",
  "Some readings are missing now.": "Des mesures manquent en ce moment.",
  "Containers stopped: {0}": "Conteneurs arrêtés : {0}",
  "Needs attention: {0}": "À vérifier : {0}",
  "Top speed {0}": "Débit maximal {0}",
  "Loading…": "Chargement…",
  "Download": "Réception",
  "Upload": "Envoi",
  "Period shown": "Période affichée",
  "Live": "En direct",
  "1 hour": "1 heure",
  "24 hours": "24 heures",
  "7 days": "7 jours",
  "30 days": "30 jours",
  "1 year": "1 an",
  "Zoom in": "Zoom avant",
  "Zoom out": "Zoom arrière",
  "Hold Ctrl and scroll to zoom. Drag to move. Double-click to go back to live.": "Maintenez Ctrl et faites défiler pour zoomer. Faites glisser pour déplacer. Double-cliquez pour revenir en direct.",
  "The readings as a table": "Les mesures sous forme de tableau",
  "Taskbar System HUD · this page shows readings and changes nothing": "Taskbar System HUD · cette page affiche des mesures et ne modifie rien",
  "Translated by machine and not yet checked by a native speaker.": "Traduction automatique, pas encore vérifiée par un locuteur natif.",
  "Power": "Puissance",
  "Power about {0}": "Puissance : environ {0}",
  "Energy used: about {0}": "Énergie utilisée : environ {0}",
  "Energy used in the {1} with a power reading: about {0}": "Énergie utilisée pendant les {1} avec une mesure de puissance : environ {0}",
  "{0} h {1} min": "{0} h {1} min",
  "{0} min": "{0} min",
  "Measured for the whole computer, by its battery or its own power meter.": "Mesuré pour tout l'ordinateur, par sa batterie ou son propre wattmètre.",
  "Estimated: the processor and graphics report the power they use. The rest was learned while on battery.": "Estimé : le processeur et la puce graphique indiquent leur consommation. Le reste a été appris sur batterie.",
  "Estimated: the processor and graphics report the power they use. The rest is a typical amount.": "Estimé : le processeur et la puce graphique indiquent leur consommation. Le reste est une valeur typique.",
  "Rough estimate: it is worked out only from how busy the processor is. Nothing is measured.": "Estimation grossière, calculée seulement d'après la charge du processeur. Rien n'est mesuré.",
  "Worked out in more than one way: measured, or estimated from the chips or the processor's load.": "Obtenu de plusieurs façons : mesuré, ou estimé d'après les puces ou la charge du processeur.",
  "Temperature": "Température",
  "Network": "Réseau",
  "Average": "Moyenne",
  "In use": "Utilisée",
  "CPU temperature": "Température du processeur",
  "GPU temperature": "Température du GPU",
  "{0} (shaded: highest)": "{0} (ombré : maximum)",
  "{0} over time. The table below has the numbers.": "{0} au fil du temps. Le tableau ci-dessous donne les nombres.",
  "This computer does not show a processor temperature.": "Cet ordinateur n'affiche pas de température du processeur.",
  "There are no readings in this period.": "Il n'y a aucune mesure dans cette période.",
  " (highest {0})": " (maximum {0})",
  "Time": "Heure",
  "CPU highest %": "CPU maximum %",
  "GPU highest %": "GPU maximum %",
  "Download highest": "Réception maximale",
  "Upload highest": "Envoi maximal",
  "{0} of {1} GB": "{0} sur {1} GB",
  "The computer is not answering.": "L'ordinateur ne répond pas.",
  "Router": "Routeur",
  "Internet": "Internet",
  "{0}: no answer": "{0} : pas de réponse",
  "{0}: not known": "{0} : inconnu",
  "{0}: works": "{0} : fonctionne",
  "{0} {1} ms": "{0} {1} ms",
  "{0} {1} ms ({2}% lost)": "{0} {1} ms ({2} % perdus)",
  "{0}: not running": "{0} : pas en marche",
  "Running: {0}": "En marche : {0}",
  "Computers": "Ordinateurs",
  "No answer yet": "Pas encore de réponse",
  "No answer for {0} min": "Sans réponse : {0} min",
  "No answer for {0} h {1} min": "Sans réponse : {0} h {1} min",
  "No answer for {0} d {1} h": "Sans réponse : {0} j {1} h",
  "Antivirus off": "Antivirus désactivé",
  "Antivirus needs attention": "Antivirus : à vérifier",
  "Firewall off": "Pare-feu désactivé"
 },
 "ja": {
  "Only the last 300 rows are shown here.": "ここには最後の 300 行だけを表示しています。",
  "The log also keeps a diary of what changed. The diary holds the names of your computers and devices.": "ログには、変わったことを書き留める日誌も付いています。日誌には、コンピューターと機器の名前が入ります。",
  "{0}: {1}% of its rated life used": "{0}: 定格寿命の {1}% を使用",
  "Diary": "日誌",
  "Earlier": "前へ",
  "Later": "次へ",
  "Day": "日",
  "Month": "月",
  "Date": "日付",
  "Contact us": "お問い合わせ",
  "the helper is not running": "ヘルパーが動作していません",
  "{0}: health cannot be read": "{0}: 状態を読み取れません",
  "disk health cannot be read": "ディスクの状態を読み取れません",
  "Docker or Podman does not answer": "Docker または Podman が応答しません",
  "Running for {0} d {1} h": "起動から {0} 日 {1} 時間",
  "Running for {0} h {1} min": "起動から {0} 時間 {1} 分",
  "Disk: read {0}, write {1}": "ディスク: 読み取り {0}、書き込み {1}",
  "Updates waiting: {0}": "インストール待ちの更新: {0}",
  "Restart needed": "再起動が必要",
  "Battery {0}%": "バッテリー {0}%",
  "battery worn ({0}%)": "バッテリー劣化 ({0}%)",
  "Battery {0}%, plugged in": "バッテリー {0}%、電源接続",
  "UPS {0}%, on mains power": "UPS {0}%、電源接続",
  "UPS {0}%, power out": "UPS {0}%、停電中",
  "Some readings are missing now.": "現在、一部の測定値がありません。",
  "Containers stopped: {0}": "停止中のコンテナー: {0}",
  "Needs attention: {0}": "要確認: {0}",
  "Top speed {0}": "最高速度 {0}",
  "Loading…": "読み込み中…",
  "Download": "ダウンロード",
  "Upload": "アップロード",
  "Period shown": "表示する期間",
  "Live": "ライブ",
  "1 hour": "1 時間",
  "24 hours": "24 時間",
  "7 days": "7 日",
  "30 days": "30 日",
  "1 year": "1 年",
  "Zoom in": "拡大",
  "Zoom out": "縮小",
  "Hold Ctrl and scroll to zoom. Drag to move. Double-click to go back to live.": "Ctrl を押しながらスクロールすると、拡大・縮小します。ドラッグで移動します。ダブルクリックでライブに戻ります。",
  "The readings as a table": "測定値を表で表示",
  "Taskbar System HUD · this page shows readings and changes nothing": "Taskbar System HUD · このページは測定値を表示するだけで、何も変更しません",
  "Translated by machine and not yet checked by a native speaker.": "機械翻訳です。ネイティブ スピーカーによる確認はまだです。",
  "Power": "消費電力",
  "Power about {0}": "消費電力 約 {0}",
  "Energy used: about {0}": "使用電力量: 約 {0}",
  "Energy used in the {1} with a power reading: about {0}": "消費電力の値がある {1}の使用電力量: 約 {0}",
  "{0} h {1} min": "{0} 時間 {1} 分",
  "{0} min": "{0} 分",
  "Measured for the whole computer, by its battery or its own power meter.": "コンピューター全体の実測値です (バッテリーまたは内蔵の電力計による)。",
  "Estimated: the processor and graphics report the power they use. The rest was learned while on battery.": "推定値: プロセッサとグラフィックスは、使った電力を報告します。残りは、バッテリー動作中に学習した値です。",
  "Estimated: the processor and graphics report the power they use. The rest is a typical amount.": "推定値: プロセッサとグラフィックスは、使った電力を報告します。残りは標準的な値です。",
  "Rough estimate: it is worked out only from how busy the processor is. Nothing is measured.": "大まかな推定値: プロセッサの負荷だけから計算しています。実際に測定した値ではありません。",
  "Worked out in more than one way: measured, or estimated from the chips or the processor's load.": "複数の方法で求めた値です。実測か、チップまたはプロセッサの負荷からの推定です。",
  "Temperature": "温度",
  "Network": "ネットワーク",
  "Average": "平均",
  "In use": "使用中",
  "CPU temperature": "CPU 温度",
  "GPU temperature": "GPU 温度",
  "{0} (shaded: highest)": "{0} (薄い色の部分: 最高)",
  "{0} over time. The table below has the numbers.": "{0} の推移。数値は下の表にあります。",
  "This computer does not show a processor temperature.": "このコンピューターはプロセッサの温度を表示しません。",
  "There are no readings in this period.": "この期間に測定値はありません。",
  " (highest {0})": " (最高 {0})",
  "Time": "時刻",
  "CPU highest %": "CPU 最高 %",
  "GPU highest %": "GPU 最高 %",
  "Download highest": "ダウンロード最高",
  "Upload highest": "アップロード最高",
  "{0} of {1} GB": "{1} GB 中 {0} GB",
  "The computer is not answering.": "コンピューターが応答しません。",
  "Router": "ルーター",
  "Internet": "インターネット",
  "{0}: no answer": "{0}: 応答なし",
  "{0}: not known": "{0}: 不明",
  "{0}: works": "{0}: 正常",
  "{0} {1} ms": "{0} {1} ms",
  "{0} {1} ms ({2}% lost)": "{0} {1} ms (損失 {2}%)",
  "{0}: not running": "{0}: 停止中",
  "Running: {0}": "動作中: {0}",
  "Computers": "コンピューター",
  "No answer yet": "まだ応答なし",
  "No answer for {0} min": "応答なし: {0} 分",
  "No answer for {0} h {1} min": "応答なし: {0} 時間 {1} 分",
  "No answer for {0} d {1} h": "応答なし: {0} 日 {1} 時間",
  "Antivirus off": "ウイルス対策オフ",
  "Antivirus needs attention": "ウイルス対策の確認が必要",
  "Firewall off": "ファイアウォール オフ"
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
  { id: "gpu", title: "GPU", unit: "%", max: 100, optional: "gpu", series: [{ key: "gpu", most: "gpuMost", name: tr("Average"), color: "--s1", soft: "--s1soft" }] },
  { id: "heat", title: tr("Temperature"), unit: "°C", series: [
    { key: "cpuHeat", name: "CPU", tip: tr("CPU temperature"), color: "--s1" },
    { key: "gpuHeat", name: "GPU", tip: tr("GPU temperature"), color: "--s2", optional: "gpu" } ] },
  { id: "net", title: tr("Network"), unit: "B/s", rate: true, series: [
    { key: "down", most: "downMost", name: tr("Download"), color: "--s1", soft: "--s1soft" },
    { key: "up", most: "upMost", name: tr("Upload"), color: "--s2", soft: "--s2soft" } ] },
  // Shown once the computer has said what it draws, now or in the span.
  { id: "power", title: tr("Power"), unit: "W", optional: "power", series: [{ key: "watts", name: tr("Average"), color: "--s1" }] },
];

let span = 600;          // seconds shown
let end = null;          // null: up to now, following it
let live = true;         // the last ten minutes, every second
let data = { columns: [], rows: [] };
let hover = null;
let fetching = 0;
let noHeat = false;      // whether it answers now and gives no processor temperature
let heatShown = false;   // whether this computer has shown a processor temperature since the page opened
let gpuShown = false;    // whether it has reported a graphics processor
let powerShown = false;  // whether it has said what it draws
let drawn = null;        // how it says so now
let topSpeed = null;     // the top download speed, while its check is on
let listed = [];         // the other computers in this one's list, as /others gives them
let sure = false;        // whether that list is known: just after its start the program has not read it yet
let chosen = null;       // the number of the one whose readings are shown below the list, or null for this computer
let own = null;          // this computer's own readings, for its place in the list
let answered = Date.now(); // when this computer last answered
let ticks = 0;
let asking = false;      // whether the answers of an earlier second are still on their way, as over a slow line
let loading = 0;         // the newest question for the graphs while its answer is on its way; an older one holds up nothing
const shown = (x) => !x.optional || (x.optional === "power" ? powerShown : gpuShown);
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
const watts = (v) => (v < 9.95 ? v.toFixed(1) : v.toFixed(0)) + " W";
const lasting = (seconds) => {
  const [hours, minutes] = [Math.floor(seconds / 3600), Math.floor((seconds % 3600) / 60)];
  return hours ? tr("{0} h {1} min", hours, minutes) : tr("{0} min", minutes);
};
const energy = (wh) => (wh < 9.95 ? wh.toFixed(1) + " Wh" : wh < 999.5 ? wh.toFixed(0) + " Wh" : (wh / 1000).toFixed(wh < 99950 ? 1 : 0) + " kWh");
const gb = (b) => (b / 1073741824).toFixed(1);

function figure(chart, v) {
  if (v == null) return "–";
  if (chart.rate) return rate(v);
  if (chart.unit === "W") return watts(v);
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
    box.className = c.optional ? `chart ${c.optional}-only` : "chart";
    box.hidden = !shown(c);
    const h = document.createElement("h2");
    h.textContent = c.title;
    if (c.series.length > 1 || c.series[0].most) {
      for (const s of c.series) {
        const key = document.createElement("span");
        key.className = s.optional ? `key ${s.optional}-only` : "key";
        key.hidden = !shown(s);
        const sw = document.createElement("span");
        sw.className = "swatch";
        sw.style.background = `var(${s.color})`;
        key.append(sw, document.createTextNode(s.most ? tr("{0} (shaded: highest)", s.name) : s.name));
        h.append(key);
      }
    }
    const canvas = document.createElement("canvas");
    canvas.setAttribute("role", "img");
    canvas.setAttribute("aria-label", tr("{0} over time. The table below has the numbers.", c.title));
    c.canvas = canvas;
    box.append(h);
    if (c.id === "power") {
      const said = document.createElement("p");
      said.id = "watts-said";
      box.append(said);
    }
    box.append(canvas);
    holder.append(box);
    attach(canvas);
  }
}

/** What the watts in view come to, and what of them is measured: from the log's own sum, or in the live view from its seconds. */
function power() {
  const i = column("watts");
  const some = i >= 0 && data.rows.some((r) => r[i] != null);
  if (some || drawn) reveal("power");
  if (!powerShown) return;
  const [from] = range();
  const live = data.rows.filter((r) => i >= 0 && r[i] != null && r[0] > from).reduce((sum, r) => sum + r[i], 0) / 3600;
  const used = data.live ? (some ? live : null) : data.energy;
  const how = data.live ? (some ? drawn : null) : data.wattsFrom;
  const part = data.live ? null : data.energySeconds;
  const said = part ? tr("Energy used in the {1} with a power reading: about {0}", energy(used), lasting(part)) : tr("Energy used: about {0}", energy(used));
  const text = [used == null ? "" : said + ".", how ? (WAYS[how] || WAYS.mixed)() : ""].filter(Boolean).join(" ");
  $("watts-said").textContent = text;
}

const WAYS = {
  whole: () => tr("Measured for the whole computer, by its battery or its own power meter."),
  learned: () => tr("Estimated: the processor and graphics report the power they use. The rest was learned while on battery."),
  chips: () => tr("Estimated: the processor and graphics report the power they use. The rest is a typical amount."),
  load: () => tr("Rough estimate: it is worked out only from how busy the processor is. Nothing is measured."),
  mixed: () => tr("Worked out in more than one way: measured, or estimated from the chips or the processor's load."),
};

/** Shows what is there only for a computer that has it: "gpu" or "power". */
function reveal(what) {
  if (what === "power" ? powerShown : gpuShown) return;
  if (what === "power") powerShown = true; else gpuShown = true;
  for (const e of document.querySelectorAll(`.${what}-only`)) e.hidden = false;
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
      g.fillText(c.rate ? rate(v).replace(" ", "") : v.toFixed(c.unit === "W" && most < 20 ? 1 : 0) + (c.unit === "%" ? "%" : ""), left - 6, yy);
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
      g.fillText(c.id === "heat" && noHeat && !heatShown ? tr("This computer does not show a processor temperature.") : tr("There are no readings in this period."), (left + right) / 2, (top + bottom) / 2);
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
  // What stands there is of the span before.
  if (powerShown) $("watts-said").textContent = tr("Loading…");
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
  canvas.addEventListener("pointerdown", (ev) => { dragging = { x: ev.clientX, end: range()[1], before: [end, live] }; canvas.setPointerCapture(ev.pointerId); });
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
  // A phone takes the touch over to scroll the page: nothing was dragged.
  canvas.addEventListener("pointercancel", () => { if (dragging) { [end, live] = dragging.before; dragging = null; hover = null; draw(); } });
  canvas.addEventListener("pointerleave", () => { hover = null; $("tip").style.display = "none"; draw(); });
  canvas.addEventListener("dblclick", () => setSpan(600, null));
}

/** The same address for the computer that is chosen. */
const of = (path) => (chosen ? path + (path.includes("?") ? "&" : "?") + "computer=" + chosen : path);

/** What the program answers. One that is asked every second is given up after ten, so that a lost answer does not stop the page. */
async function get(path, often) {
  const r = await fetch(path, { cache: "no-store", signal: often ? globalThis.AbortSignal?.timeout?.(10000) : undefined });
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

/** When the readings of a time that is over are asked for again, because no answer came. */
let askAgain = null;

async function load() {
  const mine = ++fetching;
  askAgain = null;
  loading = mine;
  try {
    let fresh;
    if (live) {
      // Only the seconds since the last row are asked for; the rows older than the span are let go.
      const last = data.live && data.rows.length ? data.rows[data.rows.length - 1][0] : null;
      const now = Date.now() / 1000;
      const seconds = last == null ? Math.round(span) : Math.min(Math.round(span), Math.max(Math.ceil(now - last) + 2, 2));
      const got = await get(of(`/recent?seconds=${seconds}`), true);
      if (mine !== fetching) return;
      // After the clock there was set back, what was read before that would stand in the way of all that is new.
      const latest = got.rows.length ? got.rows[got.rows.length - 1][0] : Infinity;
      const kept = last == null ? [] : data.rows.filter((r) => r[0] <= latest);
      const newest = kept.length ? kept[kept.length - 1][0] : -Infinity;
      let rows = kept.concat(got.rows.filter((r) => r[0] > newest));
      // After a restart the live readings hold only the seconds since; the rest of the span comes from the log.
      // It is asked once: what comes later is in the live readings, and a computer that is off has nothing new in either.
      const first = rows.length ? rows[0][0] : now;
      let logged = data.live && data.logged;
      if (last == null && !logged && first - (now - span) > 15) {
        try {
          const old = await get(of(`/history?from=${Math.floor(now - span)}&to=${Math.floor(first)}`));
          if (mine !== fetching) return;
          rows = fromLog(old, got.columns, now - span, first).concat(rows);
          logged = true;
        } catch (_) { /* the live readings alone */ }
      }
      const oldest = (rows.length ? rows[rows.length - 1][0] : now) - span;
      fresh = { columns: got.columns, rows: rows.filter((r) => r[0] > oldest), live: true, logged };
    } else {
      const [from, to] = range();
      const f = Math.floor(from), t = Math.min(Math.ceil(to), f + LONGEST);
      fresh = await get(of(`/history?from=${f}&to=${t}`));
    }
    if (mine !== fetching) return;
    data = fresh;
    // A computer that is off, or whose graphics processor does not answer now, has them in its past.
    const past = (name) => { const i = column(name); return i >= 0 && data.rows.some((r) => r[i] != null); };
    if (past("gpu")) reveal("gpu");
    if (past("cpuHeat")) heatShown = true;
    power();
    draw();
    table();
  } catch (_) {
    // A later tick tries again.
    if (mine === fetching) askAgain = Date.now() + 2000;
  } finally { if (loading === mine) loading = 0; }
}

// The diary: a day, or the month it is in, in words that the program writes. An empty day is today on its clock.
const diary = { day: "", month: false, asked: 0, today: "" };

/** The first day of the month before or after a day's, or the day before or after it. */
function diaryStep(day, month, by) {
  const [y, m, d] = day.split("-").map(Number);
  return new Date(month ? Date.UTC(y, m - 1 + by, 1) : Date.UTC(y, m - 1, d + by)).toISOString().slice(0, 10);
}

async function showDiary() {
  if (!$("diary").open) return;
  const mine = ++diary.asked;
  const ask = (part) => get(`/diary?part=${part}&lang=${LANG}` + (diary.day ? "&date=" + diary.day : ""));
  for (const [id, on] of [["diary-day", !diary.month], ["diary-month", diary.month]]) $(id).setAttribute("aria-pressed", String(on));
  try {
    const got = await ask(diary.month ? "month" : "day");
    if (mine !== diary.asked) return;
    diary.day = got.date;
    diary.today = got.today;
    const box = $("diary-date");
    if (box.max !== got.today) box.max = got.today;
    // Somebody may be typing in it: writing it anew would end the digit in hand.
    if (document.activeElement !== box) box.value = got.date;
    $("diary-later").disabled = diaryStep(got.date, diary.month, 1) > got.today;
    $("diary-text").textContent = got.text + (diary.month ? "\n\n" + tr("Loading…") : "");
    if (!diary.month) return;
    // The log itself takes longer to read than the diary.
    const busy = await ask("busy");
    if (mine === diary.asked) $("diary-text").textContent = got.text + (busy.text ? "\n\n" + busy.text : "");
  } catch (_) {
    if (mine !== diary.asked) return;
    $("diary-text").textContent = tr("The computer is not answering.");
    setTimeout(() => { if (mine === diary.asked) showDiary(); }, 3000);
  }
}

// The date that is being typed: the timer that will take it, or 0 when there is none.
let typed = 0;

/** Takes the date in the box. A year that is still being typed is 2, 20 and 202 at first. */
function takeDate() {
  clearTimeout(typed);
  typed = 0;
  const day = $("diary-date").value;
  if (day < "1000" || day === diary.day) return;
  diary.day = day;
  showDiary();
}

/** A day's diary that is open goes on by itself, and from today to the next day. */
function renewDiary() {
  if (!$("diary").open || diary.month) return;
  if (diary.day === diary.today) diary.day = "";
  showDiary();
}

function table() {
  const holder = $("table");
  if (!holder.parentElement.open) return;
  const t = document.createElement("table");
  const names = { cpu: "CPU %", cpuMost: tr("CPU highest %"), ram: "RAM %", cpuHeat: "CPU °C", gpu: "GPU %", gpuMost: tr("GPU highest %"), gpuHeat: "GPU °C", down: tr("Download"), downMost: tr("Download highest"), up: tr("Upload"), upMost: tr("Upload highest"), watts: tr("Power") + " W" };
  const head = t.insertRow();
  for (const c of data.columns) { const th = document.createElement("th"); th.textContent = c === "at" ? tr("Time") : names[c] || c; head.append(th); }
  const rows = data.rows.slice(-300), note = document.createElement("p");
  if (rows.length < data.rows.length) note.textContent = tr("Only the last 300 rows are shown here.");
  for (const row of rows) {
    const line = t.insertRow();
    row.forEach((v, i) => {
      const name = data.columns[i];
      line.insertCell().textContent = i === 0 ? when(v, true) : name.startsWith("down") || name.startsWith("up") ? rate(v) : v == null ? "–" : v.toFixed(1);
    });
  }
  holder.replaceChildren(note, t);
}

/** A laptop's battery or a UPS, in words. */
function batteryLine(b) {
  if (b.ups) return b.plugged ? tr("UPS {0}%, on mains power", b.charge ?? "?") : tr("UPS {0}%, power out", b.charge ?? "?");
  return b.plugged ? tr("Battery {0}%, plugged in", b.charge) : tr("Battery {0}%", b.charge);
}

/** How the router, the internet or a named device answers, in words (watched.rs). */
function reachText(r) {
  const name = r.kind === "router" ? tr("Router") : r.kind === "internet" && !r.name ? tr("Internet") : r.name;
  if (r.answer === "out") return tr("{0}: no answer", name);
  if (r.answer !== "yes") return tr("{0}: not known", name);
  if (r.ms == null) return tr("{0}: works", name);
  const ms = r.ms === 0 ? "<1" : r.ms;
  return r.lost > 0 ? tr("{0} {1} ms ({2}% lost)", name, ms, r.lost) : tr("{0} {1} ms", name, ms);
}

/** What the tiles do not show: uptime, disk activity, a laptop's battery, waiting updates, stopped containers and what else is watched, as far as it is known. */
function more(n) {
  const said = [];
  // First, since what is missing may be a trouble that was marked before: its silence is not health (more.rs, NOT_SIGNED_IN).
  if ((n.blind || []).some((b) => b === "sign-in" || b === "stuck")) said.push(tr("Some readings are missing now."));
  if (n.uptime != null) {
    const days = Math.floor(n.uptime / 86400), hours = Math.floor((n.uptime % 86400) / 3600), minutes = Math.floor((n.uptime % 3600) / 60);
    said.push(days > 0 ? tr("Running for {0} d {1} h", days, hours) : tr("Running for {0} h {1} min", hours, minutes));
  }
  if (n.diskRead != null) said.push(tr("Disk: read {0}, write {1}", rate(n.diskRead), rate(n.diskWrite)));
  if (n.battery) said.push(batteryLine(n.battery));
  if (n.watts != null) said.push(tr("Power about {0}", watts(n.watts)));
  if (n.updates > 0) said.push(tr("Updates waiting: {0}", n.updates));
  if (n.restart) said.push(tr("Restart needed"));
  const stopped = (n.containers || []).filter((c) => c.state === "stopped").map((c) => c.name);
  if (stopped.length) said.push(tr("Containers stopped: {0}", stopped.length > 5 ? stopped.length : stopped.join(", ")));
  said.push(...(n.reach || []).filter((r) => r.answer !== "out").map(reachText));
  const watched = (state) => (n.watched || []).filter((w) => w.running === state).map((w) => w.name).join(", ");
  if (watched(true)) said.push(tr("Running: {0}", watched(true)));
  if (watched(null)) said.push(tr("{0}: not known", watched(null)));
  for (const d of n.wear || []) said.push(tr("{0}: {1}% of its rated life used", d.name, d.used));
  // What the person does not want to be warned of keeps its plain reading.
  if (!warns(n, "service")) said.push(...stoppedLines(n));
  if (!warns(n, "network")) said.push(...outLines(n));
  if (!warns(n, "protection")) said.push(...guardLines(n));
  return said;
}

/** Whether the person wants to be warned of a kind (AlertsOff in the settings file, warn.rs). */
const warns = (n, kind) => !((n.warn && n.warn.off) || []).includes(kind);

/** The names of what is in trouble, by the same marks, ticks and figures as the alerts (drives.rs, warn.rs). */
function trouble(n) {
  const when = (kind, all) => (warns(n, kind) ? all : []);
  const low = (n.drives || []).filter((d) => d.low);
  const ill = [...(n.disks || []), ...(n.arrays || [])].filter((d) => d.health !== "good");
  const failed = (n.containers || []).filter((c) => c.state !== "stopped");
  const blind = { disks: tr("disk health cannot be read"), containers: tr("Docker or Podman does not answer") };
  blind.helper = tr("the helper is not running");
  const b = n.battery, battery = [];
  if (b && (b.low || (!b.plugged && warns(n, b.ups ? "power" : "unplugged")))) battery.push(batteryLine(b));
  if (b && b.health != null && b.health < (n.warn ? n.warn.worn : 70) && warns(n, "worn")) battery.push(tr("battery worn ({0}%)", b.health));
  // Too hot from where the alerts call it that, for this computer and for all in its list.
  const limit = (n.warn && n.warn.hot) || 92;
  const hot = [["CPU", n.cpuHeat], ["GPU", n.gpuHeat]].filter((c) => c[1] != null && c[1] >= limit).map(([what, c]) => `${what} ${c.toFixed(0)} °C`);
  const gone = [...when("service", stoppedLines(n)), ...when("network", outLines(n)), ...when("protection", guardLines(n))];
  const unseen = (b) => blind[b] || (b.startsWith("disk ") ? tr("{0}: health cannot be read", b.slice(5)) : "");
  return [...(n.blind || []).map(unseen).filter(Boolean), ...battery, ...when("hot", hot), ...when("drive", low.map((d) => `${d.name} (${gb(d.free)} GB)`)), ...when("disk", ill.map((d) => d.name)), ...when("container", failed.map((c) => c.name)), ...gone];
}

const stoppedLines = (n) => (n.watched || []).filter((w) => w.running === false).map((w) => tr("{0}: not running", w.name));
const outLines = (n) => (n.reach || []).filter((r) => r.answer === "out").map(reachText);
/** What a Windows computer in the list says of its protection, where that is not as it should be. */
function guardLines(n) {
  const p = n.protection || {};
  const virus = p.antivirus === "off" ? [tr("Antivirus off")] : p.antivirus === "weak" ? [tr("Antivirus needs attention")] : [];
  return p.firewall === "off" ? [...virus, tr("Firewall off")] : virus;
}

/** How long a listed computer has given no answer, in words. */
function quietText(c) {
  if (c.now) return "";
  if (c.quiet == null) return tr("No answer yet");
  const minutes = Math.max(1, Math.floor(c.quiet / 60)), hours = Math.floor(minutes / 60), days = Math.floor(hours / 24);
  if (days > 0) return tr("No answer for {0} d {1} h", days, hours % 24);
  return hours > 0 ? tr("No answer for {0} h {1} min", hours, minutes % 60) : tr("No answer for {0} min", minutes);
}

/** What the list says of a computer: its name, a few figures or its silence, and in red what needs a look. */
function row(c) {
  const n = c.now;
  if (!n) return { name: c.name, few: c.alarm ? "" : quietText(c), look: c.alarm ? "⚠ " + quietText(c) : "" };
  const few = [["CPU", n.cpu], ["RAM", n.ram], ["GPU", n.gpu]].filter((f) => f[1] != null).map(([what, v]) => what + " " + percent(v));
  if (n.cpuHeat != null) few.push(n.cpuHeat.toFixed(0) + " °C");
  const look = trouble(n), most = 3;
  return { name: c.name, few: few.join(" · "), look: look.length ? "⚠ " + look.slice(0, most).join(", ") + (look.length > most ? " +" + (look.length - most) : "") : "" };
}

/** The list above the readings: this computer first, then the others. The buttons stay, so that one keeps the keyboard. */
function list() {
  const holder = $("all");
  holder.hidden = !listed.length;
  if (!listed.length) return;
  const all = [{ id: "", name: (own && own.host) || "Taskbar System HUD", now: own, quiet: null, alarm: false }, ...listed];
  const ids = all.map((c) => c.id).join(" ");
  if (holder.dataset.ids !== ids) {
    holder.dataset.ids = ids;
    holder.replaceChildren(...all.map((c) => {
      const button = document.createElement("button");
      for (const part of ["name", "few", "look"]) {
        const span = document.createElement("span");
        span.className = part;
        button.append(span);
      }
      button.addEventListener("click", () => {
        choose(c.id || null);
        // On a phone the readings are below the list.
        if ($("host").getBoundingClientRect().top > innerHeight / 2) $("host").scrollIntoView({ behavior: "smooth" });
      });
      return button;
    }));
  }
  all.forEach((c, i) => {
    const button = holder.children[i], said = row(c);
    button.setAttribute("aria-pressed", String((c.id || null) === chosen));
    ["name", "few", "look"].forEach((part, k) => { if (button.children[k].textContent !== said[part]) button.children[k].textContent = said[part]; });
  });
}

/** Shows another computer's readings below the list. The address keeps the choice, so that a reload does too. */
function choose(id) {
  if (id === chosen) return;
  chosen = id;
  history.replaceState(null, "", id ? "#" + id : location.pathname);
  heatShown = gpuShown = powerShown = false;
  for (const e of document.querySelectorAll(".gpu-only, .power-only")) e.hidden = true;
  topSpeed = drawn = null;
  data = { columns: [], rows: [] };
  list();
  // What the list knows of it stands there at once, and never the figures of the one before under its name.
  const one = listed.find((c) => c.id === id);
  if (one) show(told(one), one.name); else if (own) show(own, own.host);
  setSpan(span, end);
  tick(true);
}

/** A listed computer's readings, or that it is silent. */
const told = (c) => c.now || { host: c.name, silent: c.alarm ? "" : quietText(c), look: c.alarm ? [quietText(c)] : [] };

/** The readings of the computer that is chosen, and every third second the whole list. */
async function readings() {
  const round = ticks++;
  // Without a list, look once a minute whether there is one now: the program reads its settings that often.
  if (round % (listed.length || chosen || !sure ? 3 : 60) === 0) {
    try {
      const all = (await get("/others", true)).computers;
      sure = !!all;
      if (sure) {
        listed = all;
        if (chosen && !listed.some((c) => c.id === chosen)) choose(null);
      }
    } catch (_) { /* the list stays as it was */ }
  }
  if (!chosen || (listed.length && round % 3 === 0)) own = await get("/now", true);
  list();
  if (!chosen) return own;
  const one = (await get(of("/others"), true)).computers[0];
  return told(one);
}

/** Puts the readings of a computer below the list. */
function show(n, name) {
  $("host").textContent = name || n.host || "Taskbar System HUD";
  $("about").textContent = n.silent || [n.processor, n.memory && n.memory + " RAM", n.connection].filter(Boolean).join(" · ");
  $("t-cpu").textContent = percent(n.cpu);
  $("t-heat").textContent = n.cpuHeat == null ? " " : n.cpuHeat.toFixed(0) + " °C";
  if (n.cpuHeat != null) heatShown = true;
  noHeat = n.cpu != null && n.cpuHeat == null;
  if (n.gpu != null) reveal("gpu");
  drawn = n.wattsFrom ?? null;
  $("t-gpu").textContent = percent(n.gpu);
  $("t-gpu2").textContent = [n.gpuHeat == null ? null : n.gpuHeat.toFixed(0) + " °C", n.gpuTotal && n.gpuUsed != null ? tr("{0} of {1} GB", gb(n.gpuUsed), gb(n.gpuTotal)) : null].filter(Boolean).join(" · ") || " ";
  $("t-ram").textContent = percent(n.ram);
  $("t-ram2").textContent = n.ramTotal && n.ramUsed != null ? tr("{0} of {1} GB", gb(n.ramUsed), gb(n.ramTotal)) : " ";
  $("t-down").textContent = rate(n.down);
  topSpeed = n.netTop ?? null;
  $("t-top").textContent = topSpeed == null ? " " : tr("Top speed {0}", rate(topSpeed));
  $("more").textContent = more(n).join(" · ");
  const look = n.look || trouble(n);
  $("trouble").textContent = look.length ? "⚠ " + tr("Needs attention: {0}", look.join(", ")) : "";
  $("t-up").textContent = rate(n.up);
  document.title = `${name || "Taskbar System HUD"} · CPU ${percent(n.cpu)}`;
}

async function tick(extra) {
  const mine = chosen;
  if (extra !== true && asking) return;
  asking = true;
  try {
    const n = await readings();
    answered = Date.now();
    // Another one was chosen while this one's answer was on its way.
    if (mine === chosen) show(n, mine ? (listed.find((c) => c.id === mine) || {}).name : n.host);
  } catch (_) {
    if (mine === chosen) $("about").textContent = tr("The computer is not answering.");
    // Its last figures are not those of now, nor are those that it gave of the others.
    if (Date.now() - answered > 10000) {
      show({ silent: tr("The computer is not answering."), look: [] }, own && own.host);
      $("all").hidden = true;
    }
  } finally { asking = false; }
  if (extra === true) return;
  if (live) { if (!loading) load(); } else if (askAgain ? Date.now() >= askAgain && !loading : end == null && !loading && Date.now() % 30000 < 1000) load(); else draw();
}

for (const b of document.querySelectorAll(".bar button[data-span]")) b.addEventListener("click", () => setSpan(Number(b.dataset.span), null));
$("zoom-in").addEventListener("click", () => { const [, to] = range(); setSpan(span * 0.5, end == null ? null : to - span * 0.25); });
$("zoom-out").addEventListener("click", () => { const [, to] = range(); setSpan(span * 2, end == null ? null : to + span * 0.5); });
document.querySelector("details").addEventListener("toggle", table);
$("diary").addEventListener("toggle", showDiary);
for (const [id, by] of [["diary-earlier", -1], ["diary-later", 1]]) $(id).addEventListener("click", () => { if (diary.day) diary.day = diaryStep(diary.day, diary.month, by); showDiary(); });
for (const [id, month] of [["diary-day", false], ["diary-month", true]]) $(id).addEventListener("click", () => { diary.month = month; showDiary(); });
// The box reports each digit, so the date is taken once it has rested, or as the box is left. Then it shows the day that is shown,
// which may be a later one than the date in the box by then: a diary that shows today goes on at midnight.
$("diary-date").addEventListener("change", () => { clearTimeout(typed); typed = setTimeout(takeDate, 500); });
$("diary-date").addEventListener("blur", () => { if (typed) takeDate(); if (diary.day) $("diary-date").value = diary.day; });
matchMedia("(prefers-color-scheme: dark)").addEventListener("change", draw);
addEventListener("resize", draw);
for (const t of document.querySelectorAll(".tile .small")) if (t.textContent === "bytes a second") t.textContent = " ";
document.documentElement.lang = { en: "en", zh: "zh-Hans", es: "es", de: "de", fr: "fr", ja: "ja" }[LANG];
for (const e of document.querySelectorAll("[data-t]")) e.textContent = tr(e.textContent);
for (const e of document.querySelectorAll("[data-t-label]")) e.setAttribute("aria-label", tr(e.getAttribute("aria-label")));
if (LANG !== "en") $("machine").textContent = tr("Translated by machine and not yet checked by a native speaker.");
build();
// A reload shows the computer that was chosen before, if the list still has it.
if (/^#[0-9a-f]{1,16}$/.test(location.hash || "")) chosen = location.hash.slice(1);
tick();
setInterval(tick, 1000);
setInterval(renewDiary, 60000);
