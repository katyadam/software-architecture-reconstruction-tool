# Design

## Decisions

- **Only `agentic`.** In `cli` a refused endpoint goes on to the fuzzy fallback, which brings it back or adds a new wrong link: `/v1/user-{a}` then reaches `/v1/order-{x}`. To prevent that, the frozen baseline would need one more rule.
- **A hole after a whole word or another hole can hold more path**, `shop{path}` for `/shop/orders`. The alignment from the end then puts `shop{path}` beside `orders`, or beside `lines` if the prefix `/shop` was lost. So the start of such a segment tells nothing. After `order-` the segment goes on, and its start counts.
- **Only plain text is known text**: letters, digits and `-_.~`. Anything else gives no answer and fits as before: `:id`, `<int:id>`, `*`, a pattern in a variable, `%20`, and `&page=1` after a hole that holds a query.
- **Case is ignored**, as before for a segment with a hole.
- **The first segment of `/order-items-{a}/lines`** was skipped as if it were the base url. A target that starts with `/` and a word has no base url there.

## Not done

- **#321, a generic first word.** The source of the wrong link and of a right one is the same: `{url}/api/{a}/{b}` can call `/api/orders/{i}`. Three rules were measured: no evidence from words that several services serve, the same for a single equal word, and for a single equal word that links several services. Each loses a correct edge of a corpus (`/orders` of the eventuate customers-and-orders gateway), and none removes a wrong one. They do not help either if only one service serves `api`.
- **#328, a query or more path in a hole.** Values that callers pass already decide (`?a=1`, `/5`). For an unknown value nothing in the source tells.

## Known limits

- `/orderitems{a}` and `/order-items-{a}{query}` still match `/order` if another word is equal.
- Without a wrong match, a weaker one can come up that it hid: `/lines` for `/order-items-{a}/lines`. It was linked before too when nothing hid it.
- Text between two holes is not compared, and text with other characters (`{id}:cancel`) fits every literal.
- An argument that is only a slash and a hole, `"/" + id`, counts as unknown, so its call keeps the hole `/users{path}` (`argument_texts.rs` of `extractor-runtime`).

## Placement

| Piece | File |
|---|---|
| Can two segments be equal | `models/src/path_words.rs` |
| Alignment, first segment of a rooted target | `agentic/matcher/src/http/{segments,mod}.rs` |
