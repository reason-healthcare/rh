//! Inspectable CQL analytics planning helpers.

use crate::elm::{Expression, Library, StatementDef};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

mod executable_plan;

pub use executable_plan::{
    executable_relational_plan, validate_executable_cql, ExecutableRelationalPlan,
};

/// Summary of an ELM library for humans and tools.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ElmInspection {
    /// Library name.
    pub library: Option<String>,
    /// Library version.
    pub version: Option<String>,
    /// Model declarations.
    pub usings: Vec<UsingSummary>,
    /// Included CQL libraries.
    pub includes: Vec<IncludeSummary>,
    /// Parameter names and types.
    pub parameters: Vec<ParameterSummary>,
    /// Value set definitions.
    pub value_sets: Vec<ValueSetSummary>,
    /// Code system definitions.
    pub code_systems: Vec<CodeSystemSummary>,
    /// Expression definition summaries.
    pub expressions: Vec<DefinitionSummary>,
    /// Function definition summaries.
    pub functions: Vec<DefinitionSummary>,
    /// Retrieve nodes found in expression bodies.
    pub retrieves: Vec<RetrieveRequirement>,
    /// Expression node type counts.
    pub expression_node_counts: BTreeMap<String, usize>,
    /// Dependency graph for named expression/function definitions.
    pub dependencies: Vec<DefinitionDependencies>,
}

/// ELM using declaration summary.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsingSummary {
    /// Local model identifier.
    pub local_identifier: Option<String>,
    /// Model URI.
    pub uri: Option<String>,
    /// Model version.
    pub version: Option<String>,
}

/// ELM include declaration summary.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IncludeSummary {
    /// Local include alias.
    pub local_identifier: Option<String>,
    /// Included library path.
    pub path: Option<String>,
    /// Included library version.
    pub version: Option<String>,
}

/// Parameter summary.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParameterSummary {
    /// Parameter name.
    pub name: Option<String>,
    /// ELM parameter type name.
    pub type_name: Option<String>,
}

/// Value set summary.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueSetSummary {
    /// Value set name.
    pub name: Option<String>,
    /// Value set canonical URL.
    pub id: Option<String>,
    /// Value set version.
    pub version: Option<String>,
}

/// Code system summary.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeSystemSummary {
    /// Code system name.
    pub name: Option<String>,
    /// Code system canonical URL.
    pub id: Option<String>,
    /// Code system version.
    pub version: Option<String>,
}

/// Named definition summary.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionSummary {
    /// Definition name.
    pub name: Option<String>,
    /// Evaluation context.
    pub context: Option<String>,
    /// ELM result type name.
    pub result_type_name: Option<String>,
}

/// Named definition dependency summary.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DefinitionDependencies {
    /// Definition name.
    pub name: String,
    /// Referenced expression definitions.
    pub expression_refs: Vec<String>,
    /// Referenced parameters.
    pub parameter_refs: Vec<String>,
    /// Referenced value sets.
    pub value_set_refs: Vec<String>,
    /// Referenced codes.
    pub code_refs: Vec<String>,
    /// Referenced functions.
    pub function_refs: Vec<String>,
}

/// Data requirements extracted from ELM.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataRequirements {
    /// Library name.
    pub library: Option<String>,
    /// Library version.
    pub version: Option<String>,
    /// Unique FHIR resource types required by retrieve nodes.
    pub resources: Vec<String>,
    /// Value sets declared by the library.
    pub value_sets: Vec<ValueSetSummary>,
    /// Code systems declared by the library.
    pub code_systems: Vec<CodeSystemSummary>,
    /// Parameters declared by the library.
    pub parameters: Vec<ParameterSummary>,
    /// Retrieve nodes found in expression bodies.
    pub retrieves: Vec<RetrieveRequirement>,
}

/// Retrieve requirement extracted from ELM.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RetrieveRequirement {
    /// Definition containing the retrieve.
    pub definition: String,
    /// Retrieved model type.
    pub data_type: Option<String>,
    /// Normalized resource name.
    pub resource: Option<String>,
    /// Template/profile identifier.
    pub template_id: Option<String>,
    /// Code property used by the retrieve.
    pub code_property: Option<String>,
    /// Code comparator used by the retrieve.
    pub code_comparator: Option<String>,
    /// Date property used by the retrieve.
    pub date_property: Option<String>,
    /// Value sets referenced by the retrieve code expression.
    pub value_set_refs: Vec<String>,
    /// ValueSet names with their ELM library qualifiers retained.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub value_set_uses: Vec<ValueSetUse>,
    /// The retrieve has an inline Code or Concept filter without a ValueSet reference.
    #[serde(default, skip_serializing_if = "is_false")]
    pub unsupported_code_filter: bool,
}

/// Qualified ValueSet declaration reference from a retrieve.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ValueSetUse {
    /// ValueSet definition name.
    pub name: String,
    /// ELM library alias, when the declaration is included from another library.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub library_name: Option<String>,
}

/// Relational plan for a CQL library.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelationalPlan {
    /// Library name.
    pub library: Option<String>,
    /// Target backend vocabulary.
    pub target: String,
    /// Planned named definitions.
    pub expressions: Vec<RelationalExpressionPlan>,
}

/// Relational plan for a named definition.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelationalExpressionPlan {
    /// Definition name.
    pub name: String,
    /// Root relational node.
    pub root: RelNode,
}

/// A simple, serializable relational node.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelNode {
    /// Node operation.
    pub op: String,
    /// Node details.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub detail: BTreeMap<String, String>,
    /// Input nodes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<RelNode>,
}

/// First-pass ELM node-kind classification with a target label.
///
/// This report does not validate executable lowering or SQL equivalence.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LowerCheckReport {
    /// Lowering target name.
    pub target: String,
    /// Whether `unsupported_nodes` is empty, even if `fallback_nodes` is not.
    pub supported: bool,
    /// ELM node kinds recognized by the first-pass allow-list.
    pub supported_nodes: Vec<NodeSupport>,
    /// ELM node kinds assigned neither a recognized nor a fallback classification.
    pub unsupported_nodes: Vec<NodeSupport>,
    /// ELM node kinds assigned an evaluator-fallback label, such as `FunctionRef`.
    /// This classification does not verify individual function bodies or provide
    /// a fallback executor to downstream runtimes.
    pub fallback_nodes: Vec<FallbackSupport>,
    /// Human-readable notes about the lowering boundary.
    pub notes: Vec<String>,
}

/// A node kind assigned an evaluator-fallback classification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FallbackSupport {
    /// ELM node kind.
    pub node_type: String,
    /// Encounter count.
    pub count: usize,
    /// Human-readable reason for the fallback classification.
    pub reason: String,
}

/// Count for a supported or unsupported ELM node kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeSupport {
    /// ELM node kind.
    pub node_type: String,
    /// Encounter count.
    pub count: usize,
}

/// SQL-on-FHIR ViewDefinition artifact emitted from CQL retrieves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewDefinitionArtifact {
    /// Logical model URL used by SQL-on-FHIR examples for ViewDefinition resources.
    pub resource_type: String,
    /// Logical id.
    pub id: String,
    /// Canonical URL for SQLQuery dependencies.
    pub url: String,
    /// SQL-safe view name.
    pub name: String,
    /// Draft status for generated artifacts.
    pub status: String,
    /// FHIR resource type this view projects.
    pub resource: String,
    /// Select clauses.
    pub select: Vec<ViewSelect>,
}

/// ViewDefinition select clause.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewSelect {
    /// Columns selected in this clause.
    pub column: Vec<ViewColumn>,
    /// Optional collection expression for row expansion.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub for_each_or_null: Option<String>,
}

/// ViewDefinition column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewColumn {
    /// FHIRPath expression.
    pub path: String,
    /// SQL-safe column name.
    pub name: String,
    /// Optional FHIR type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
}

/// Generated ViewDefinition bundle.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewGeneration {
    /// Generated ViewDefinition artifacts.
    pub views: Vec<ViewDefinitionArtifact>,
}

/// SQLQuery Library artifact emitted from a relational plan.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlQueryLibraryArtifact {
    /// FHIR resource type.
    pub resource_type: String,
    /// Logical id.
    pub id: String,
    /// Library name.
    pub name: String,
    /// Library title.
    pub title: String,
    /// Draft status for generated artifacts.
    pub status: String,
    /// SQLQuery type coding.
    pub r#type: CodeableConcept,
    /// ViewDefinition dependencies.
    pub related_artifact: Vec<RelatedArtifact>,
    /// Input parameters.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameter: Vec<ParameterDefinition>,
    /// SQL content attachments.
    pub content: Vec<SqlAttachment>,
}

/// FHIR CodeableConcept fragment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeableConcept {
    /// Codings.
    pub coding: Vec<Coding>,
}

/// FHIR Coding fragment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Coding {
    /// Code system.
    pub system: String,
    /// Code.
    pub code: String,
}

/// FHIR RelatedArtifact fragment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RelatedArtifact {
    /// Relationship type.
    pub r#type: String,
    /// Table label used by SQL.
    pub label: String,
    /// Canonical ViewDefinition URL.
    pub resource: String,
}

/// FHIR ParameterDefinition fragment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParameterDefinition {
    /// Parameter name.
    pub name: String,
    /// Use is always `in` for SQLQuery inputs.
    pub r#use: String,
    /// FHIR parameter type.
    pub r#type: String,
}

/// FHIR Attachment fragment for SQL content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlAttachment {
    /// SQL content type.
    pub content_type: String,
    /// Plain-text SQL extension.
    pub extension: Vec<SqlTextExtension>,
    /// Base64-encoded SQL.
    pub data: String,
}

/// Plain-text SQL extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlTextExtension {
    /// Extension URL.
    pub url: String,
    /// Plain SQL text.
    pub value_string: String,
}

/// Generated SQLQuery result.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SqlQueryGeneration {
    /// Plain SQL text.
    pub sql: String,
    /// SQLQuery Library artifact.
    pub library: SqlQueryLibraryArtifact,
}

/// ReasonHealth measure runtime manifest consumed by downstream runtimes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasureRuntimeManifest {
    /// Runtime artifact resource type.
    pub resource_type: String,
    /// Logical id.
    pub id: String,
    /// Source measure/library name.
    pub measure: String,
    /// SQLQuery Library artifact path.
    pub query: String,
    /// ViewDefinition artifact paths.
    pub views: Vec<String>,
    /// Runtime parameters.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<MeasureRuntimeParameter>,
    /// Result mappings extracted from query output.
    pub results: Vec<MeasureRuntimeResultDefinition>,
}

/// Measure runtime parameter metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasureRuntimeParameter {
    /// Parameter name.
    pub name: String,
    /// FHIR scalar parameter type.
    pub r#type: String,
    /// Whether callers must provide the parameter.
    pub required: bool,
}

/// Measure runtime result mapping.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasureRuntimeResultDefinition {
    /// Stable measure result name.
    pub name: String,
    /// Result kind. Current runtime consumers support `population`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// Result source. First slice supports `query`.
    pub source: String,
    /// Query result column to collect.
    pub column: String,
}

/// Inspect a compiled ELM library.
pub fn inspect_elm(library: &Library) -> ElmInspection {
    let mut expression_node_counts = BTreeMap::new();
    let mut retrieves = Vec::new();
    let mut dependencies = Vec::new();
    let mut expressions = Vec::new();
    let mut functions = Vec::new();

    for_each_definition(library, |name, summary, expression| {
        if summary.is_function {
            functions.push(DefinitionSummary {
                name: Some(name.clone()),
                context: summary.context,
                result_type_name: summary.result_type_name,
            });
        } else {
            expressions.push(DefinitionSummary {
                name: Some(name.clone()),
                context: summary.context,
                result_type_name: summary.result_type_name,
            });
        }

        if let Some(expr) = expression {
            let value = expression_to_value(expr);
            collect_node_counts(&value, &mut expression_node_counts);
            retrieves.extend(collect_retrieves(&name, &value));
            dependencies.push(collect_dependencies(&name, &value));
        } else {
            dependencies.push(DefinitionDependencies {
                name,
                expression_refs: Vec::new(),
                parameter_refs: Vec::new(),
                value_set_refs: Vec::new(),
                code_refs: Vec::new(),
                function_refs: Vec::new(),
            });
        }
    });

    ElmInspection {
        library: library_name(library),
        version: library_version(library),
        usings: using_summaries(library),
        includes: include_summaries(library),
        parameters: parameter_summaries(library),
        value_sets: value_set_summaries(library),
        code_systems: code_system_summaries(library),
        expressions,
        functions,
        retrieves,
        expression_node_counts,
        dependencies,
    }
}

/// Extract data requirements from a compiled ELM library.
pub fn data_requirements(library: &Library) -> DataRequirements {
    let inspection = inspect_elm(library);
    let resources = inspection
        .retrieves
        .iter()
        .filter_map(|r| r.resource.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    DataRequirements {
        library: inspection.library,
        version: inspection.version,
        resources,
        value_sets: inspection.value_sets,
        code_systems: inspection.code_systems,
        parameters: inspection.parameters,
        retrieves: inspection.retrieves,
    }
}

/// Build a first-pass relational plan from a compiled ELM library.
pub fn relational_plan(library: &Library, target: impl Into<String>) -> RelationalPlan {
    let mut expressions = Vec::new();
    for_each_definition(library, |name, _summary, expression| {
        if let Some(expr) = expression {
            expressions.push(RelationalExpressionPlan {
                name,
                root: plan_expression(&expression_to_value(expr)),
            });
        }
    });

    RelationalPlan {
        library: library_name(library),
        target: target.into(),
        expressions,
    }
}

/// Classify ELM node kinds using the first-pass allow-list and fallback policy.
///
/// The target is a report label. A supported report does not establish that
/// generated SQL preserves the library's semantics or that fallback will execute.
pub fn lower_check(library: &Library, target: impl Into<String>) -> LowerCheckReport {
    let target = target.into();
    let inspection = inspect_elm(library);
    let mut supported_nodes = Vec::new();
    let mut unsupported_nodes = Vec::new();
    let mut fallback_nodes = Vec::new();

    for (node_type, count) in inspection.expression_node_counts {
        let item = NodeSupport { node_type, count };
        if is_supported_for_first_pass(&item.node_type) {
            supported_nodes.push(item);
        } else if let Some(reason) = fallback_reason_for_first_pass(&item.node_type) {
            fallback_nodes.push(FallbackSupport {
                node_type: item.node_type,
                count: item.count,
                reason: reason.to_string(),
            });
        } else {
            unsupported_nodes.push(item);
        }
    }

    let supported = unsupported_nodes.is_empty();
    let mut notes = vec![
        "This report covers the first-pass relational lowerer, not full CQL semantics."
            .to_string(),
        "Terminology expansion, complete interval precision, quantities, and complex list semantics may still require fallback evaluation.".to_string(),
    ];
    if !fallback_nodes.is_empty() {
        notes.push(
            "fallbackNodes: these node kinds are evaluated at runtime rather than lowered relationally (supported via fallback)."
                .to_string(),
        );
    }

    LowerCheckReport {
        target,
        supported,
        supported_nodes,
        unsupported_nodes,
        fallback_nodes,
        notes,
    }
}

/// Generate deterministic SQL-on-FHIR ViewDefinitions from CQL retrieve requirements.
pub fn emit_view_definitions(library: &Library, canonical_base: &str) -> ViewGeneration {
    let requirements = data_requirements(library);
    let mut by_resource: BTreeMap<String, Vec<RetrieveRequirement>> = BTreeMap::new();
    for retrieve in requirements.retrieves {
        if let Some(resource) = retrieve.resource.clone() {
            by_resource.entry(resource).or_default().push(retrieve);
        }
    }

    let views = by_resource
        .into_iter()
        .map(|(resource, retrieves)| {
            view_definition_for_resource(&resource, &retrieves, canonical_base)
        })
        .collect();

    ViewGeneration { views }
}

/// Generate SQL text from CQL retrieve requirements and emitted views.
pub fn emit_sql_text(library: &Library, views: &[ViewDefinitionArtifact]) -> String {
    let requirements = terminology_requirements_from_elm(library);
    terminology_sql_or_error(try_emit_sql_text_with_terminology_requirements(
        library,
        views,
        &requirements,
    ))
}

/// Compatibility wrapper for callers that cannot yet handle emission errors.
///
/// On unsupported or unbound terminology it returns an unmistakable invalid-SQL
/// diagnostic statement; callers must not execute it as an empty result query.
#[deprecated(note = "use try_emit_sql_text_with_terminology_requirements and handle errors")]
pub fn emit_sql_text_with_terminology_requirements(
    library: &Library,
    views: &[ViewDefinitionArtifact],
    terminology: &crate::terminology::TerminologyRequirements,
) -> String {
    terminology_sql_or_error(try_emit_sql_text_with_terminology_requirements(
        library,
        views,
        terminology,
    ))
}

fn terminology_sql_or_error(result: Result<String, String>) -> String {
    result.unwrap_or_else(|error| {
        let safe_error = error.replace("*/", "* /").replace(['\n', '\r'], " ");
        format!("RH_TERMINOLOGY_EMISSION_ERROR: {safe_error}\n")
    })
}

/// Generate SQL text and fail when a declared membership cannot be bound.
pub fn try_emit_sql_text_with_terminology_requirements(
    library: &Library,
    views: &[ViewDefinitionArtifact],
    terminology: &crate::terminology::TerminologyRequirements,
) -> Result<String, String> {
    let requirements = data_requirements(library);
    let table_by_resource = views
        .iter()
        .map(|view| (view.resource.clone(), view.name.clone()))
        .collect::<BTreeMap<_, _>>();
    let mut ctes = Vec::new();
    let mut cte_names = BTreeMap::<String, usize>::new();

    for retrieve in requirements.retrieves {
        if retrieve.unsupported_code_filter {
            return Err(format!("retrieve '{}' uses an inline Code or Concept filter that SQL emission does not support", retrieve.definition));
        }
        let Some(resource) = retrieve.resource.as_ref() else {
            continue;
        };
        let Some(table) = table_by_resource.get(resource) else {
            continue;
        };
        let cte_name = unique_sql_name(&sql_name(&retrieve.definition), &mut cte_names);
        let projected = views
            .iter()
            .find(|view| view.resource == *resource)
            .map(|view| {
                view.select
                    .iter()
                    .flat_map(|select| select.column.iter())
                    .filter(|column| !matches!(column.name.as_str(), "system" | "code"))
                    .map(|column| format!("source.{}", quote_identifier(&column.name)))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let projected = if projected.is_empty() {
            vec!["source.id".to_string()]
        } else {
            projected
        };
        let mut sql = format!(
            "SELECT DISTINCT {}\n  FROM {table} AS source",
            projected.join(", ")
        );
        let uses = retrieve.value_set_uses.clone();
        let mut predicates = Vec::new();
        for usage in uses {
            let requirement = requirement_for_usage(library, terminology, &usage)?;
            predicates.push(format!(
                "EXISTS (SELECT 1 FROM rh_valueset_members AS member WHERE member.requirement_id = '{}' AND member.system = source.system AND member.code = source.code)",
                requirement.id.replace('\'', "''")
            ));
        }
        if !predicates.is_empty() {
            sql.push_str(&format!("\n  WHERE ({})", predicates.join(" OR ")));
        }
        ctes.push((cte_name, sql));
    }

    if ctes.is_empty() {
        let first_table = views
            .first()
            .map(|view| view.name.as_str())
            .unwrap_or("generated_view");
        return Ok(format!("SELECT *\nFROM {first_table};\n"));
    }

    let mut out = String::new();
    out.push_str("WITH\n");
    for (idx, (name, sql)) in ctes.iter().enumerate() {
        let suffix = if idx + 1 == ctes.len() { "" } else { "," };
        out.push_str(&format!(
            "  {name} AS (\n    {}\n  ){suffix}\n",
            sql.replace('\n', "\n    ")
        ));
    }
    out.push_str(&format!("SELECT *\nFROM {};\n", ctes[0].0));
    Ok(out)
}

fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

fn requirement_for_usage<'a>(
    library: &Library,
    terminology: &'a crate::terminology::TerminologyRequirements,
    usage: &ValueSetUse,
) -> Result<&'a crate::terminology::TerminologyRequirement, String> {
    let (declaring_library, declaring_version) = match usage.library_name.as_deref() {
        Some(alias) => {
            let include = library
                .includes
                .as_ref()
                .and_then(|items| {
                    items
                        .defs
                        .iter()
                        .find(|include| include.local_identifier.as_deref() == Some(alias))
                })
                .ok_or_else(|| {
                    format!(
                        "retrieve references ValueSet '{}' through unknown library alias '{alias}'",
                        usage.name
                    )
                })?;
            (
                include.path.clone().unwrap_or_default(),
                include.version.clone(),
            )
        }
        None => (
            library_name(library).unwrap_or_default(),
            library_version(library),
        ),
    };
    terminology
        .requirements
        .iter()
        .find(|requirement| {
            requirement.library.name == declaring_library
                && requirement.library.version == declaring_version
                && requirement.name == usage.name
        })
        .ok_or_else(|| {
            format!(
                "retrieve references unresolved ValueSet '{}::{}'",
                declaring_library, usage.name
            )
        })
}

fn terminology_requirements_from_elm(
    library: &Library,
) -> crate::terminology::TerminologyRequirements {
    let mut requirements = crate::terminology::TerminologyRequirements::empty();
    let library_name = library_name(library).unwrap_or_default();
    let library_version = library_version(library);
    let systems = library
        .code_systems
        .as_ref()
        .map(|defs| {
            defs.defs
                .iter()
                .filter_map(|system| {
                    Some((
                        system.name.as_deref()?,
                        crate::terminology::TerminologyCanonical {
                            canonical: system.id.clone()?,
                            version: system.version.clone(),
                        },
                    ))
                })
                .collect::<BTreeMap<_, _>>()
        })
        .unwrap_or_default();
    if let Some(value_sets) = &library.value_sets {
        for definition in &value_sets.defs {
            let (Some(name), Some(canonical)) = (definition.name.clone(), definition.id.clone())
            else {
                continue;
            };
            let code_systems = definition
                .code_system
                .iter()
                .filter_map(|reference| {
                    reference
                        .name
                        .as_deref()
                        .and_then(|name| systems.get(name).cloned())
                })
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            requirements
                .requirements
                .push(crate::terminology::TerminologyRequirement {
                    id: crate::terminology::requirement_id(
                        &library_name,
                        library_version.as_deref(),
                        &name,
                    ),
                    library: crate::terminology::LibraryIdentifierJson {
                        name: library_name.clone(),
                        version: library_version.clone(),
                    },
                    name,
                    canonical,
                    version: definition.version.clone(),
                    code_systems,
                    operations: vec!["membership".to_string()],
                });
        }
    }
    requirements
        .requirements
        .sort_by(|left, right| left.id.cmp(&right.id));
    requirements
}

/// Generate a SQLQuery Library artifact from a CQL library and ViewDefinitions.
pub fn emit_sql_query_library(
    library: &Library,
    views: &[ViewDefinitionArtifact],
    _canonical_base: &str,
) -> SqlQueryGeneration {
    let requirements = terminology_requirements_from_elm(library);
    let requirements_json = match serde_json::to_string(&requirements) {
        Ok(json) => json,
        Err(_) => r#"{"resourceType":"ReasonHealthTerminologyRequirements","schemaVersion":1,"requirements":[]}"#.to_string(),
    };
    emit_sql_query_library_with_terminology_requirements(
        library,
        views,
        _canonical_base,
        &requirements_json,
    )
}

/// Generate a SQLQuery Library artifact with its declared terminology requirements.
pub fn emit_sql_query_library_with_terminology_requirements(
    library: &Library,
    views: &[ViewDefinitionArtifact],
    _canonical_base: &str,
    requirements_json: &str,
) -> SqlQueryGeneration {
    let requirements = match serde_json::from_str::<crate::terminology::TerminologyRequirements>(
        requirements_json,
    ) {
        Ok(requirements) => requirements,
        Err(_) => crate::terminology::TerminologyRequirements::empty(),
    };
    let sql = terminology_sql_or_error(try_emit_sql_text_with_terminology_requirements(
        library,
        views,
        &requirements,
    ));
    let parameter = parameter_summaries(library)
        .into_iter()
        .filter_map(|param| {
            param.name.map(|name| ParameterDefinition {
                name: sql_name(&name),
                r#use: "in".to_string(),
                r#type: fhir_parameter_type(param.type_name.as_deref()),
            })
        })
        .collect();
    let library_name = library_name(library);
    package_sql_query(
        library_name.as_deref().unwrap_or("cql"),
        library_name.as_deref().unwrap_or("Generated CQL"),
        views,
        parameter,
        sql,
        requirements_json,
    )
}

fn package_sql_query(
    query_name: &str,
    query_title: &str,
    views: &[ViewDefinitionArtifact],
    parameter: Vec<ParameterDefinition>,
    sql: String,
    requirements_json: &str,
) -> SqlQueryGeneration {
    let name = sql_name(&format!("{query_name}_sql_query"));
    let related_artifact = views
        .iter()
        .map(|view| RelatedArtifact {
            r#type: "depends-on".to_string(),
            label: view.name.clone(),
            resource: view.url.clone(),
        })
        .collect();
    let library = SqlQueryLibraryArtifact {
        resource_type: "Library".to_string(),
        id: name.clone(),
        name: pascal_identifier(&name),
        title: format!("{query_title} SQL Query"),
        status: "draft".to_string(),
        r#type: CodeableConcept {
            coding: vec![Coding {
                system: "https://sql-on-fhir.org/ig/CodeSystem/LibraryTypesCodes".to_string(),
                code: "sql-query".to_string(),
            }],
        },
        related_artifact,
        parameter,
        content: vec![SqlAttachment {
            content_type: "application/sql".to_string(),
            extension: vec![
                SqlTextExtension {
                    url: "https://sql-on-fhir.org/ig/StructureDefinition/sql-text".to_string(),
                    value_string: sql.clone(),
                },
                SqlTextExtension {
                    url: "https://reason.health/fhir/StructureDefinition/terminology-requirements"
                        .to_string(),
                    value_string: requirements_json.to_owned(),
                },
            ],
            data: STANDARD.encode(sql.as_bytes()),
        }],
    };

    SqlQueryGeneration { sql, library }
}

/// Generate the ReasonHealth measure runtime manifest for emitted artifacts.
pub fn emit_measure_runtime_manifest(
    library: &Library,
    query: impl Into<String>,
    views: Vec<String>,
    results: Vec<MeasureRuntimeResultDefinition>,
) -> MeasureRuntimeManifest {
    let measure = library_name(library).unwrap_or_else(|| "GeneratedMeasure".to_string());
    let parameters = parameter_summaries(library)
        .into_iter()
        .filter_map(|param| {
            param.name.map(|name| MeasureRuntimeParameter {
                name: sql_name(&name),
                r#type: fhir_parameter_type(param.type_name.as_deref()),
                required: false,
            })
        })
        .collect();

    MeasureRuntimeManifest {
        resource_type: "ReasonHealthMeasureRuntime".to_string(),
        id: sql_name(&measure),
        measure,
        query: query.into(),
        views,
        parameters,
        results,
    }
}

/// Render a compact human-readable ELM inspection.
pub fn format_elm_inspection(inspection: &ElmInspection) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Library: {}\n",
        display_optional(inspection.library.as_deref())
    ));
    if let Some(version) = &inspection.version {
        out.push_str(&format!("Version: {version}\n"));
    }
    out.push_str(&format!("Usings: {}\n", inspection.usings.len()));
    out.push_str(&format!("Includes: {}\n", inspection.includes.len()));
    out.push_str(&format!("Parameters: {}\n", inspection.parameters.len()));
    out.push_str(&format!("Value sets: {}\n", inspection.value_sets.len()));
    out.push_str(&format!(
        "Code systems: {}\n",
        inspection.code_systems.len()
    ));
    out.push_str(&format!("Expressions: {}\n", inspection.expressions.len()));
    out.push_str(&format!("Functions: {}\n", inspection.functions.len()));
    out.push_str(&format!("Retrieves: {}\n", inspection.retrieves.len()));

    if !inspection.retrieves.is_empty() {
        out.push_str("\nRetrieves:\n");
        for retrieve in &inspection.retrieves {
            out.push_str(&format!(
                "  - {}: {}\n",
                retrieve.definition,
                display_optional(retrieve.resource.as_deref())
            ));
        }
    }

    if !inspection.expression_node_counts.is_empty() {
        out.push_str("\nELM node counts:\n");
        for (node, count) in &inspection.expression_node_counts {
            out.push_str(&format!("  - {node}: {count}\n"));
        }
    }

    out
}

/// Render a compact human-readable dependency graph.
pub fn format_dependencies(inspection: &ElmInspection) -> String {
    let mut out = String::new();
    for dep in &inspection.dependencies {
        out.push_str(&format!("{}\n", dep.name));
        format_list(&mut out, "expression refs", &dep.expression_refs);
        format_list(&mut out, "parameter refs", &dep.parameter_refs);
        format_list(&mut out, "value set refs", &dep.value_set_refs);
        format_list(&mut out, "code refs", &dep.code_refs);
        format_list(&mut out, "function refs", &dep.function_refs);
    }
    out
}

/// Render data requirements as text.
pub fn format_data_requirements(requirements: &DataRequirements) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "Library: {}\n",
        display_optional(requirements.library.as_deref())
    ));
    format_list(&mut out, "resources", &requirements.resources);
    if !requirements.value_sets.is_empty() {
        out.push_str("value sets:\n");
        for vs in &requirements.value_sets {
            out.push_str(&format!(
                "  - {} ({})\n",
                display_optional(vs.name.as_deref()),
                display_optional(vs.id.as_deref())
            ));
        }
    }
    if !requirements.retrieves.is_empty() {
        out.push_str("retrieves:\n");
        for retrieve in &requirements.retrieves {
            out.push_str(&format!(
                "  - {}: resource={} codeProperty={} dateProperty={}\n",
                retrieve.definition,
                display_optional(retrieve.resource.as_deref()),
                display_optional(retrieve.code_property.as_deref()),
                display_optional(retrieve.date_property.as_deref())
            ));
        }
    }
    out
}

/// Render a relational plan as an indented tree.
pub fn format_relational_plan(plan: &RelationalPlan) -> String {
    let mut out = String::new();
    out.push_str(&format!("Target: {}\n", plan.target));
    for expr in &plan.expressions {
        out.push_str(&format!("\n{}\n", expr.name));
        format_node(&mut out, &expr.root, 1);
    }
    out
}

/// Render a lower-check report as text.
pub fn format_lower_check(report: &LowerCheckReport) -> String {
    let mut out = String::new();
    out.push_str(&format!("Target: {}\n", report.target));
    out.push_str(&format!("Supported: {}\n", report.supported));
    if !report.supported_nodes.is_empty() {
        out.push_str("\nSupported nodes:\n");
        for node in &report.supported_nodes {
            out.push_str(&format!("  - {}: {}\n", node.node_type, node.count));
        }
    }
    if !report.unsupported_nodes.is_empty() {
        out.push_str("\nUnsupported nodes:\n");
        for node in &report.unsupported_nodes {
            out.push_str(&format!("  - {}: {}\n", node.node_type, node.count));
        }
    }
    if !report.fallback_nodes.is_empty() {
        out.push_str("\nFallback nodes (evaluated at runtime):\n");
        for node in &report.fallback_nodes {
            out.push_str(&format!(
                "  - {}: {} - {}\n",
                node.node_type, node.count, node.reason
            ));
        }
    }
    if !report.notes.is_empty() {
        out.push_str("\nNotes:\n");
        for note in &report.notes {
            out.push_str(&format!("  - {note}\n"));
        }
    }
    out
}

#[derive(Debug)]
struct DefinitionMeta {
    context: Option<String>,
    result_type_name: Option<String>,
    is_function: bool,
}

fn for_each_definition(
    library: &Library,
    mut f: impl FnMut(String, DefinitionMeta, &Option<Box<Expression>>),
) {
    if let Some(statements) = &library.statements {
        for statement in &statements.defs {
            match statement {
                StatementDef::Expression(expr) => {
                    let name = expr
                        .name
                        .clone()
                        .unwrap_or_else(|| "<anonymous>".to_string());
                    f(
                        name,
                        DefinitionMeta {
                            context: expr.context.clone(),
                            result_type_name: expr.result_type_name.clone(),
                            is_function: false,
                        },
                        &expr.expression,
                    );
                }
                StatementDef::Function(func) => {
                    let name = func
                        .name
                        .clone()
                        .unwrap_or_else(|| "<anonymous>".to_string());
                    f(
                        name,
                        DefinitionMeta {
                            context: func.context.clone(),
                            result_type_name: func.result_type_name.clone(),
                            is_function: true,
                        },
                        &func.expression,
                    );
                }
            }
        }
    }
}

fn library_name(library: &Library) -> Option<String> {
    library.identifier.as_ref().and_then(|id| id.id.clone())
}

fn library_version(library: &Library) -> Option<String> {
    library
        .identifier
        .as_ref()
        .and_then(|id| id.version.clone())
}

fn using_summaries(library: &Library) -> Vec<UsingSummary> {
    library
        .usings
        .as_ref()
        .map(|defs| {
            defs.defs
                .iter()
                .map(|using| UsingSummary {
                    local_identifier: using.local_identifier.clone(),
                    uri: using.uri.clone(),
                    version: using.version.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn include_summaries(library: &Library) -> Vec<IncludeSummary> {
    library
        .includes
        .as_ref()
        .map(|defs| {
            defs.defs
                .iter()
                .map(|include| IncludeSummary {
                    local_identifier: include.local_identifier.clone(),
                    path: include.path.clone(),
                    version: include.version.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn parameter_summaries(library: &Library) -> Vec<ParameterSummary> {
    library
        .parameters
        .as_ref()
        .map(|defs| {
            defs.defs
                .iter()
                .map(|param| ParameterSummary {
                    name: param.name.clone(),
                    type_name: param.parameter_type_name.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn value_set_summaries(library: &Library) -> Vec<ValueSetSummary> {
    library
        .value_sets
        .as_ref()
        .map(|defs| {
            defs.defs
                .iter()
                .map(|vs| ValueSetSummary {
                    name: vs.name.clone(),
                    id: vs.id.clone(),
                    version: vs.version.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn code_system_summaries(library: &Library) -> Vec<CodeSystemSummary> {
    library
        .code_systems
        .as_ref()
        .map(|defs| {
            defs.defs
                .iter()
                .map(|cs| CodeSystemSummary {
                    name: cs.name.clone(),
                    id: cs.id.clone(),
                    version: cs.version.clone(),
                })
                .collect()
        })
        .unwrap_or_default()
}

fn view_definition_for_resource(
    resource: &str,
    retrieves: &[RetrieveRequirement],
    canonical_base: &str,
) -> ViewDefinitionArtifact {
    let mut base_columns = vec![ViewColumn {
        path: "getResourceKey()".to_string(),
        name: "id".to_string(),
        r#type: Some("string".to_string()),
    }];

    if resource != "Patient" {
        base_columns.push(ViewColumn {
            path: "subject.getReferenceKey(Patient)".to_string(),
            name: "patient_id".to_string(),
            r#type: Some("string".to_string()),
        });
    }

    let date_properties = retrieves
        .iter()
        .filter_map(|retrieve| retrieve.date_property.clone())
        .collect::<BTreeSet<_>>();
    for property in date_properties {
        base_columns.push(ViewColumn {
            path: property.clone(),
            name: sql_name(&property),
            r#type: Some("dateTime".to_string()),
        });
    }

    let mut select = vec![ViewSelect {
        column: base_columns,
        for_each_or_null: None,
    }];

    let code_properties = retrieves
        .iter()
        .filter_map(|retrieve| retrieve.code_property.clone())
        .collect::<BTreeSet<_>>();
    for property in code_properties {
        select.push(ViewSelect {
            column: vec![
                ViewColumn {
                    path: "system".to_string(),
                    name: "system".to_string(),
                    r#type: Some("uri".to_string()),
                },
                ViewColumn {
                    path: "code".to_string(),
                    name: "code".to_string(),
                    r#type: Some("code".to_string()),
                },
            ],
            for_each_or_null: Some(format!("{property}.coding")),
        });
    }

    view_definition(resource, select, canonical_base)
}

fn view_definition(
    resource: &str,
    select: Vec<ViewSelect>,
    canonical_base: &str,
) -> ViewDefinitionArtifact {
    let view_name = sql_name(&format!("{resource}_view"));
    ViewDefinitionArtifact {
        resource_type: "https://sql-on-fhir.org/ig/StructureDefinition/ViewDefinition".to_string(),
        id: pascal_identifier(&view_name),
        url: format!(
            "{}/ViewDefinition/{}",
            canonical_base.trim_end_matches('/'),
            view_name
        ),
        name: view_name,
        status: "draft".to_string(),
        resource: resource.to_string(),
        select,
    }
}

fn sql_name(value: &str) -> String {
    let mut out = String::new();
    let mut previous_underscore = false;
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            previous_underscore = false;
        } else if !previous_underscore && !out.is_empty() {
            out.push('_');
            previous_underscore = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if out.is_empty() || !out.as_bytes()[0].is_ascii_alphabetic() {
        out.insert_str(0, "cql_");
    }
    out
}

fn unique_sql_name(base: &str, counts: &mut BTreeMap<String, usize>) -> String {
    let count = counts.entry(base.to_string()).or_default();
    *count += 1;
    if *count == 1 {
        base.to_string()
    } else {
        format!("{base}_{count}")
    }
}

fn pascal_identifier(value: &str) -> String {
    let mut out = String::new();
    for part in value.split('_').filter(|part| !part.is_empty()) {
        let mut chars = part.chars();
        if let Some(first) = chars.next() {
            out.push(first.to_ascii_uppercase());
            out.extend(chars);
        }
    }
    if out.is_empty() {
        "Generated".to_string()
    } else {
        out
    }
}

fn fhir_parameter_type(type_name: Option<&str>) -> String {
    let Some(type_name) = type_name else {
        return "string".to_string();
    };
    let normalized = normalize_resource_type(type_name);
    match normalized.as_str() {
        "Boolean" => "boolean",
        "Date" => "date",
        "DateTime" => "dateTime",
        "Decimal" => "decimal",
        "Integer" => "integer",
        "Long" => "integer64",
        "String" => "string",
        "Time" => "time",
        _ => "string",
    }
    .to_string()
}

fn expression_to_value(expression: &Expression) -> Value {
    serde_json::to_value(expression).unwrap_or(Value::Null)
}

// ELM node-kind classification tables shared by `collect_node_counts`,
// `is_supported_for_first_pass`, and `plan_expression`. Keeping these in one
// place makes the first-pass lowerer boundary a single source of truth rather
// than three duplicated match arms.

/// ELM type-specifier node kinds. These are type annotations, not runtime
/// operations, so they must never be counted as lowering targets.
const TYPE_SPECIFIER_TYPES: &[&str] = &[
    "NamedTypeSpecifier",
    "ListTypeSpecifier",
    "IntervalTypeSpecifier",
    "TupleTypeSpecifier",
    "ChoiceTypeSpecifier",
    "ParameterTypeSpecifier",
];

/// Sort-clause discriminator node kinds. These are sort metadata on a Query's
/// `sort.by` items, not runtime operators. The enclosing Query remains the
/// lowering target.
const SORT_DISCRIMINATOR_TYPES: &[&str] = &["ByColumn", "ByExpression", "ByDirection"];

/// ELM node kinds that `plan_expression` renders as a generic `Expr` node with
/// a `kind` detail equal to the ELM type. These are the boolean, comparison,
/// terminology, timing, property, literal, reference, arithmetic, control-
/// flow, nullological, list, structured-value, membership, clock, and
/// conversion forms that are already implemented end-to-end by the evaluator.
const EXPR_KINDS: &[&str] = &[
    // Logical
    "And",
    "Or",
    "Not",
    // Comparison
    "Equal",
    "Equivalent",
    "NotEqual",
    "Less",
    "LessOrEqual",
    "Greater",
    "GreaterOrEqual",
    // Terminology membership
    "InValueSet",
    "AnyInValueSet",
    // List set operations
    "Union",
    "Intersect",
    "Except",
    // Aggregates
    "Count",
    "Sum",
    "Min",
    "Max",
    "Avg",
    // Intervals
    "Interval",
    "Start",
    "End",
    "Overlaps",
    "IncludedIn",
    "Includes",
    "Before",
    "After",
    "SameOrBefore",
    "SameOrAfter",
    // List membership
    "In",
    // Property / literal / reference
    "Property",
    "Literal",
    "ValueSetRef",
    "CodeRef",
    "ExpressionRef",
    "ParameterRef",
    "AliasRef",
    // Arithmetic
    "Add",
    // Control flow / nullological
    "If",
    "Case",
    "Coalesce",
    "IsNull",
    // Structured values / lists
    "List",
    "Tuple",
    "Instance",
    "SingletonFrom",
    "First",
    // Clock / type conversions
    "Today",
    "ToDateTime",
    "ToQuantity",
    "ToConcept",
];

/// Return `true` if `node_type` is metadata (type specifier or sort discriminator)
/// and should never be counted as a lowering target.
fn is_lowering_metadata(node_type: &str) -> bool {
    TYPE_SPECIFIER_TYPES.contains(&node_type) || SORT_DISCRIMINATOR_TYPES.contains(&node_type)
}

/// Return `true` if `node_type` is recognized by the first-pass relational
/// lowerer (either as a dedicated relational node or as a generic `Expr`).
fn is_lowering_expr_kind(node_type: &str) -> bool {
    EXPR_KINDS.contains(&node_type)
}

fn collect_node_counts(value: &Value, counts: &mut BTreeMap<String, usize>) {
    match value {
        Value::Object(map) => {
            if let Some(node_type) = map.get("type").and_then(Value::as_str) {
                if !is_lowering_metadata(node_type) {
                    *counts.entry(node_type.to_string()).or_default() += 1;
                }
            }
            for child in map.values() {
                collect_node_counts(child, counts);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_node_counts(item, counts);
            }
        }
        _ => {}
    }
}

fn collect_retrieves(definition: &str, value: &Value) -> Vec<RetrieveRequirement> {
    let mut retrieves = Vec::new();
    walk_objects(value, &mut |object| {
        if object.get("type").and_then(Value::as_str) == Some("Retrieve") {
            let data_type = string_field(object, "dataType");
            let code_expr = object.get("codes");
            retrieves.push(RetrieveRequirement {
                definition: definition.to_string(),
                resource: data_type.as_deref().map(normalize_resource_type),
                data_type,
                template_id: string_field(object, "templateId"),
                code_property: string_field(object, "codeProperty"),
                code_comparator: string_field(object, "codeComparator"),
                date_property: string_field(object, "dateProperty"),
                value_set_refs: code_expr.map(collect_named_refs).unwrap_or_default(),
                value_set_uses: code_expr
                    .map(collect_qualified_valueset_refs)
                    .unwrap_or_default(),
                unsupported_code_filter: code_expr.is_some_and(contains_inline_code_filter),
            });
        }
    });
    retrieves
}

fn collect_dependencies(definition: &str, value: &Value) -> DefinitionDependencies {
    let mut expression_refs = BTreeSet::new();
    let mut parameter_refs = BTreeSet::new();
    let mut value_set_refs = BTreeSet::new();
    let mut code_refs = BTreeSet::new();
    let mut function_refs = BTreeSet::new();

    walk_objects(
        value,
        &mut |object| match object.get("type").and_then(Value::as_str) {
            Some("ExpressionRef") => insert_name(object, &mut expression_refs),
            Some("ParameterRef") => insert_name(object, &mut parameter_refs),
            Some("ValueSetRef") => insert_name(object, &mut value_set_refs),
            Some("CodeRef") => insert_name(object, &mut code_refs),
            Some("FunctionRef") => insert_name(object, &mut function_refs),
            _ => {}
        },
    );

    DefinitionDependencies {
        name: definition.to_string(),
        expression_refs: expression_refs.into_iter().collect(),
        parameter_refs: parameter_refs.into_iter().collect(),
        value_set_refs: value_set_refs.into_iter().collect(),
        code_refs: code_refs.into_iter().collect(),
        function_refs: function_refs.into_iter().collect(),
    }
}

fn collect_named_refs(value: &Value) -> Vec<String> {
    let mut refs = BTreeSet::new();
    walk_objects(value, &mut |object| {
        if object.get("type").and_then(Value::as_str) == Some("ValueSetRef") {
            insert_name(object, &mut refs);
        }
    });
    refs.into_iter().collect()
}

fn contains_inline_code_filter(value: &Value) -> bool {
    let mut has_valueset = false;
    let mut has_inline = false;
    walk_objects(
        value,
        &mut |object| match object.get("type").and_then(Value::as_str) {
            Some("ValueSetRef") => has_valueset = true,
            Some("Code")
            | Some("CodeRef")
            | Some("Concept")
            | Some("ConceptRef")
            | Some("CodeSystemRef") => has_inline = true,
            _ => {}
        },
    );
    has_inline && !has_valueset
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn collect_qualified_valueset_refs(value: &Value) -> Vec<ValueSetUse> {
    let mut refs = BTreeSet::new();
    walk_objects(value, &mut |object| {
        if object.get("type").and_then(Value::as_str) == Some("ValueSetRef") {
            if let Some(name) = object.get("name").and_then(Value::as_str) {
                refs.insert(ValueSetUse {
                    name: name.to_string(),
                    library_name: object
                        .get("libraryName")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                });
            }
        }
    });
    refs.into_iter().collect()
}

fn insert_name(object: &serde_json::Map<String, Value>, names: &mut BTreeSet<String>) {
    if let Some(name) = object.get("name").and_then(Value::as_str) {
        names.insert(name.to_string());
    }
}

fn walk_objects(value: &Value, f: &mut impl FnMut(&serde_json::Map<String, Value>)) {
    match value {
        Value::Object(map) => {
            f(map);
            for child in map.values() {
                walk_objects(child, f);
            }
        }
        Value::Array(items) => {
            for item in items {
                walk_objects(item, f);
            }
        }
        _ => {}
    }
}

fn string_field(object: &serde_json::Map<String, Value>, field: &str) -> Option<String> {
    object.get(field).and_then(|value| match value {
        Value::String(s) => Some(s.clone()),
        Value::Object(map) => map
            .get("name")
            .or_else(|| map.get("id"))
            .and_then(Value::as_str)
            .map(ToString::to_string),
        _ => None,
    })
}

fn normalize_resource_type(data_type: &str) -> String {
    data_type
        .rsplit(['.', '}'])
        .next()
        .unwrap_or(data_type)
        .to_string()
}

/// Extract the target type name from an ELM `As` node, preferring the
/// `asType` qualified name and falling back to the `asTypeSpecifier.name`.
fn as_expression_type(value: &Value) -> String {
    value
        .get("asType")
        .and_then(Value::as_str)
        .map(ToString::to_string)
        .or_else(|| {
            value
                .get("asTypeSpecifier")
                .and_then(|ts| ts.get("name"))
                .and_then(Value::as_str)
                .map(ToString::to_string)
        })
        .unwrap_or_default()
}

fn plan_expression(value: &Value) -> RelNode {
    match value.get("type").and_then(Value::as_str) {
        Some("Retrieve") => {
            let data_type = value
                .as_object()
                .and_then(|object| string_field(object, "dataType"));
            node(
                "Scan",
                [
                    ("dataType", data_type.clone().unwrap_or_default()),
                    (
                        "resource",
                        data_type
                            .as_deref()
                            .map(normalize_resource_type)
                            .unwrap_or_default(),
                    ),
                ],
                Vec::new(),
            )
        }
        Some("Query") => plan_query(value),
        Some("Exists") => node(
            "Exists",
            [],
            value
                .get("operand")
                .map(|operand| vec![plan_expression(operand)])
                .unwrap_or_default(),
        ),
        // Sort metadata is opaque to the first-pass relational lowering. The
        // enclosing Query carries the semantic order and remains the real
        // lowering target.
        Some("ByColumn" | "ByExpression" | "ByDirection") => node(
            "SortMeta",
            [(
                "kind",
                value
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            )],
            Vec::new(),
        ),
        // `As` is a type annotation around its operand. The operand remains the
        // real expression target; the typed name is recorded as plan detail.
        Some("As") => {
            let as_detail = as_expression_type(value);
            let operand = value
                .get("operand")
                .map(|o| vec![plan_expression(o)])
                .unwrap_or_default();
            node("As", [("type", as_detail)], operand)
        }
        Some(kind) if is_lowering_expr_kind(kind) => {
            node("Expr", [("kind", kind.to_string())], Vec::new())
        }
        Some(other) => node("Unsupported", [("elmType", other.to_string())], Vec::new()),
        None => node(
            "Unsupported",
            [("elmType", "Unknown".to_string())],
            Vec::new(),
        ),
    }
}

fn plan_query(value: &Value) -> RelNode {
    let mut current = value
        .get("source")
        .and_then(Value::as_array)
        .and_then(|sources| sources.first())
        .and_then(|source| source.get("expression"))
        .map(plan_expression)
        .unwrap_or_else(|| node("EmptyScan", [], Vec::new()));

    if let Some(relationships) = value.get("relationship").and_then(Value::as_array) {
        for relationship in relationships {
            let relation_kind = relationship
                .get("type")
                .and_then(Value::as_str)
                .unwrap_or("with")
                .to_string();
            let relation_plan = relationship
                .get("expression")
                .map(plan_expression)
                .unwrap_or_else(|| node("EmptyScan", [], Vec::new()));
            current = node(
                if relation_kind.eq_ignore_ascii_case("without") {
                    "AntiJoin"
                } else {
                    "SemiJoin"
                },
                [("relationship", relation_kind)],
                vec![current, relation_plan],
            );
        }
    }

    if let Some(predicate) = value.get("where") {
        current = node("Filter", [], vec![current, plan_expression(predicate)]);
    }

    if let Some(return_expr) = value
        .get("return")
        .and_then(|return_clause| return_clause.get("expression"))
    {
        current = node("Project", [], vec![current, plan_expression(return_expr)]);
    }

    if value.get("sort").is_some() {
        // The sort clause is not an expression node; record it as opaque
        // metadata rather than passing it through plan_expression.
        current = node("Sort", [], vec![current, node("SortMeta", [], Vec::new())]);
    }

    if value.get("aggregate").is_some() {
        current = node("Aggregate", [], vec![current]);
    }

    current
}

fn node(
    op: impl Into<String>,
    details: impl IntoIterator<Item = (&'static str, String)>,
    inputs: Vec<RelNode>,
) -> RelNode {
    RelNode {
        op: op.into(),
        detail: details
            .into_iter()
            .filter(|(_, value)| !value.is_empty())
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
        inputs,
    }
}

fn is_supported_for_first_pass(node_type: &str) -> bool {
    // Dedicated relational nodes.
    matches!(
        node_type,
        "Retrieve" | "Query" | "Exists" | "Null" | "IdentifierRef" | "CodeSystemRef" | "As"
    ) // Sort-clause metadata on a Query; the Query carries the semantic order
      // and these discriminators never become lowering targets.
      || SORT_DISCRIMINATOR_TYPES.contains(&node_type)
      // Generic `Expr` kinds already implemented end-to-end by the evaluator.
      || is_lowering_expr_kind(node_type)
}

/// Return the fallback classification reason for an ELM node kind.
///
/// This policy does not inspect function bodies or establish an execution path.
/// `None` leaves classification to the recognized and unsupported categories.
fn fallback_reason_for_first_pass(node_type: &str) -> Option<&'static str> {
    match node_type {
        "FunctionRef" => Some(
            "user-defined or context-dependent function; relational lowering requires runtime fallback evaluation",
        ),
        _ => None,
    }
}

fn format_list(out: &mut String, label: &str, values: &[String]) {
    out.push_str(&format!("{label}:"));
    if values.is_empty() {
        out.push_str(" none\n");
    } else {
        out.push('\n');
        for value in values {
            out.push_str(&format!("  - {value}\n"));
        }
    }
}

fn format_node(out: &mut String, node: &RelNode, depth: usize) {
    let indent = "  ".repeat(depth);
    if node.detail.is_empty() {
        out.push_str(&format!("{indent}{}\n", node.op));
    } else {
        let details = node
            .detail
            .iter()
            .map(|(key, value)| format!("{key}={value}"))
            .collect::<Vec<_>>()
            .join(" ");
        out.push_str(&format!("{indent}{} {details}\n", node.op));
    }
    for input in &node.inputs {
        format_node(out, input, depth + 1);
    }
}

fn display_optional(value: Option<&str>) -> &str {
    value.unwrap_or("-")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile;

    const CQL: &str = r#"
library Example version '1.0.0'
using FHIR version '4.0.1'
valueset "Diabetes": 'http://example.org/ValueSet/diabetes'
parameter MeasurementPeriod Interval<DateTime>
context Patient
define "Diabetes Conditions":
  [Condition: "Diabetes"]
define "Has Diabetes":
  exists "Diabetes Conditions"
"#;

    fn library() -> Library {
        compile(CQL, None).expect("compile").library
    }

    #[test]
    fn compatibility_sql_emitter_does_not_turn_terminology_failure_into_empty_query() {
        let library = library();
        let views = emit_view_definitions(&library, "http://example.org").views;
        #[allow(deprecated)]
        let sql = emit_sql_text_with_terminology_requirements(
            &library,
            &views,
            &crate::terminology::TerminologyRequirements::empty(),
        );
        assert!(
            sql.starts_with("RH_TERMINOLOGY_EMISSION_ERROR:"),
            "expected hard diagnostic, got: {sql}"
        );
        assert!(!sql.to_ascii_lowercase().contains("select"));
    }

    fn fixture_library() -> Library {
        const FIXTURE: &str =
            include_str!("../conformance/corpus/generated/lowerer/HypertensionManagement.cql");
        compile(FIXTURE, None).expect("compile fixture").library
    }

    /// The HypertensionManagement fixture should lower cleanly: no bare
    /// unsupported nodes remain. The 7 user-defined/context-dependent
    /// `FunctionRef`s are classified as runtime fallback (see the companion
    /// `lower_check_hypertension_fixture_fallback_classification` test).
    #[test]
    fn lower_check_hypertension_fixture_has_no_unsupported_nodes() {
        let report = lower_check(&fixture_library(), "sql-on-fhir");
        let unsupported: BTreeMap<&str, usize> = report
            .unsupported_nodes
            .iter()
            .map(|n| (n.node_type.as_str(), n.count))
            .collect();
        let expected: BTreeMap<&str, usize> = BTreeMap::new();
        assert_eq!(unsupported, expected);
    }

    /// `As` plans as a typed projection of its operand and records the target
    /// type as plan detail.
    #[test]
    fn plan_expression_as_records_type_and_passes_through_operand() {
        let value = serde_json::json!({
            "type": "As",
            "asType": "{http://hl7.org/fhir}dateTime",
            "operand": {"type": "Property", "source": {"type": "Literal"}}
        });
        let plan = plan_expression(&value);
        assert_eq!(plan.op, "As");
        assert_eq!(
            plan.detail.get("type"),
            Some(&"{http://hl7.org/fhir}dateTime".to_string())
        );
        assert_eq!(plan.inputs.len(), 1);
        assert_eq!(plan.inputs[0].op, "Expr");
        assert_eq!(
            plan.inputs[0].detail.get("kind"),
            Some(&"Property".to_string())
        );
    }

    /// Structural/value ELM kinds already implemented by the evaluator are now
    /// recognized by the first-pass lowerer and render as `Expr` with a stable
    /// `kind` discriminator.
    #[test]
    fn plan_expression_recognizes_structural_value_kinds() {
        let kinds = [
            "Add",
            "If",
            "Case",
            "Coalesce",
            "IsNull",
            "List",
            "Tuple",
            "Instance",
            "SingletonFrom",
            "First",
            "In",
        ];
        for kind in kinds {
            let value = serde_json::json!({"type": kind});
            let plan = plan_expression(&value);
            assert_eq!(plan.op, "Expr", "{kind}");
            assert_eq!(plan.detail.get("kind"), Some(&kind.to_string()));
        }
    }

    /// Sort-clause discriminators are opaque metadata, never lowering targets.
    #[test]
    fn plan_expression_sort_metadata_is_opaque() {
        let value = serde_json::json!({"type": "ByColumn", "direction": "desc", "path": "date"});
        let plan = plan_expression(&value);
        assert_eq!(plan.op, "SortMeta");
        assert!(plan.inputs.is_empty());
    }

    /// User-defined and context-dependent FunctionRefs are classified as
    /// runtime fallback rather than bare unsupported nodes, so the report is
    /// `supported` with an explicit `fallbackNodes` section.
    #[test]
    fn lower_check_hypertension_fixture_fallback_classification() {
        const FIXTURE: &str =
            include_str!("../conformance/corpus/generated/lowerer/HypertensionManagement.cql");
        let library = compile(FIXTURE, None).expect("compile fixture").library;
        let report = lower_check(&library, "sql-on-fhir");

        assert!(report.supported);
        assert!(report.unsupported_nodes.is_empty());

        let fallback = report
            .fallback_nodes
            .iter()
            .find(|n| n.node_type == "FunctionRef")
            .expect("FunctionRef fallback classification");
        // 6 user-defined function references (`Observation Date` x2,
        // `Systolic Value` x2, `Diastolic Value` x2) plus 1 context-dependent
        // reference (`AgeInYearsAt` x1) remain as FunctionRef nodes, all
        // classified as runtime fallback.
        assert_eq!(fallback.count, 7);
        assert!(fallback.reason.contains("runtime fallback"));
    }

    #[test]
    fn data_requirements_find_retrieve_resource() {
        let requirements = data_requirements(&library());
        assert!(requirements.resources.contains(&"Condition".to_string()));
        assert_eq!(requirements.value_sets.len(), 1);
    }

    #[test]
    fn lower_check_reports_nodes() {
        let report = lower_check(&library(), "sql-on-fhir");
        assert!(report
            .supported_nodes
            .iter()
            .any(|n| n.node_type == "Retrieve"));
    }

    #[test]
    fn emit_view_definitions_projects_retrieve_resources() {
        let generation = emit_view_definitions(&library(), "https://example.org/sql");
        assert_eq!(generation.views.len(), 1);
        let view = &generation.views[0];
        assert_eq!(view.resource, "Condition");
        assert_eq!(view.name, "condition_view");
        assert!(view
            .select
            .iter()
            .flat_map(|select| select.column.iter())
            .any(|column| column.path == "getResourceKey()"));
        assert!(view
            .select
            .iter()
            .any(|select| select.for_each_or_null.as_deref() == Some("code.coding")));
    }

    #[test]
    fn emit_sql_query_library_links_views() {
        let library = library();
        let views = emit_view_definitions(&library, "https://example.org/sql").views;
        let generation = emit_sql_query_library(&library, &views, "https://example.org/sql");
        assert!(generation.sql.contains("condition_view"));
        assert_eq!(generation.library.resource_type, "Library");
        assert_eq!(
            generation.library.related_artifact[0].label,
            "condition_view"
        );
        assert_eq!(
            generation.library.r#type.coding[0].code,
            "sql-query".to_string()
        );
        assert_eq!(
            generation.library.content[0].content_type,
            "application/sql"
        );
    }

    #[test]
    fn emit_measure_runtime_manifest_references_artifacts() {
        let library = library();
        let manifest = emit_measure_runtime_manifest(
            &library,
            "query-library.json",
            vec!["views/condition_view.json".to_string()],
            vec![MeasureRuntimeResultDefinition {
                name: "initialPopulation".to_string(),
                kind: Some("population".to_string()),
                source: "query".to_string(),
                column: "patient_id".to_string(),
            }],
        );

        assert_eq!(manifest.resource_type, "ReasonHealthMeasureRuntime");
        assert_eq!(manifest.id, "example");
        assert_eq!(manifest.measure, "Example");
        assert_eq!(manifest.query, "query-library.json");
        assert_eq!(manifest.views, vec!["views/condition_view.json"]);
        assert_eq!(manifest.parameters[0].name, "measurementperiod");
        assert_eq!(manifest.results[0].name, "initialPopulation");
        assert_eq!(manifest.results[0].kind.as_deref(), Some("population"));
    }
}
