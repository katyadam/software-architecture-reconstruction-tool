"use strict";
/* The side panel. All texts go in as text nodes. */

const REASONS = {
  AddressUnresolved: "The address is not known",
  NoCandidate: "No receiver has this address",
  NoFit: "No candidate fits",
  Ambiguous: "Several candidates fit",
  BudgetExhausted: "The budget of the model ran out",
  DroppedByVerifier: "The verifier dropped the link",
  ModelError: "The model failed",
  Unbacked: "No fact backs the target",
  External: "A system outside the project",
  NotAService: "Not a call to a service",
};
const SHOWN_LINKS = 4;

function h(tag, attributes, ...children) {
  const element = document.createElement(tag);
  for (const [name, value] of Object.entries(attributes || {})) {
    if (typeof value === "function") element.addEventListener(name, value);
    else if (value !== undefined && value !== false) element.setAttribute(name, value);
  }
  element.append(...children.flat(Infinity).filter((c) => c !== undefined && c !== null && c !== ""));
  return element;
}

const plural = (n, one, many = one + "s") => `${n} ${n === 1 ? one : many}`;
const quiet = (text) => h("p", { class: "quiet" }, text);

function codeOf(place) {
  const { first_line, lines } = place.code;
  const indents = lines.filter((l) => l.trim()).map((l) => l.match(/^\s*/)[0].length);
  const indent = indents.length ? Math.min(...indents) : 0;
  return h("div", { class: "code", tabindex: "0", role: "group", "aria-label": "Source code" }, lines.map((line, i) =>
    h("div", { class: place.is_call && first_line + i === place.line ? "at" : undefined }, h("i", null, String(first_line + i)), line.slice(indent) || " ")));
}

function whereOf(point) {
  const { place } = point;
  if (point.element === "Route") return [h("div", { class: "file" }, point.file), h("div", { class: "quiet" }, `${point.function} configuration`)];
  const isCaller = /call|producer/.test(point.element);
  const start = place && !place.is_call && `Function starts at line ${place.line}`;
  const note = !place ? "Line not known" : start && (isCaller ? start + "; line of the call not known" : start);
  return [
    h("div", { class: "file" }, point.file + (place && place.is_call ? ":" + place.line : "")),
    point.function && h("div", { class: "signature" }, point.function),
    note && h("div", { class: "quiet" }, note),
  ].filter(Boolean);
}

const evidenceOf = (evidence) => evidence.map((e) => [
  h("dt", null, "Evidence"),
  h("dd", null, h("span", { class: "quiet" }, `${e.tool}, ${e.args}: `), e.text),
]);

function linkCard(link, dependency) {
  const { initiator: from, receiver: to } = link;
  return h("div", { class: "card" }, h("dl", null,
    h("dt", null, "Caller"),
    h("dd", null, h("div", { class: "address" }, from.address || "Address not known"), h("div", null, `${from.element} in ${from.service}`), whereOf(from)),
    from.place && h("dd", { class: "full" }, codeOf(from.place)),
    h("dt", null, "Receiver"),
    to
      ? h("dd", null, h("div", { class: "address" }, to.address || "Address not known"), h("div", null, `${to.element} in ${to.service}`), whereOf(to),
        to.place && h("details", null, h("summary", null, "Code"), codeOf(to.place)))
      : h("dd", null, `${dependency.target}; receiving endpoint not known`),
    h("dt", null, "Match"),
    h("dd", null, link.match_source === "Static" ? "Static rule" : link.match_source, link.kind === dependency.kind ? "" : `, ${kindOf(link.kind).name.toLowerCase()}`),
    evidenceOf(link.evidence)));
}

function leftOutCard(item) {
  const { point } = item;
  return h("div", { class: "card" }, h("dl", null,
    h("dt", null, "Call"),
    h("dd", null, h("div", { class: "address" }, point.address || "Address not known"), h("div", null, `${point.element}, ${protocolOf(point.protocol).name}`), whereOf(point)),
    h("dt", null, "Reason"),
    h("dd", null, REASONS[item.reason] || item.reason, item.note && `: ${item.note}`),
    evidenceOf(item.evidence),
    point.place && h("dd", { class: "full" }, h("details", null, h("summary", null, "Code"), codeOf(point.place)))));
}

/* `page`: data, labels, tab, visible(index), select(selection). */
function dependencyRow(page, index, name) {
  const d = page.data.dependencies[index];
  const text = [protocolOf(d.protocol).name, d.kind === "Business" ? "" : kindOf(d.kind).name.toLowerCase(), plural(d.links.length, "link")];
  return h("li", null, h("button", { type: "button", class: "row", click: () => page.select({ dependency: index }, true) },
    h("span", null, name), h("span", null, text.filter(Boolean).join(", "))));
}

function dependencyList(page, title, end, other, service, none) {
  const all = page.data.dependencies.map((d, i) => i).filter((i) => page.data.dependencies[i][end] === service);
  const shown = all.filter(page.visible);
  const hidden = all.length - shown.length;
  return [
    h("h3", null, `${title} (${shown.length})`),
    shown.length ? h("ul", { class: "rows" }, shown.map((i) => dependencyRow(page, i, page.data.dependencies[i][other]))) : !hidden && quiet(none),
    hidden ? quiet(`${plural(hidden, "dependency", "dependencies")} hidden by the filters.`) : "",
  ].filter(Boolean);
}

function servicePanel(page, name) {
  const service = page.data.services.find((s) => s.name === name);
  const unmatched = page.data.unmatched.filter((u) => u.point.service === name);
  return [
    backButton(page),
    h("h2", null, name),
    quiet(service.language === "Other" ? "No Java, Python or Go source" : service.language),
    dependencyList(page, "Called by", "target", "source", name, "No service calls it."),
    dependencyList(page, "Calls", "source", "target", name, "It calls no other service."),
    unmatched.length ? [h("h3", null, `Calls without a match (${unmatched.length})`), unmatched.map(leftOutCard)] : "",
    h("h3", null, `Endpoints (${service.endpoints.length})`),
    service.endpoints.length
      ? h("details", null, h("summary", null, "Show"), h("ul", { class: "rows" }, service.endpoints.map((e) =>
        h("li", null, h("div", { class: "address" }, e.address), h("div", { class: "file" }, e.file), h("div", { class: "signature quiet" }, e.function)))))
      : quiet("No REST endpoints found."),
  ];
}

function dependencyPanel(page, index) {
  const d = page.data.dependencies[index];
  const service = (name) => h("button", { type: "button", class: "link", click: () => page.select({ service: name }, true) }, name);
  const cards = d.links.map((link) => linkCard(link, d));
  const more = cards.slice(SHOWN_LINKS);
  return [
    backButton(page),
    h("h2", null, service(d.source), " \u2192 ", service(d.target)),
    quiet(`${protocolOf(d.protocol).name}, ${kindOf(d.kind).name.toLowerCase()}, ${plural(d.links.length, "link")}`),
    page.visible(index) ? "" : quiet("Hidden in the graph by the filters."),
    cards.slice(0, SHOWN_LINKS),
    more.length ? h("details", null, h("summary", null, `${more.length} more`), more) : "",
  ];
}

const backButton = (page) => h("p", null, h("button", { type: "button", class: "link", click: () => page.select(null) }, "Back to overview"));

function grouped(page, items, none) {
  if (!items.length) return [quiet(none)];
  const services = new Map();
  for (const item of items) services.set(item.point.service, [...(services.get(item.point.service) || []), item]);
  return [...services].sort(([a], [b]) => (a < b ? -1 : 1)).map(([name, own]) =>
    h("details", { open: services.size < 4 ? "" : undefined }, h("summary", null, `${name || "No service"} (${own.length})`), own.map(leftOutCard)));
}

function overviewPanel(page) {
  const { services, dependencies, unmatched, excluded } = page.data;
  const tabs = {
    services: [`Services (${services.length})`, () => [h("ul", { class: "rows" }, services.map((s) => {
      const count = (end) => dependencies.filter((d, i) => d[end] === s.name && page.visible(i)).length;
      return h("li", null, h("button", { type: "button", class: "row", click: () => page.select({ service: s.name }, true) },
        h("span", null, s.name), h("span", null, `${s.language}, ${count("target")} in, ${count("source")} out`)));
    }))]],
    unmatched: [`Without a match (${unmatched.length})`, () => [
      quiet("Calls found in the source for which no receiving service was found."), ...grouped(page, unmatched, "Every call has a match.")]],
    excluded: [`Excluded (${excluded.length})`, () => [
      quiet("Calls left out on purpose: they do not go to a service of the project."), ...grouped(page, excluded, "No call was excluded.")]],
  };
  const buttons = Object.entries(tabs).map(([id, [title]]) =>
    h("button", { type: "button", "aria-pressed": String(page.tab === id), click: () => page.open(id) }, title));
  return [
    h("h2", null, "Overview"),
    quiet("Select a service or a dependency, here or in the graph."),
    h("div", { class: "tabs" }, buttons),
    tabs[page.tab][1](),
  ];
}
