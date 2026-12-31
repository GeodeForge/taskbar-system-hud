// Loaded after page.js. If that did not arrive, as when too many connections were open at once, it is asked for again
// until it does; without this the page would stand at "Reading…" until somebody loads it anew.
(function again() {
  if (typeof tick === "function") return;
  const script = document.createElement("script");
  script.src = "/page.js";
  script.onerror = () => { script.remove(); setTimeout(again, 2000); };
  document.body.append(script);
})();
