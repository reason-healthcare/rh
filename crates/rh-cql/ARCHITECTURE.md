# rh-cql Architecture

`rh-cql` is the CQL engine crate in `rh`. It parses Clinical Quality Language
(CQL), resolves it against model information, emits HL7 Expression Logical Model
(ELM), and provides a native ELM evaluator for local execution and conformance
work.

The stable center of the crate is the CQL-to-ELM engine. Experimental analytics
and SQL-on-FHIR artifact generation live at the bottom of this document because
they are downstream consumers of ELM, not the core execution architecture.

## Responsibilities

`rh-cql` owns these boundaries:

- CQL parsing into a syntax-preserving parser AST.
- Semantic analysis into a typed AST with resolved symbols, scopes, types,
  operators, conversions, retrieves, and diagnostics.
- ELM emission into serializable HL7 ELM Rust structs and JSON.
- Optional CQL-to-ELM source maps.
- Native ELM evaluation for local execution, test fixtures, debugging, and
  conformance comparison.
- Inspectable helper artifacts derived from ELM.

The crate does not own a production analytics runtime. Production execution over
large FHIR stores, warehouses, lakehouses, DataFusion, Spark, DuckDB, Trino,
Postgres, or managed terminology services is an environment-specific concern.

## Engine Overview

The main engine is intentionally staged:

```mermaid
flowchart LR
    source["CQL source"] --> parser["Parser\nparser/*"]
    parser --> ast["parser::ast::Library"]
    ast --> semantics["SemanticAnalyzer\nsemantics/*"]
    semantics --> typed["TypedLibrary\nTypedNode metadata"]
    typed --> emitter["ElmEmitter\nemit/*"]
    emitter --> elm["elm::Library"]
    elm --> json["ELM JSON\noutput.rs"]
    elm --> evaluator["Native ELM evaluator\neval/*"]
    emitter --> sourcemap["SourceMap\noptional"]
```

The important architecture choice is that CQL is not translated directly from
parser nodes to JSON. The typed AST is an explicit middle layer. That keeps
syntax parsing, semantic resolution, ELM shape, and runtime evaluation separate
enough to test and evolve independently.

## Compiler Pipeline

All public compile entry points in `compiler.rs` delegate to the shared internal
pipeline. The pipeline can stop after validation, emit ELM, or emit ELM plus a
source map.

### 1. Parse CQL

The parser is a hand-written `nom` parser under `parser/`.

Input:

- CQL source text.

Output:

- `parser::ast::Library`.

The parser AST preserves source-level CQL structure: library headers, usings,
includes, declarations, expressions, retrieves, queries, terminology references,
and source spans. It does not resolve model members or operator overloads.

### 2. Analyze Semantics

Semantic analysis lives under `semantics/` with supporting type and operator
logic in `datatype.rs`, `types.rs`, `operators.rs`, `conversion.rs`, and
`modelinfo.rs`.

Input:

- `parser::ast::Library`.
- `CompilationContext`.
- `CompilerOptions`.
- A `ModelInfoProvider`.

Output:

- `TypedLibrary`.
- Diagnostics.

This stage resolves:

- library and definition scopes;
- expression references, function references, parameters, codes, value sets,
  and code systems;
- model types, members, choice types, and retrieve data types;
- CQL operator overloads and result types;
- implicit conversions allowed by the selected options;
- source spans and node ids carried on `TypedNode<T>`.

The default model boundary is FHIR R4, but callers can supply a different
`ModelInfoProvider` through `CompilationContext` or `compile_with_model`. The
parser does not contain FHIR-specific knowledge.

### 3. Emit ELM

ELM emission lives under `emit/`.

Input:

- `TypedLibrary`.

Output:

- `elm::Library`.
- Optional `SourceMap`.

The emitter converts typed CQL constructs into ELM structs. Because overloads,
types, scopes, and retrieve metadata are already resolved, emission is mostly a
structural lowering step rather than a second semantic pass.

`output.rs` serializes the ELM model to JSON. The JSON boundary is used by the
CLI, tests, downstream tools, and interop checks against other CQL engines.

### 4. Validate, Explain, and Serialize

The same staged pipeline supports multiple public surfaces:

- `compile`, `compile_with_model`, `compile_with_libraries`, and
  `compile_to_json`.
- `validate` for syntax and semantic checks without ELM output.
- `explain_parse` and `explain_compile` for human-readable diagnostics.
- `compile_to_elm_with_sourcemap` for CQL source to ELM source maps.

The CLI exposes the same surfaces through `rh cql compile`, `rh cql validate`,
`rh cql info`, `rh cql explain`, and related subcommands. Use global
`--format json` when command output is consumed by tools.

## CQL Model

CQL authoring concepts enter the engine through the parser and semantic layers.
The compiler treats a CQL library as the compilation unit.

Key CQL constructs:

- Library metadata: `library`, `using`, `include`, `context`.
- Declarations: parameters, value sets, code systems, codes, concepts,
  expressions, and functions.
- Expressions: literals, operators, calls, references, conditionals, intervals,
  lists, tuples, queries, retrieves, and type operations.
- Clinical data access: retrieves such as `[Condition: "Diabetes"]`, resolved
  against model information and terminology references.

The parser records the shape. Semantic analysis decides what names mean, what
types expressions produce, and what ELM operation should represent each
construct.

## ELM Model

The `elm.rs` and `elm/` modules define the serializable ELM object model used by
the compiler and evaluator.

ELM is the engine's durable semantic artifact:

- It is independent of the CQL parser AST.
- It can be serialized to and parsed from JSON.
- It can be evaluated by `eval/`.
- It can be inspected by analytics helper code.
- It is the fixture and interop boundary for comparison with other CQL tooling.

The compiler may include annotations, locators, result type names, and source
map correlation depending on options. Those are side channels over the same ELM
library structure; they should not be required for semantic execution.

## Native ELM Evaluation

The `eval/` module executes ELM directly. It is used for local execution,
compiler development, conformance fixtures, debugging, and artifact comparison.

Major pieces:

- Runtime values for CQL primitives, intervals, lists, tuples, quantities, and
  model-backed data.
- `EvalContext` and builder APIs for clock, parameters, data providers,
  terminology providers, and included libraries.
- Operator implementations split by domain: arithmetic, comparison, logic,
  strings, temporal values, conversions, intervals, lists, queries, and
  clinical/model access.
- Retrieve and query evaluation over provider-supplied data.
- Trace-enabled evaluation through `evaluate_elm_with_trace`.

The evaluator consumes ELM, not parser AST:

```text
CQL source -> parser AST -> typed AST -> ELM library -> eval::evaluate_elm
```

That boundary keeps runtime behavior aligned with the serialized artifact that
other tools also consume.

### Terminology Snapshot Boundary

`terminology/` extracts library-qualified requirements from the CQL library
closure and loads validated, immutable FHIR R4 ValueSet snapshots. Snapshot
preparation and any terminology-server access belong to the separate
private `reasonhealth-analytics` repository (access required); native
evaluation reads the saved snapshot without network access. Fixture-scope
expansions require explicit preparation
justification and `--allow-fixture` at consumption. Requirement identity keeps
the declaring library and ValueSet versions distinct. CQL membership compares
`system` and `code`, ignoring display and patient `Coding.version`; terminology
versions select the expansion. See the [CQL CLI guide](../../apps/rh-cli/docs/CQL.md#prepare-and-use-a-terminology-snapshot)
for commands and the [Analytics snapshot guide in the private repository](https://github.com/Vermonster/reasonhealth-analytics/blob/main/docs/value-set-snapshots.md)
for preparation and provenance details.

The public `terminology` module preserves its entrypoints through five private
modules:

| Module | Responsibility |
|---|---|
| `schema` | Versioned JSON types and schema constants |
| `requirements` | Declaration identity and transitive requirement extraction |
| `validation` | Pure FHIR expansion and terminology metadata checks |
| `loader` | Snapshot files, digests, bindings, and provider construction |
| `provider` | Qualified membership/expansion and legacy alias ambiguity |

## Library and Dependency Handling

The `library/` module provides source providers and compiled library management
for includes. Compilation and evaluation both need a stable way to resolve
library identifiers and versions without binding the parser to filesystem or
package layout assumptions.

Includes are resolved into compiled libraries before dependent expressions are
used. Public APIs such as `compile_with_libraries` and
`evaluate_elm_with_libraries` expose this boundary explicitly.

## Diagnostics

Diagnostics flow through `reporting.rs` and are collected where possible rather
than stopping at the first recoverable issue.

Important diagnostic boundaries:

- parser errors from `parser/`;
- semantic, type, conversion, and operator errors from `semantics/`, `types.rs`,
  `conversion.rs`, and `operators.rs`;
- ELM/source-map serialization errors from output surfaces;
- evaluator errors from `eval/`;
- experimental lowering diagnostics from analytics helpers.

CLI JSON output wraps diagnostics in the standard `rh` envelope, which makes the
commands suitable for scripting and agent workflows.

## Module Map

```text
src/
|-- analytics.rs          # Experimental inspection/planning/artifact helpers
|-- compiler.rs           # Public compiler API and shared pipeline
|-- conversion.rs         # FHIRHelpers-style conversion lookup/wrapping
|-- datatype.rs           # Internal semantic type model
|-- elm.rs, elm/          # ELM structs and serialization model
|-- emit/                 # Typed AST -> ELM emission
|-- eval/                 # Native ELM evaluator
|-- explain/              # Explain helpers
|-- library/              # Source providers and compiled library handling
|-- modelinfo.rs          # ModelInfo model
|-- modelinfo_xml/        # ModelInfo XML loading helpers
|-- operators.rs          # Semantic operator resolution
|-- options.rs            # Compiler options
|-- output.rs             # ELM JSON output
|-- parser/               # CQL parser and parser AST
|-- preprocessor.rs       # Library info extraction
|-- provider.rs           # ModelInfo providers
|-- reporting.rs          # Diagnostics
|-- semantics/            # Semantic analyzer, scopes, typed AST
|-- sourcemap.rs          # CQL source to ELM source maps
|-- types.rs              # Type resolution helpers
`-- wasm.rs               # WASM-specific entry points
```

## Extension Points

### Adding CQL Language Support

1. Add syntax and AST shape in `parser/`.
2. Add semantic resolution, typing, and diagnostics in `semantics/`, `types.rs`,
   `operators.rs`, or `conversion.rs`.
3. Add ELM emission in `emit/`.
4. Add native evaluator support in `eval/` when the construct should execute
   locally.
5. Add conformance or golden fixture coverage.

### Adding Model Support

Model-specific knowledge should enter through `ModelInfoProvider` and model
metadata, not through parser rules. New model work usually belongs in
`modelinfo.rs`, `modelinfo_xml/`, `provider.rs`, and semantic type/member
resolution.

### Adding Evaluator Support

Evaluator work should consume ELM nodes and runtime values. Avoid reaching back
into parser AST or source text. When a feature needs external data, add or
extend provider traits instead of embedding storage assumptions into operator
code.

## Experimental SQL-on-FHIR Support

The SQL-on-FHIR path is experimental. It is a downstream artifact and planning
layer over ELM, not the core CQL execution engine.

Current goals:

- inspect compiled ELM;
- extract data requirements;
- build an inspectable relational plan;
- report what can and cannot lower;
- emit deterministic SQL-on-FHIR ViewDefinition artifacts;
- emit SQLQuery `Library` artifacts or raw SQL for backend experiments;
- emit a runtime manifest that references generated artifacts.

Current CLI path:

```bash
rh cql elm inspect measure.cql
rh cql elm deps measure.cql
rh cql data-requirements measure.cql --format json
rh cql plan measure.cql --target relational --display-format pretty
rh cql lower-check measure.cql --target sql-on-fhir
rh cql emit-views measure.cql --out views/
rh cql emit-sql measure.cql --views views/ --out query-library.json
rh cql emit-runtime measure.cql --views views/ --query query-library.json --out measure-runtime.json
```

`elm inspect` and `elm deps` compile CQL input internally before inspecting ELM;
they do not accept an exported ELM JSON file as input.

### Analytics Helper Layer

`analytics.rs` provides JSON-serializable helper artifacts:

- `ElmInspection` for library identity, usings, includes, parameters,
  terminology declarations, definitions, retrieves, node counts, and dependency
  information.
- `DataRequirements` for resources, retrieves, value sets, code systems, and
  parameters required by a library.
- `RelationalPlan` for the experimental CQL/ELM-to-relational boundary.
- `LowerCheckReport` for recognized, fallback, and unsupported ELM node kinds.
- `ViewDefinitionArtifact`, SQLQuery Library output, SQL text, and runtime
  manifest output.

These artifacts are intended to be reviewed in git, tested as fixtures, and
consumed by external runtimes without linking to compiler internals.

### Experimental Relational Algebra

#### Typed plan for named expressions

The named-expression pilot lowers the ELM for a direct FHIR R4 Condition
retrieve with a versioned ValueSet in Patient context to a
[`ExecutableRelationalPlan`](src/analytics/executable_plan.rs).
`cql plan --expression` displays the plan. `emit-views --expression`
uses the scan to generate the input ViewDefinition. `emit-sql --expression`
validates that view and generates SQL text and its SQLQuery Library from
the same plan.

| Node or extension | Relation to relational algebra | Behavior in the typed plan |
|---|---|---|
| `Scan` | Base relation | Specifies the FHIR R4 Condition resource, Patient context, and typed Condition and patient keys. |
| `Scan.coding` | FHIR projection | Expands `code.coding` with `forEachOrNull`, keeping each system and code paired with the same Condition and patient keys. |
| `ValueSetRef` and `TerminologyRequirement` | CQL terminology binding | Resolves the ELM ValueSet reference to a library-qualified requirement. The SQLQuery Library carries its ID, canonical URL, and ValueSet version for binding to a saved expansion. |
| `InValueSet` | CQL membership predicate | Emits `EXISTS` against `rh_valueset_members`. A row qualifies when the requirement ID, system, and code match. |
| `SelectDistinct` | Projection with duplicate elimination | Returns each `(id, patient_id)` pair once, even when several codings for the same Condition match. |

See [Terminology Snapshot Boundary](#terminology-snapshot-boundary) for how
the versioned expansion is prepared and consumed.

#### Diagnostic plan and default emission

The [relational analytics plan](../../docs/cql-sql-on-fhir-relational-plan.md)
describes the broader pipeline. The default CLI helpers use these paths
when no expression is selected:

```text
ELM library
  -> relational_plan: diagnostic operator tree
  -> lower_check: ELM node-kind classification
  -> data_requirements: retrieves in the supplied library
       -> ViewDefinition artifacts
       -> retrieve-based SQL text / SQLQuery Library

ELM metadata + artifact paths + result mappings -> runtime manifest
```

`emit_sql_text` uses the retrieve-based path shown above. The CLI's
`compile_library_for_analysis` supplies the main compiled library, not the
included-library closure. Recognizing a node kind therefore does not establish
that its dependencies or semantics reach generated SQL.

The serialized `RelNode` shape is deliberately simple while the lowerer matures:

```json
{
  "op": "Filter",
  "detail": {},
  "inputs": [
    { "op": "Scan", "detail": { "resource": "Condition" } },
    { "op": "Expr", "detail": { "kind": "Equal" } }
  ]
}
```

The current sketch uses conventional relational operator names with limited
CQL/FHIR metadata. These are plan descriptions, not implemented execution
semantics:

| Node or extension | Relation to relational algebra | Current purpose |
|---|---|---|
| `Scan` | Base relation | Records the FHIR type/resource of a retrieve; omits its terminology predicate. |
| `Filter` | Selection | Attaches a first-pass sketch of a query's `where` expression. |
| `Project` | Projection | Attaches a first-pass sketch of a query's return expression. |
| `SemiJoin` | Semijoin | Records CQL `with` and its relation; omits the `suchThat` predicate. |
| `AntiJoin` | Antijoin | Records CQL `without` and its relation; omits the `suchThat` predicate. |
| `Aggregate` | Grouping/aggregation | Marks the presence of a query aggregate without preserving its computation. |
| `Exists` | Existential quantification over a relation | Retains the first-pass operand plan. |
| `Sort` / `SortMeta` | Ordering | Marks sorting without preserving its complete keys or direction. |
| `As` | Type annotation | Records the target type and operand plan. |
| `Expr.kind` | CQL expression extension | Records only the expression kind, without operands, literal values, or reference bindings. |
| `ValueSetRef` | CQL terminology reference | Labels a visited ValueSet reference in `Expr.kind`. |
| `InValueSet` / `AnyInValueSet` | CQL terminology predicates | Label single-value and list membership tests in `Expr.kind`. |
| `Scan.detail.dataType` | FHIR/CQL metadata extension | Preserves the ELM model type such as `{http://hl7.org/fhir}Condition`. |
| `Scan.detail.resource` | FHIR/CQL metadata extension | Normalizes model types to resource/table names such as `Condition`. |
| `SemiJoin.detail.relationship` | CQL query extension | Preserves the source relationship intent for `with`. |
| `AntiJoin.detail.relationship` | CQL query extension | Preserves the source relationship intent for `without`. |
| `Unsupported.detail.elmType` | Lowering diagnostic extension | Makes unsupported ELM shapes explicit and testable. |
| `target` | Planning metadata extension | Names the backend vocabulary being inspected, such as `relational` or `sql-on-fhir`. |

Currently recognized expression kinds include boolean, comparison, terminology,
timing, property, literal, reference, arithmetic, control-flow, nullological,
list, structured-value, membership, clock, conversion, and sort-metadata forms:

```text
And, Or, Not,
Equal, Equivalent, NotEqual, Less, LessOrEqual, Greater, GreaterOrEqual,
InValueSet, AnyInValueSet,
Overlaps, IncludedIn, Includes, In,
Before, After, SameOrBefore, SameOrAfter,
Property, Literal,
ValueSetRef, CodeRef, ExpressionRef, ParameterRef, AliasRef,
Add, If, Case, Coalesce, IsNull,
List, Tuple, Instance, SingletonFrom, First, As,
Today, ToDateTime, ToQuantity, ToConcept,
ByColumn, ByExpression, ByDirection
```

Notes on the boundary:

- `As` plans as an `As` relational node carrying the target type as plan
  detail, with the operand as its input.
- Type specifiers (`NamedTypeSpecifier`, `ListTypeSpecifier`,
  `IntervalTypeSpecifier`, `TupleTypeSpecifier`, `ChoiceTypeSpecifier`,
  `ParameterTypeSpecifier`) are counted as type metadata, never as lowering
  targets.
- `ByColumn`, `ByExpression`, and `ByDirection` are sort metadata carried by a
  `Query`; the `Query` remains the real lowering target.
- `FunctionRef` nodes that remain after canonical system-function emission
  (user-defined CQL functions and context-dependent functions such as
  `AgeIn<unit>At`) are classified under `fallbackNodes`. The report's phrase
  "supported via fallback" describes the node-kind policy; it does not check
  that a particular function body can evaluate or arrange runtime fallback.

`lower_check` sets `supported: true` when `unsupportedNodes` is empty, even when
`fallbackNodes` is nonempty. It does not validate generated SQL equivalence or
the completeness of the plan. For example, `FunctionRef` can be classified as
fallback while appearing as `Unsupported` in the plan. The `target` field is a
label, not a backend-specific capability check.

The query planner currently visits only the first source, and generic `Expr`
nodes lose their operands. These placeholders need typed expressions, resolved
library/reference dependencies, terminology, parameters, and full query
semantics before an emitter can use the plan as an executable contract.

### ViewDefinition, SQLQuery, and Runtime Manifest Output

`emit_view_definitions` derives deterministic SQL-on-FHIR ViewDefinition
artifacts from retrieve requirements. Each resource gets stable columns used by
the current analytics fixtures, including `id`, `patient_id`, selected scalar
paths, and code coding expansions when needed.

`emit_sql_text` builds one CTE per retrieve and selects the first CTE. Static
ValueSet retrieve filters use `EXISTS` against `rh_valueset_members`, keyed by
the compiler-emitted requirement ID, system, and code; `DISTINCT` preserves
resource cardinality for multiple matching codings. The CLI uses
`try_emit_sql_text_with_terminology_requirements` to reject unresolved ValueSets;
compatibility wrappers returning strings emit an invalid-SQL diagnostic on
error. New library callers should use the checked API. With no retrieve CTE it selects the first supplied
view (or the placeholder name `generated_view`). `emit_sql_query_library`
wraps the SQL in a FHIR `Library` with SQLQuery metadata, dependencies on
emitted views, and terminology requirements. The CLI supplies the full declaration
closure; the default library helper derives only local ELM declarations. Neither path implements
full clinical predicates or complete measure semantics.

`emit_measure_runtime_manifest` writes a JSON manifest that references the query
and views rather than embedding compiler internals. Its result mappings come
from the caller; it does not derive clinically correct populations. Parameter
metadata does not ensure that the generated SQL uses those parameters.

ReasonHealth Analytics consumes these JSON artifacts and owns FHIR projection,
Arrow/DataFusion execution, and result comparison. It does not currently
execute the relational plan or provide CQL fallback evaluation. The native
`rh-cql` evaluator is a separate validation path, with its own
[remaining CMS122 gaps](docs/user-defined-function-eval-plan.md#verification).

### Experimental Limits

The current SQL-on-FHIR support is retrieve-oriented and incomplete. Known gaps
include:

- complete CQL query semantics;
- full clinical/query semantics surrounding a static terminology filter;
- general terminology-server operations and expansion (handled at preparation time);
- interval precision rules;
- quantity and UCUM normalization;
- complex list semantics;
- query optimization;
- backend-specific planning;
- full measure population extraction.

These limits are not yet fully captured by `lower_check` or `Unsupported` plan
nodes. Executable emission must eventually reject required unresolved semantics
and be verified against expected patient membership. New artifact targets
should consume the completed semantic plan rather than re-walking CQL source.
