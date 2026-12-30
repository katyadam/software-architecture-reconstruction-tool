# Proposal

## Why

- A service lets a library fetch the keys or user data of the login service. The url is only a setting or a constructor argument.
- No HTTP call is extracted, so the link to the login service is missing (#407).

## What Changes

- Settings of Spring Security, older Spring OAuth and MicroProfile JWT that cause a request become an ordinary call with that url and method.
- `PyJWKClient(url)` of PyJWT becomes an ordinary `GET`.
- `<<:` in a compose file is read, for a service or its variables. Without it such a url has no value.
- Existing resolution and matching do the rest. No new matching rule.

## Impact

- `java-extractor`: new `properties/login_urls.rs`. `python-extractor`: new `restcalls/identification/login_keys.rs`. `extractor-runtime`: new `pipeline/login_calls.rs`. `env-scraper`: merged maps of compose files. Both tools.
- Jev input can change: there are more calls.
