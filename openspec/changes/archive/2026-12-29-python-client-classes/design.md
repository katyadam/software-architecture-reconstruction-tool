# Design

## Decisions

- **One cause.** The request in the wrapper, the unknown method, `await`, keyword-only parameters, other files and several levels already worked for functions of a module and for subclasses. Only the class of the field was missing.
- **What the class makes counts first**, by the rule that exists. Then the parameter. Two values give nothing.
- **No type, no class.** A field without annotation gets nothing, even if one class of the project alone has a method of that name. With that guess `self.queue.send("/x")` was a call of `Transport.send` and gave a false edge (fixture `et_n_untyped_other_object`).
- **Each caller has its own path.** The values of one call stay together, as for functions of a module.
- **Known callers do not hide unknown ones.** An object that comes from outside can have other holders, without a type or with that of a base class. With known callers only their values counted, and the edges of the others were lost (`et_l_*`, `et_m_host`). So a method that is known through such a field also keeps what it gives alone, as before this change.
- **Only calls on the field itself.** Annotations of variables and return values keep their rule, so no other result changes.

## Placement

- `python-extractor`: `restcalls/evaluation/given_fields.rs` (new, the class of such a field), `methods.rs` (asks it).
- `extractor-runtime`: `callers/` asks the language if a call is on such an object. Neutral.

## Known limits

- A field that only the body of the class declares, as in a dataclass.
- An untyped parameter, also if every maker of the object passes the same class; `self.t: T = t` with an untyped `t`.
- A field that copies another field or an attribute: `self.t = other.t`.
- Several fields set at once: `self.t, self.log = t, log`.
- A variable for the field: `t = self.t; t.request(..)`.
- If the code does not show which object a holder gets, each known base url of the class counts for its paths, as for functions with typed parameters.
- A field of a base type runs the method of the base type, not that of a subclass.
