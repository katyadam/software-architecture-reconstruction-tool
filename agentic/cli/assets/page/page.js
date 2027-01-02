"use strict";
/* Filters and selection. */
(() => {
  const $ = (id) => document.getElementById(id);
  const data = JSON.parse($("data").textContent);
  const languages = new Map(data.services.map((s) => [s.name, s.language]));
  const labels = shortNames(data.services.map((s) => s.name));
  const off = { protocol: new Set(), kind: new Set(), language: new Set() };
  let selection = null;

  const isMixed = (d) => {
    const [a, b] = [languages.get(d.source), languages.get(d.target)];
    return a !== b && a !== "Other" && b !== "Other";
  };
  const page = {
    data, labels, tab: "services",
    visible(index) {
      const d = data.dependencies[index];
      return !off.protocol.has(d.protocol) && !off.kind.has(d.kind)
        && ![d.source, d.target].some((s) => off.language.has(languages.get(s)))
        && (!$("mixed").checked || isMixed(d));
    },
    /* `{service}`, `{dependency}` or null. */
    select(next, center) {
      selection = next;
      refresh();
      $("panel").scrollTop = 0;
      $("panel").focus({ preventScroll: true });
      if (center && next) show(cy.elements(next.service === undefined ? ".near" : ".selected"));
    },
    open(tab) {
      page.tab = tab;
      refresh();
      document.querySelector('.tabs [aria-pressed="true"]').focus();
    },
  };

  $("project").textContent = data.project;
  document.title = `${data.project} - Voyantclair service graph`;
  $("names").append(...data.services.map((s) => h("option", { value: s.name })));
  const cy = drawGraph($("graph"), data, labels);
  const fit = () => cy.fit(cy.elements().not(".hidden"), 20);

  /* Moves the graph only if `chosen` is not all in view. */
  function show(chosen) {
    const [box, view] = [chosen.boundingBox(), cy.extent()];
    const inside = box.x1 >= view.x1 && box.x2 <= view.x2 && box.y1 >= view.y1 && box.y2 <= view.y2;
    if (!inside) cy.animate({ center: { eles: chosen }, duration: 200 });
  }

  function refresh() {
    cy.batch(() => {
      cy.elements().removeClass("hidden lonely faded near selected");
      cy.edges().forEach((e) => { if (!page.visible(e.data("index"))) e.addClass("hidden"); });
      cy.nodes().forEach((n) => {
        if (off.language.has(n.data("language"))) n.addClass("hidden");
        else if (n.connectedEdges().not(".hidden").empty()) n.addClass("lonely");
      });
      if (selection) highlight();
    });
    $("panel").replaceChildren(...(!selection ? overviewPanel(page)
      : selection.service !== undefined ? servicePanel(page, selection.service)
        : dependencyPanel(page, selection.dependency)).flat(Infinity).filter(Boolean));
    counts();
  }

  function highlight() {
    const chosen = selection.service !== undefined
      ? cy.getElementById("s" + selection.service) : cy.getElementById("d" + selection.dependency);
    const near = chosen.isNode()
      ? chosen.union(chosen.connectedEdges().not(".hidden")).union(chosen.connectedEdges().not(".hidden").connectedNodes())
      : chosen.union(chosen.connectedNodes());
    cy.elements().not(near).addClass("faded");
    near.addClass("near");
    chosen.addClass("selected");
  }

  function counts() {
    const shown = data.dependencies.filter((d, i) => page.visible(i));
    const all = data.dependencies.length;
    const links = shown.reduce((n, d) => n + d.links.length, 0);
    const rows = [
      ["services", data.services.length],
      ["dependencies", shown.length === all ? all : `${shown.length} of ${all}`],
      ["links", links],
      ["calls without a match", data.unmatched.length],
    ];
    $("counts").replaceChildren(...rows.map(([name, n]) => h("div", null, h("dt", null, name), h("dd", null, String(n)))));
  }

  function checks(id, set, known, values, name, sample) {
    const order = [...Object.keys(known), ...values];
    const sorted = [...new Set(values)].sort((a, b) => order.indexOf(a) - order.indexOf(b));
    $(id).append(...sorted.map((value) => h("label", { class: "check" },
      h("input", { type: "checkbox", checked: "", change: (e) => { set[e.target.checked ? "delete" : "add"](value); refresh(); } }),
      sample(value), name(value))));
  }
  checks("protocols", off.protocol, PROTOCOLS, data.dependencies.map((d) => d.protocol), (p) => protocolOf(p).name, protocolSample);
  checks("kinds", off.kind, KINDS, data.dependencies.map((d) => d.kind), (k) => kindOf(k).name, kindSample);
  checks("languages", off.language, LANGUAGES, data.services.map((s) => s.language), (l) => l, languageSample);

  cy.on("tap", (e) => {
    if (e.target === cy) page.select(null);
    else if (e.target.isNode()) page.select({ service: e.target.data("name") });
    else page.select({ dependency: e.target.data("index") });
  });
  $("mixed").addEventListener("change", refresh);
  $("fit").addEventListener("click", fit);
  // The name itself, else the first one that holds the text.
  const search = (e) => {
    e.preventDefault();
    const wanted = $("search").value.trim().toLowerCase();
    const names = data.services.map((s) => s.name);
    const found = names.find((n) => n.toLowerCase() === wanted) || names.find((n) => wanted && n.toLowerCase().includes(wanted));
    if (found) page.select({ service: found }, true);
  };
  $("toolbar").addEventListener("submit", search);
  document.addEventListener("keydown", (e) => { if (e.key === "Escape") page.select(null); });
  // Browsers keep the state of check boxes when a page is loaded again.
  $("toolbar").reset();
  refresh();
  fit();
})();
