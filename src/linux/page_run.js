// For the test of page.js in warn.rs; it is no part of the program. Opens the page in Node with nothing drawn, answers
// its question about the present (/now) with each line of the input in turn, and writes what the page says then: what
// needs a look, a tab, and the plain figures. A line with the computers of a list (/others) gives the page's row for each.
"use strict";
const fs = require("node:fs");
const vm = require("node:vm");

const script = fs.readFileSync(process.argv[2], "utf8");
const answers = fs.readFileSync(0, "utf8").split("\n").filter(Boolean);

/** Stands for whatever the page draws on or asks the browser for: any part of it is another one of these. */
function anything() {
  return new Proxy(function () {}, {
    get: (_, key) => (key === Symbol.toPrimitive ? () => "" : key === Symbol.iterator ? function* () {} : key === "then" ? undefined : anything()),
    set: () => true,
    apply: () => anything(),
    construct: () => anything(),
  });
}

async function said(answer) {
  const listed = answer.startsWith('{"computers"');
  const words = {};
  const element = (id) =>
    new Proxy(function () {}, {
      get: (_, key) => (key === "textContent" ? words[id] || "" : anything()[key]),
      set: (_, key, value) => { if (key === "textContent") words[id] = value; return true; },
    });
  const page = vm.createContext({
    document: { getElementById: element, querySelector: anything, querySelectorAll: () => [], createElement: anything, createElementNS: anything, createTextNode: anything, documentElement: anything(), title: "" },
    navigator: { languages: ["en"] },
    location: { search: "", href: "http://nas.test/", pathname: "/" },
    fetch: async (path) => ({ ok: String(path).endsWith("/now"), json: async () => (listed ? {} : JSON.parse(answer)), text: async () => answer }),
    matchMedia: anything,
    getComputedStyle: anything,
    addEventListener() {},
    setInterval() {},
    setTimeout() {},
    requestAnimationFrame() {},
    devicePixelRatio: 1,
  });
  vm.runInContext(script, page);
  if (listed) return vm.runInContext(`${answer.slice('{"computers":'.length, -1)}.map(row).map((r) => [r.name, r.few, r.look].join("|"))`, page).join("\t");
  for (let i = 0; i < 20 && words.trouble === undefined; i++) await new Promise((done) => setImmediate(done));
  if (words.trouble === undefined) throw new Error("the page took no answer: " + words.about);
  return `${words.trouble}\t${words.more}`;
}

(async () => {
  for (const answer of answers) console.log(await said(answer));
})().catch((e) => { console.error(e); process.exit(1); });
