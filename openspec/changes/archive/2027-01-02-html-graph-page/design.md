# Design

## Placement

- `agentic/cli/src/page/`: `mod.rs` fills the template, `data.rs` turns `Matches` into the data of the page, `source.rs` reads line and code of a call site, `text.rs` takes paths of the machine out of texts.
- `agentic/cli/assets/page/`: `template.html`, `page.css`, `graph.js` (looks and layout), `panel.js`, `page.js` (filters and selection), and `vendor/` with the libraries and their notices. All are compiled in with `include_str!`.

## Decisions

- **Always written, no flag.** Everything it needs is in memory and one more file costs milliseconds. A flag would hide the page from those who need it most, first-time users. The JSON files come first, so a failure of the page cannot lose them.
- **Own data, not the JSON files.** The page needs languages, lines and code, which the files lack, and does not need hashes, ids and arguments. The files stay byte for byte as they are.
- **The data sits in a `<script type="application/json">`** with `<`, `>`, `&`, U+2028 and U+2029 as `\u` escapes, so no text of the source can end the element. The script of the page writes texts with `textContent` only. A content security policy blocks every request.
- **A dependency is keyed by source, target and protocol**, so that REST and messages between two services stay two lines.
- **Lines do not come from `source_span`.** That span of a REST call covers its outermost class or function (in Java on average hundreds of lines), and Go has none. The project in memory has better data: the start of each function, and the offset of each identified call or message in it. The page shows the line of the call only if the elements of that function that fit the link all have one offset; else the line where the function starts, named as such; else no line. A route from configuration has a file only.
- **Code:** a few lines around the line that is shown, read again from the analysed file, with a limit on lines and length.
- **The language of a service** is the one most of its source files have; services without Java, Python or Go files are "other".
- **Paths are relative to the project.** The project directory, as given and as absolute path, is cut from file names and evidence.
- **Protocols differ by line pattern and arrow head**, not by colour alone; the kind has a mark at the middle of the line.
- **Short labels:** name parts that more than half of the services share at the start or end (`ts-`, `-service`) are left out if the names stay distinct. The side panel has the full name.
- **Services without a dependency** stand in rows below the graph: as part of the layout they pushed it into half of the window.
- **Limit:** extraction keeps no offset for Go REST calls and gRPC calls, so those show their function.
- **The layout is seeded**, so one graph looks the same each time it is opened.

## Alternatives

- The whole SAVAT application: needs a Java backend and PostgreSQL, and its data has no protocol, file, evidence or unmatched calls. Its layout settings and interaction are the model for this page.
- A separate Python script: a second tool to install, and it would have to parse the JSON again.
