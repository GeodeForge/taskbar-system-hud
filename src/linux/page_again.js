// For the test of page.js and again.js in serve.rs; it is no part of the program. Opens the page in Node with nothing
// drawn and lets the first two answers of a kind go missing: the past, the diary, the script itself. Writes how often
// each was asked for until it came. The clock is made up, so nothing is waited for.
"use strict";
const fs = require("node:fs");
const vm = require("node:vm");
const [script, again] = process.argv.slice(2).map((path) => fs.readFileSync(path, "utf8"));

function anything() {
  return new Proxy(function () {}, {
    get: (_, key) => (key === Symbol.toPrimitive ? () => "" : key === Symbol.iterator ? function* () {} : key === "then" ? undefined : anything()),
    set: () => true,
    apply: () => anything(),
    construct: () => anything(),
  });
}

(async () => {
  let clock = 1.8e12, waiting = [];
  const asked = { history: 0, diary: 0, script: 0 };
  const later = (what, after) => { waiting.push([clock + (after || 0), what]); };
  const answers = {
    now: { host: "nas" }, others: { computers: [] }, recent: { columns: ["at"], rows: [] }, history: { columns: ["at"], rows: [], step: 10 },
    diary: { date: "2026-12-24", today: "2026-12-25", text: "Nothing." },
  };
  const page = vm.createContext({
    document: {
      getElementById: anything, querySelector: anything, querySelectorAll: () => [], createElementNS: anything, createTextNode: anything, documentElement: anything(), title: "",
      createElement: (kind) => (kind === "script" ? { remove() {} } : anything()),
      // The script arrives at the third time.
      body: { append: (tag) => { if (++asked.script < 3) later(() => tag.onerror()); else vm.runInContext(script + "\ndraw = table = power = () => {};", page); } },
    },
    navigator: { languages: ["en"] },
    location: { search: "", href: "http://nas.test/", pathname: "/" },
    fetch: async (path) => {
      const what = String(path).slice(1).split("?")[0];
      if (what in asked && ++asked[what] < 3) throw new Error("no answer");
      return { ok: true, json: async () => answers[what] };
    },
    matchMedia: anything, getComputedStyle: anything, addEventListener() {}, setInterval() {}, setTimeout: later, requestAnimationFrame() {}, devicePixelRatio: 1,
    clock: () => clock,
  });
  vm.runInContext("Date.now = clock", page);
  const seconds = async (n) => {
    for (let i = 0; i < n; i++) {
      clock += 1000;
      const due = waiting.filter((w) => w[0] <= clock);
      waiting = waiting.filter((w) => w[0] > clock);
      for (const [, what] of due) what();
      if (vm.runInContext("typeof tick", page) === "function") vm.runInContext("tick()", page);
      for (let k = 0; k < 20; k++) await new Promise((done) => setImmediate(done));
    }
  };
  // Without page.js: only again.js can bring it.
  vm.runInContext(again, page);
  await seconds(15);
  asked.history = asked.diary = 0;
  if (asked.script === 3) vm.runInContext("live = false; span = 3600; end = 1.7e9; load(); showDiary()", page);
  await seconds(30);
  // Loaded once more where the page runs already, it asks for nothing.
  vm.runInContext(again, page);
  console.log(`script ${asked.script}, past ${asked.history}, diary ${asked.diary}`);
})().catch((e) => { console.error(e); process.exit(1); });
