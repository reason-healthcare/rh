# VCL reference alignment

## What changed upstream

The FHIR IG Guidance [CI build](https://build.fhir.org/ig/FHIR/ig-guidance/vcl.html) is draft guidance, not a normative VCL release. Its [source revision](https://github.com/FHIR/ig-guidance/blob/1de22ff7a1d4e38e85142b5791c33866a3ba500a/input/pagecontent/vcl.md) defines a compact ValueSet Compose Language, including v1 implicit ValueSet canonicals. Michael Lawley [clarified on FHIR Zulip](https://chat.fhir.org/#narrow/channel/179202-terminology/topic/VCL/near/572054756) that internal hyphens follow the grammar, quoted newlines are excluded, and code lists deliberately need two or more values.

In the [December 3, 2026 FHIR Zulip update](https://chat.fhir.org/#narrow/channel/179202-terminology/topic/VCL/near/645740472), Grahame Grieve noted that Java core and the FHIRsmith JavaScript parser had been rewritten and share a test suite. The [suite and interpretation notes](https://github.com/FHIR/fhir-test-cases/tree/a1492c50d42ea2339c1dc988dbf7397e650d1852/vcl) define reproducible conventions where the guidance is ambiguous or incomplete. Treat those conventions as an interoperability target, not standardization. The [standardization discussion](https://chat.fhir.org/#narrow/channel/179202-terminology/topic/VCL/near/645892953) and [open playground refresh](https://github.com/jmandel/vcl-playground/pull/1) are not normative changes.

## Gap, change, and rollout plan

| Area | Before | This branch |
|---|---|---|
| Token boundaries and types | Bare URLs could absorb a semicolon; full URI versions were rejected in scopes; generic filter value parser admitted the wrong grammatical forms. | Stop URI/version at reserved expression delimiters; preserve full version URI; require a quoted regex, boolean existence operand, and two or more codes in a code list. Reject empty quotes, forbidden escapes, and CR/LF. A bare `A-B` remains a code; use `A - B` or group its operands for subtraction. Top-level brace filter lists remain an rh extension. |
| Implicit URLs | No v1 input support. | Decode the v1 suffix exactly once as UTF-8; `+` remains literal. Fail invalid percent forms, UTF-8, or missing required scopes; preserve nested URI escapes after decoding. Render generated v1 references with only unreserved bytes unescaped. No network fetch or terminology expansion takes place. |
| Scope and ValueSet references | A parenthesized `^...` produced a code-system wildcard. Scope could be lost during flattening, and a translation error in an OR branch could disappear. | Treat both spellings as canonical ValueSet references and preserve versions. Scope a term or group without leaking to union siblings. Preserve the reference fixtures' first-term system shorthand for simple AND operands when no enclosing scope exists; group an expression to give all terms a system explicitly. |
| Boolean rules | A comma could widen membership into a union. Nested OR/exclusion could merge filters with the wrong meaning or drop clauses. | Implement intersection, union and top-level exclusion. Retain unrepresentable nested terms as scoped implicit ValueSet references. Never emit both concept and filter in one component under [R4 vsd-3](https://hl7.org/fhir/R4/valueset-definitions.html#ValueSet.compose.include) and [R5 vsd-3](https://hl7.org/fhir/R5/valueset-definitions.html#ValueSet.compose.include): intersection of literal codes with filters becomes a filter plus a reference to the literal subset. |
| Nested filter values and projection | One nested filter could be flattened to a different operator; others were approximated as strings. Projection parsed but translation was unsupported. | Keep `in` / `not-in` and reference the scoped inner expression. Parse `of`, but return an explicit translation error instead of inventing semantics or silently adding a draft R6 extension. The existing filter enum uses the R5 vocabulary; `child-of` and `descendent-leaf` are not R4 filter codes. |

**Migration:** use `;` if a previous comma-separated expression was meant to *list alternative codes*. Rust/WASM callers that explicitly set `separate_conjunction_includes` (JS: `separateConjunctionIncludes`) still opt into the legacy union-by-includes behavior; the default now uses intersection. Use `(system)*`, not `^(system)`, for all codes in a code system. Replace previously accepted singleton code lists or regex without quotes with an operation appropriate to the intended meaning. A downstream terminology server must support implicit VCL canonicals to expand compositions that contain them, including nested filter operands.

**Next steps:** (1) Review the migration notes and exact fixture deltas in the draft PR. (2) Qualify generated implicit references against the Java/JS implementations and a versioned terminology server for a representative synthetic include, exclude and nested filter. Report server rejection separately from parser/translator coverage. (3) Consider separate, explicit R4/R5/R6 output targets; implement the R6 `of` encoding and its negative cases only against a confirmed target contract. Do not advertise normative or terminology-server conformance on the strength of JSON comparison alone.

## Reproduce the comparison

The reference is pinned and external; normal tests run without network access. Download the fixture explicitly for a comparison:

```sh
curl -fsSLo /tmp/vcl-tests.json https://raw.githubusercontent.com/FHIR/fhir-test-cases/a1492c50d42ea2339c1dc988dbf7397e650d1852/vcl/vcl-tests.json
VCL_REFERENCE_FIXTURE=/tmp/vcl-tests.json cargo test -p rh-vcl --test reference_alignment upstream_reference_fixture -- --ignored --nocapture
```

At rh `974a5b159`, **69/107** cases matched the exact compose-or-error expectation. The aligned branch matches **95/107** and **10/10** URL-decoding fixtures. The 12 intentional compose differences are pinned by name in the test: three lower literal-code-plus-filter intersections without violating vsd-3, and nine require the R6 `of` extension. Those nine still parse where valid; exact translation differences are not counted as passes.
