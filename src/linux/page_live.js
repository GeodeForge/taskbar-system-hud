// For the test of page.js in serve.rs; it is no part of the program. Opens the page in Node with nothing drawn, on a clock
// that is made up and with answers that take their time, and looks at what it asks for and shows while a year is slow to
// come, the program starts again, a computer is off, and the clock of the asked computer is set back. Writes what does not
// hold, or that all of it does.
"use strict";
const fs = require("node:fs");
const vm = require("node:vm");
const script = fs.readFileSync(process.argv[2], "utf8");
const START = 1.8e9;

function anything() {
  return new Proxy(function () {}, {
    get: (_, key) => (key === Symbol.toPrimitive ? () => "" : key === Symbol.iterator ? function* () {} : key === "then" ? undefined : anything()),
    set: () => true,
    apply: () => anything(),
    construct: () => anything(),
  });
}

/** The same, and what it is given to say is put into `said`. */
const noted = (said) => new Proxy(function () {}, { get: (_, key) => anything()[key], set: (_, key, value) => { if (key === "textContent") said.push(value); return true; } });

/** `own` holds elements that a test looks at, by their ids; with it, what the page puts off is done in time. `answer(path, t)` gives how many seconds the answer takes and what it is, or nothing in place of that where none comes. */
async function open(hash, answer, own) {
  let clock = START * 1000, on = [];
  const asked = [], said = [], location = { search: "", href: "http://nas.test/", pathname: "/", hash };
  const document = { getElementById: (id) => own?.[id] ?? anything(), querySelector: anything, querySelectorAll: () => [], createElement: () => noted(said), createElementNS: anything, createTextNode: anything, documentElement: anything(), title: "", activeElement: null };
  const page = vm.createContext({
    document,
    navigator: { languages: ["en"] },
    location,
    history: { replaceState: (_, __, to) => { location.hash = to.startsWith("#") ? to : ""; } },
    fetch: (path) => new Promise((yes, no) => {
      asked.push(path);
      const [after, body] = answer(path, clock / 1000 - START);
      on.push([clock + after * 1000, () => (body ? yes({ ok: true, json: async () => structuredClone(body) }) : no(new Error("no answer")))]);
    }),
    matchMedia: anything, getComputedStyle: anything, addEventListener() {}, setInterval() {},
    setTimeout: (work, wait) => { const one = [clock + wait, work]; if (own) on.push(one); return one; },
    clearTimeout: (one) => { on = on.filter((o) => o !== one); },
    requestAnimationFrame() {}, devicePixelRatio: 1, innerHeight: 800,
    clock: () => clock,
  });
  const settle = async () => { for (let k = 0; k < 12; k++) await new Promise((done) => setImmediate(done)); };
  vm.runInContext("Date.now = clock", page);
  vm.runInContext(script + "\nvar realTable = table; draw = table = power = () => {};", page);
  await settle();
  return {
    asked, said, location, document,
    run: (code) => vm.runInContext(code, page),
    async pass(seconds, each) {
      for (let k = 0; k < seconds * 10; k++) {
        clock += 100;
        const due = on.filter((o) => o[0] <= clock);
        on = on.filter((o) => o[0] > clock);
        for (const [, come] of due) come();
        await settle();
        if (clock % 1000 === 0) { vm.runInContext("tick()", page); await settle(); if (each) each(clock / 1000 - START); }
      }
    },
  };
}

const NOW = { host: "server", cpu: 5 };
const NAS = { id: "ab12", name: "nas", quiet: 9, alarm: false, now: null };
const columns = ["at", "cpu"];
const spanOf = (path) => Number(/to=(\d+)/.exec(path)[1]) - Number(/from=(\d+)/.exec(path)[1]);
/** The seconds up to now on the asked computer's clock. */
const recent = (path, at) => ({ columns, rows: Array.from({ length: Number(/seconds=(\d+)/.exec(path)[1]) }, (_, k, n = Number(/seconds=(\d+)/.exec(path)[1])) => [Math.floor(at) - n + 1 + k, 5]) });
const newest = "data.live && data.rows.length ? data.rows[data.rows.length - 1][0] : null";

(async () => {
  const wrong = [];
  const holds = (what, so, seen) => { if (!so) wrong.push(`${what}: ${seen}`); };

  // "1 year", whose answer takes a minute, and back to "Live" before it has come.
  let page = await open("", (path, t) => {
    if (path.startsWith("/history")) return spanOf(path) > 1e7 ? [60, { step: 86400, columns, rows: [[START - 86400, 5]] }] : [0.1, { step: 10, columns, rows: [] }];
    return [0.1, path.startsWith("/recent") ? recent(path, START + t) : path.startsWith("/others") ? { computers: [] } : NOW];
  });
  await page.pass(5);
  page.run("setSpan(31557600, null)");
  await page.pass(3);
  page.run("setSpan(600, null)");
  let behind = 0;
  await page.pass(80, (t) => { if (t > 10) behind = Math.max(behind, START + t - (page.run(newest) ?? 0)); });
  holds("the live graph goes on while a year is on its way", behind <= 3, `${behind} s behind`);

  // The program starts again under the page, with a listed computer chosen: no answer, then no list yet, then the list.
  const again = (list) => (path, t) => {
    if (t >= 20 && t < 23) return [0.1];
    const early = t >= 23 && t < 26;
    if (path.includes("computer=")) return [0.1, early ? undefined : path.startsWith("/others") ? { computers: [NAS] } : { step: 10, columns, rows: [] }];
    return [0.1, path.startsWith("/others") ? { computers: early ? null : t < 20 ? [NAS] : list } : path.startsWith("/now") ? NOW : { step: 10, columns, rows: [] }];
  };
  page = await open("#ab12", again([NAS]));
  await page.pass(40);
  holds("the choice is kept through a start of the program", page.location.hash === "#ab12" && page.run("chosen") === "ab12" && page.run("listed.length") === 1, JSON.stringify([page.location.hash, page.run("chosen"), page.run("listed.length")]));
  page = await open("#ab12", again([]));
  await page.pass(40);
  holds("one that has left the list is not kept", page.location.hash === "" && page.run("chosen") === null, page.location.hash);
  // Opened just then, the page has the list soon and not after a minute.
  page = await open("", (path, t) => again([NAS])(path, t + 24));
  await page.pass(8);
  holds("the list comes soon after a start", page.run("listed.length") === 1, page.run("listed.length"));

  // A computer that is off is chosen: the log is asked once, and again only where no answer came.
  let lost = 0;
  const off = (path) => {
    if (path.startsWith("/history")) return [0.1, lost-- > 0 ? undefined : { step: 10, columns, rows: [] }];
    return [0.1, path.startsWith("/others") ? { computers: [NAS] } : path.startsWith("/recent") ? { columns, rows: [] } : NOW];
  };
  for (const missing of [0, 3]) {
    lost = missing;
    page = await open("#ab12", off);
    await page.pass(60);
    const asked = page.asked.filter((p) => p.startsWith("/history")).length;
    holds(`the log is asked once of a computer that is off, after ${missing} lost answers`, asked === missing + 1, `${asked} times`);
  }

  // The clock of the asked computer is set back by an hour.
  const shifted = (t) => START + t - (t >= 20 ? 3600 : 0);
  page = await open("", (path, t) => [0.1, path.startsWith("/recent") ? recent(path, shifted(t)) : path.startsWith("/history") ? { step: 10, columns, rows: [] } : path.startsWith("/others") ? { computers: [] } : NOW]);
  behind = 0;
  await page.pass(60, (t) => { if (t > 25) behind = Math.max(behind, Math.abs(shifted(t) - (page.run(newest) ?? 0))); });
  holds("the live graph goes on after a clock was set back", behind <= 3, `${behind} s away`);

  // On a phone a touch that scrolls the page begins on a graph, and the phone takes it over.
  page = await open("", (path, t) => [0.1, path.startsWith("/recent") ? recent(path, START + t) : path.startsWith("/history") ? { step: 10, columns, rows: [] } : path.startsWith("/others") ? { computers: [] } : NOW]);
  await page.pass(5);
  page.run(`var on = {}, fake = { addEventListener: (k, f) => { on[k] = f; }, setPointerCapture() {}, getBoundingClientRect: () => ({ left: 0 }) };
    charts[0].canvas = fake; charts[0].geometry = { left: 0, right: 300, from: 0, to: 600 }; attach(fake);
    on.pointerdown({ clientX: 100, pointerId: 1 }); on.pointermove({ clientX: 103 }); if (on.pointercancel) on.pointercancel({});`);
  behind = 0;
  await page.pass(20, (t) => { behind = Math.max(behind, START + t - (page.run(newest) ?? 0)); });
  holds("a touch that scrolls the page leaves the live graph alone", page.run("live && end === null") && behind <= 3, `${behind} s behind`);

  // The table says so when it leaves out the first rows.
  for (const [rows, told] of [[300, false], [301, true]]) {
    page.said.length = 0;
    page.run(`data = { columns: ["at", "cpu"], rows: Array.from({ length: ${rows} }, (_, k) => [k, 5]) }; realTable();`);
    holds(`the table of ${rows} rows says whether it is all`, page.said.includes("Only the last 300 rows are shown here.") === told, page.said.slice(0, 5).join("|"));
  }

  // A computer that is off has a graphics processor in its past.
  const past = { step: 10, columns: ["at", "cpu", "gpu", "cpuHeat"], rows: [[START - 100, 5, 7, 41]] };
  page = await open("#ab12", (path) => [0.1, path.startsWith("/history") ? past : path.startsWith("/recent") ? { columns: past.columns, rows: [] } : path.startsWith("/others") ? { computers: [NAS] } : NOW]);
  await page.pass(5);
  holds("the graphics of a computer that is off are shown from its past", page.run("gpuShown && heatShown") === true, page.run("gpuShown"));

  // The program stops under the page: its last figures do not stay as those of now.
  page = await open("", (path, t) => (t > 20 ? [0.1] : [0.1, path.startsWith("/recent") ? recent(path, START + t) : path.startsWith("/others") ? { computers: [] } : path.startsWith("/now") ? { ...NOW, netTop: 9 } : { step: 10, columns, rows: [] }]));
  await page.pass(18);
  const then = page.run("topSpeed");
  await page.pass(20);
  holds("old figures go when nothing answers any more", then === 9 && page.run("topSpeed") === null, `${then}, ${page.run("topSpeed")}`);

  // A diary that shows today goes on to the next day by itself, and one of another day stays there.
  const dates = ["2027-01-14", "2027-01-15"];
  page = await open("", (path, t) => [0.1, path.startsWith("/diary") ? { date: /date=([0-9-]+)/.exec(path)?.[1] ?? dates[t > 30 ? 1 : 0], today: dates[t > 30 ? 1 : 0], text: "" } : path.startsWith("/recent") ? recent(path, START + t) : path.startsWith("/others") ? { computers: [] } : NOW]);
  page.run("showDiary()");
  await page.pass(5);
  const first = page.run("diary.day");
  await page.pass(30);
  page.run("renewDiary()");
  await page.pass(2);
  holds("an open diary goes on to the next day", first === dates[0] && page.run("diary.day") === dates[1], `${first}, ${page.run("diary.day")}`);
  page.run(`diary.day = "2027-01-10"; renewDiary()`);
  await page.pass(2);
  holds("one of another day stays", page.run("diary.day") === "2027-01-10", page.run("diary.day"));

  // A date that is typed digit by digit stays as it is typed, and is looked up once it is whole.
  const box = { value: "", max: "", on: {}, addEventListener(what, work) { this.on[what] = work; } };
  const day = (path) => /date=([0-9-]+)/.exec(path)?.[1] ?? dates[0];
  page = await open("", (path, t) => [0.1, path.startsWith("/diary") ? { date: day(path) < dates[0] ? day(path) : dates[0], today: dates[0], text: "" } : path.startsWith("/recent") ? recent(path, START + t) : path.startsWith("/others") ? { computers: [] } : NOW], { "diary-date": box });
  page.run("showDiary()");
  await page.pass(1);
  page.document.activeElement = box;
  const asks = () => page.asked.filter((p) => p.includes("date=")).map(day);
  const shown = [box.value];
  // The first one is after today: whoever thinks for a while before the year still finds it there.
  for (const [typing, rest] of [["2027-11-14", 1], ["0002-11-20", 0.3], ["0020-11-20", 0.3], ["0202-11-20", 0.3], ["2025-11-20", 0.3]]) {
    box.value = typing;
    box.on.change();
    await page.pass(rest);
    if (box.value !== typing) shown.push(box.value);
  }
  await page.pass(2);
  holds("a date can be typed in the diary", shown.join() === dates[0] && box.value === "2025-11-20" && page.run("diary.day") === "2025-11-20" && asks().join() === "2027-11-14,2025-11-20", `${shown} | ${box.value} | ${asks()}`);
  box.value = "2099-01-01";
  box.on.change();
  page.document.activeElement = null;
  if (box.on.blur) box.on.blur();
  await page.pass(1);
  holds("the box shows the day that is shown once it is left", box.value === dates[0], box.value);
  box.value = "";
  if (box.on.blur) box.on.blur();
  holds("and so does one that was emptied", box.value === dates[0], box.value);

  // Somebody picks today and clicks nowhere else: the diary is read again all the same, and goes on to the next day.
  let texts = 0;
  const now = (t) => dates[t > 30 ? 1 : 0];
  page = await open("", (path, t) => [0.1, path.startsWith("/diary") ? { date: /date=([0-9-]+)/.exec(path)?.[1] ?? now(t), today: now(t), text: String(++texts) } : path.startsWith("/recent") ? recent(path, START + t) : path.startsWith("/others") ? { computers: [] } : NOW], { "diary-date": box });
  page.run(`showDiary(); diary.day = "2027-01-10"`);
  await page.pass(1);
  page.document.activeElement = box;
  box.value = dates[0];
  box.on.change();
  await page.pass(5);
  const read = texts;
  page.run("renewDiary()");
  await page.pass(1);
  holds("a diary whose date was picked is read again", page.run("diary.day") === dates[0] && texts === read + 1, `${page.run("diary.day")}, ${texts - read} times`);
  await page.pass(30);
  page.run("renewDiary()");
  await page.pass(1);
  holds("and goes on to the next day", page.run("diary.day") === dates[1], page.run("diary.day"));
  page.document.activeElement = null;
  box.on.blur();
  await page.pass(1);
  holds("and stays there once the box is left", page.run("diary.day") === dates[1] && box.value === dates[1], `${page.run("diary.day")}, ${box.value}`);

  // A computer that knows how much memory it has and not how much of it is used does not show 0.
  const ram = {}, chip = {};
  page = await open("", (path, t) => [0.1, path.startsWith("/recent") ? recent(path, START + t) : NOW], { "t-ram2": ram, "t-gpu2": chip });
  page.run("show({ host: 'x', ramTotal: 17179869184, ramUsed: null, gpuTotal: 4294967296, gpuUsed: null })");
  holds("memory in use that is not known is left out", !/GB/.test(ram.textContent + chip.textContent), `${ram.textContent}, ${chip.textContent}`);
  page.run("show({ host: 'x', ramTotal: 17179869184, ramUsed: 0, gpuTotal: 4294967296, gpuUsed: 1073741824 })");
  holds("and is shown where it is", /^0\.0 .*16\.0 GB/.test(ram.textContent) && /^1\.0 .*4\.0 GB/.test(chip.textContent), `${ram.textContent}, ${chip.textContent}`);

  console.log(wrong.length ? wrong.join("\n") : "all of it holds");
})().catch((e) => { console.error(e); process.exit(1); });
