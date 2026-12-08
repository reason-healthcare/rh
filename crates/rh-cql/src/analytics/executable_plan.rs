use super::{
    library_name, library_version, package_sql_query, quote_identifier, requirement_for_usage,
    view_definition, SqlQueryGeneration, ValueSetUse, ViewColumn, ViewDefinitionArtifact,
    ViewGeneration, ViewSelect,
};
use crate::elm::{Expression, Library, Retrieve, StatementDef, TypeSpecifier, ValueSetRef};
use crate::parser::{ast, CqlParser};
use crate::terminology::{
    requirement_id, LibraryIdentifierJson, TerminologyCanonical, TerminologyRequirement,
    TerminologyRequirements, TERMINOLOGY_REQUIREMENTS_SCHEMA_VERSION,
};
use serde::Serialize;
use std::collections::BTreeSet;

const FHIR_URI: &str = "http://hl7.org/fhir";
const FHIR_R4: &str = "4.0.1";
const CONDITION: &str = "Condition";
const CONDITION_QNAME: &str = "{http://hl7.org/fhir}Condition";
const PATIENT: &str = "Patient";

/// Executable plan for a named CQL Condition retrieve, projected to condition and patient keys.
///
/// Build the plan with [`executable_relational_plan`] and use it to emit both SQL-on-FHIR artifacts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutableRelationalPlan {
    library: LibraryIdentifierJson,
    expression: String,
    model: &'static str,
    model_version: &'static str,
    root: DistinctSelection,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "op", rename = "SelectDistinct")]
struct DistinctSelection {
    columns: [Column; 2],
    input: ValueSetFilter,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "op", rename = "InValueSet", rename_all = "camelCase")]
struct ValueSetFilter {
    value_set_ref: ValueSetUse,
    requirement: TerminologyRequirement,
    input: CodingScan,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "op", rename = "Scan", rename_all = "camelCase")]
struct CodingScan {
    resource: &'static str,
    context: &'static str,
    condition_key: Column,
    patient_key: Column,
    coding: CodingProjection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct CodingProjection {
    for_each_or_null: &'static str,
    system: Column,
    code: Column,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
struct Column {
    name: &'static str,
    path: &'static str,
    r#type: ColumnType,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum ColumnType {
    String,
    Uri,
    Code,
}

impl ColumnType {
    fn fhir_name(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Uri => "uri",
            Self::Code => "code",
        }
    }
}

impl Column {
    fn as_view_column(self) -> ViewColumn {
        ViewColumn {
            path: self.path.to_owned(),
            name: self.name.to_owned(),
            r#type: Some(self.r#type.fhir_name().to_owned()),
        }
    }

    fn sql(self) -> String {
        format!("source.{}", quote_identifier(self.name))
    }
}

impl CodingScan {
    fn condition() -> Self {
        Self {
            resource: CONDITION,
            context: PATIENT,
            condition_key: Column {
                name: "id",
                path: "getResourceKey()",
                r#type: ColumnType::String,
            },
            patient_key: Column {
                name: "patient_id",
                path: "subject.getReferenceKey(Patient)",
                r#type: ColumnType::String,
            },
            coding: CodingProjection {
                for_each_or_null: "code.coding",
                system: Column {
                    name: "system",
                    path: "system",
                    r#type: ColumnType::Uri,
                },
                code: Column {
                    name: "code",
                    path: "code",
                    r#type: ColumnType::Code,
                },
            },
        }
    }

    fn view(&self, canonical_base: &str) -> ViewDefinitionArtifact {
        view_definition(
            self.resource,
            vec![
                ViewSelect {
                    column: vec![
                        self.condition_key.as_view_column(),
                        self.patient_key.as_view_column(),
                    ],
                    for_each_or_null: None,
                },
                ViewSelect {
                    column: vec![
                        self.coding.system.as_view_column(),
                        self.coding.code.as_view_column(),
                    ],
                    for_each_or_null: Some(self.coding.for_each_or_null.to_owned()),
                },
            ],
            canonical_base,
        )
    }
}

/// Check the selected CQL definition before compiling it for executable planning.
///
/// Source entry points should call this first to detect explicit retrieve contexts and code
/// paths whose semantics the native emitter does not retain. The typed plan separately checks
/// the compiled ELM with [`executable_relational_plan`].
pub fn validate_executable_cql(source: &str, expression: &str) -> Result<(), String> {
    let library = CqlParser::new()
        .parse(source)
        .map_err(|error| error.to_string())?;
    if !matches!(library.contexts.as_slice(), [context] if context.name == PATIENT) {
        return Err("executable planning requires a single CQL context Patient".to_owned());
    }
    let mut definitions = library
        .statements
        .iter()
        .filter(|statement| match statement {
            ast::Statement::ExpressionDef(definition) => definition.name == expression,
            ast::Statement::FunctionDef(definition) => definition.name == expression,
        });
    let statement = exact_definition(expression, definitions.next(), definitions.next())?;
    let ast::Statement::ExpressionDef(definition) = statement else {
        return Err(format!("definition '{expression}' is a function"));
    };
    let ast::Expression::Retrieve(retrieve) = &definition.expression else {
        return Err(format!(
            "definition '{expression}' must be a direct Condition Retrieve"
        ));
    };
    if retrieve.context.is_some() || retrieve.date_path.is_some() || retrieve.date_range.is_some() {
        return Err(format!(
            "retrieve '{expression}' has an unsupported explicit context or date filter"
        ));
    }
    if retrieve.code_path.is_some() {
        return Err(format!(
            "retrieve '{expression}' must use the default Condition code path and comparator"
        ));
    }
    Ok(())
}

/// Lower one exact named, patient-scoped FHIR R4 Condition retrieve.
///
/// The ELM body must be a direct `Retrieve` with one versioned `ValueSetRef` on `Condition.code`.
/// For CQL input, also call [`validate_executable_cql`] before compilation.
pub fn executable_relational_plan(
    library: &Library,
    expression: &str,
    terminology: &TerminologyRequirements,
) -> Result<ExecutableRelationalPlan, String> {
    let mut definitions = library
        .statements
        .iter()
        .flat_map(|statements| &statements.defs)
        .filter(|statement| {
            let name = match statement {
                StatementDef::Expression(definition) => &definition.name,
                StatementDef::Function(definition) => &definition.name,
            };
            name.as_deref() == Some(expression)
        });
    let statement = exact_definition(expression, definitions.next(), definitions.next())?;
    let StatementDef::Expression(definition) = statement else {
        return Err(format!("definition '{expression}' is a function"));
    };
    if !matches!(library.usings.as_ref().map(|usings| usings.defs.as_slice()), Some([using])
        if using.local_identifier.as_deref() == Some("FHIR")
            && using.version.as_deref() == Some(FHIR_R4)
            && matches!(using.uri.as_deref(), None | Some(FHIR_URI)))
    {
        return Err("executable planning requires the FHIR 4.0.1 model".to_owned());
    }
    if definition.context.as_deref() != Some(PATIENT)
        || !matches!(library.contexts.as_ref().map(|contexts| contexts.defs.as_slice()), Some([context])
            if context.name.as_deref() == Some(PATIENT))
    {
        return Err(format!(
            "definition '{expression}' must be in context Patient"
        ));
    }
    let name = library_name(library)
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| "executable planning requires a named library".to_owned())?;

    let body = definition
        .expression
        .as_deref()
        .ok_or_else(|| format!("definition '{expression}' has no expression body"))?;
    let Expression::Retrieve(retrieve) = body else {
        return Err(format!(
            "definition '{expression}' must be a direct Condition Retrieve"
        ));
    };
    check_condition_result_type(
        expression,
        definition.result_type_name.as_deref(),
        definition.result_type_specifier.as_ref(),
    )?;
    let value_set_ref = lower_retrieve(expression, retrieve)?;
    let requirement = bind_requirement(library, terminology, &value_set_ref)?.clone();
    let scan = CodingScan::condition();
    Ok(ExecutableRelationalPlan {
        library: LibraryIdentifierJson {
            name,
            version: library_version(library),
        },
        expression: expression.to_owned(),
        model: "FHIR",
        model_version: FHIR_R4,
        root: DistinctSelection {
            columns: [scan.condition_key, scan.patient_key],
            input: ValueSetFilter {
                value_set_ref,
                requirement,
                input: scan,
            },
        },
    })
}

fn exact_definition<'a, T>(
    expression: &str,
    first: Option<&'a T>,
    second: Option<&T>,
) -> Result<&'a T, String> {
    if second.is_some() {
        return Err(format!("definition '{expression}' is ambiguous"));
    }
    first.ok_or_else(|| format!("definition '{expression}' was not found"))
}

fn check_condition_result_type(
    expression: &str,
    name: Option<&str>,
    specifier: Option<&TypeSpecifier>,
) -> Result<(), String> {
    let condition_list = match specifier {
        None => true,
        Some(TypeSpecifier::List(list)) => matches!(
            list.element_type.as_deref(), Some(TypeSpecifier::Named(named))
                if matches!(named.name.as_str(), CONDITION_QNAME | "{FHIR}Condition")
        ),
        Some(_) => false,
    };
    if name.is_some() || !condition_list {
        return Err(format!(
            "definition '{expression}' has incompatible Condition list result type metadata"
        ));
    }
    Ok(())
}

fn lower_retrieve(expression: &str, retrieve: &Retrieve) -> Result<ValueSetUse, String> {
    let Retrieve {
        element,
        data_type,
        template_id,
        context,
        code_property,
        code_comparator,
        codes,
        date_property,
        date_range,
        include,
        code_filter,
        date_filter,
        other_filter,
    } = retrieve;
    if !matches!(
        data_type.as_deref(),
        Some(CONDITION_QNAME | "{FHIR}Condition")
    ) || code_property.as_deref() != Some("code")
        || !matches!(code_comparator.as_deref(), None | Some("in"))
    {
        return Err(format!(
            "retrieve '{expression}' must use FHIR Condition.code with ValueSet membership"
        ));
    }
    if template_id.is_some()
        || context.is_some()
        || date_property.is_some()
        || date_range.is_some()
        || !include.is_empty()
        || !code_filter.is_empty()
        || !date_filter.is_empty()
        || !other_filter.is_empty()
    {
        return Err(format!("retrieve '{expression}' has unsupported template, context, include, or filter metadata"));
    }
    check_condition_result_type(
        expression,
        element.result_type_name.as_deref(),
        element.result_type_specifier.as_ref(),
    )?;
    let Some(Expression::ValueSetRef(ValueSetRef {
        element,
        name,
        library_name,
        preserve,
    })) = codes.as_deref()
    else {
        return Err(format!(
            "retrieve '{expression}' requires one direct ValueSetRef"
        ));
    };
    if *preserve == Some(true)
        || !matches!(
            element.result_type_name.as_deref(),
            None | Some("{urn:hl7-org:elm-types:r1}Any" | "{urn:hl7-org:elm-types:r1}ValueSet")
        )
        || element.result_type_specifier.is_some()
    {
        return Err(format!(
            "retrieve '{expression}' has unsupported ValueSetRef metadata"
        ));
    }
    let name = name
        .as_deref()
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| format!("retrieve '{expression}' has an unnamed ValueSetRef"))?;
    Ok(ValueSetUse {
        name: name.to_owned(),
        library_name: library_name.clone(),
    })
}

fn bind_requirement<'a>(
    library: &Library,
    terminology: &'a TerminologyRequirements,
    usage: &ValueSetUse,
) -> Result<&'a TerminologyRequirement, String> {
    if terminology.resource_type != "ReasonHealthTerminologyRequirements"
        || terminology.schema_version != TERMINOLOGY_REQUIREMENTS_SCHEMA_VERSION
    {
        return Err("unsupported terminology requirements resource or schema version".to_owned());
    }
    if let Some(alias) = usage.library_name.as_deref() {
        let mut includes = library
            .includes
            .iter()
            .flat_map(|includes| &includes.defs)
            .filter(|include| include.local_identifier.as_deref() == Some(alias));
        if alias.trim().is_empty() {
            return Err("retrieve has an empty ValueSet library alias".to_owned());
        }
        if matches!((includes.next(), includes.next()), (Some(_), Some(_))) {
            return Err(format!(
                "ValueSet '{}' has ambiguous library alias '{alias}'",
                usage.name
            ));
        }
    }

    let requirement = requirement_for_usage(library, terminology, usage)?;
    let id = requirement_id(
        &requirement.library.name,
        requirement.library.version.as_deref(),
        &requirement.name,
    );
    if terminology
        .requirements
        .iter()
        .filter(|entry| {
            entry.id == id
                || (entry.library == requirement.library && entry.name == requirement.name)
        })
        .count()
        != 1
    {
        return Err(format!("ambiguous ValueSet requirement '{id}'"));
    }
    if requirement
        .version
        .as_deref()
        .is_none_or(|version| version.trim().is_empty())
    {
        return Err(format!(
            "ValueSet requirement '{id}' must declare a non-blank version"
        ));
    }
    if requirement.id != id
        || requirement.library.name.trim().is_empty()
        || requirement.canonical.trim().is_empty()
        || !requirement.operations.iter().any(|op| op == "membership")
        || requirement
            .operations
            .iter()
            .any(|op| !matches!(op.as_str(), "membership" | "expand" | "string-membership"))
    {
        return Err(format!("invalid ValueSet membership requirement '{id}'"));
    }
    if usage.library_name.is_none() {
        check_local_declaration(library, requirement)?;
    }
    Ok(requirement)
}

fn check_local_declaration(
    library: &Library,
    requirement: &TerminologyRequirement,
) -> Result<(), String> {
    let mut declarations = library
        .value_sets
        .iter()
        .flat_map(|sets| &sets.defs)
        .filter(|definition| definition.name.as_deref() == Some(requirement.name.as_str()));
    let declaration = declarations.next().ok_or_else(|| {
        format!(
            "unresolved local ValueSet declaration for '{}'",
            requirement.id
        )
    })?;
    if declarations.next().is_some() {
        return Err(format!(
            "ambiguous local ValueSet declaration for '{}'",
            requirement.id
        ));
    }
    if declaration.id.as_deref() != Some(requirement.canonical.as_str())
        || declaration.version != requirement.version
    {
        return Err(format!(
            "ValueSet requirement '{}' does not match its ELM canonical or version",
            requirement.id
        ));
    }

    let mut declared_systems = BTreeSet::new();
    for reference in &declaration.code_system {
        let name = reference
            .name
            .as_deref()
            .filter(|name| !name.trim().is_empty());
        if reference.library_name.is_some() || name.is_none() {
            return Err(format!(
                "ValueSet '{}' declares an unsupported CodeSystem reference",
                requirement.id
            ));
        }
        let mut systems = library
            .code_systems
            .iter()
            .flat_map(|systems| &systems.defs)
            .filter(|system| system.name.as_deref() == name);
        let (Some(system), None) = (systems.next(), systems.next()) else {
            return Err(format!(
                "ValueSet '{}' declares an unresolved or ambiguous CodeSystem",
                requirement.id
            ));
        };
        let canonical = system
            .id
            .as_ref()
            .filter(|id| !id.trim().is_empty())
            .ok_or_else(|| {
                format!(
                    "ValueSet '{}' declares a CodeSystem without a canonical",
                    requirement.id
                )
            })?;
        declared_systems.insert(TerminologyCanonical {
            canonical: canonical.clone(),
            version: system.version.clone(),
        });
    }
    let required_systems = requirement
        .code_systems
        .iter()
        .cloned()
        .collect::<BTreeSet<_>>();
    if declared_systems != required_systems
        || required_systems.len() != requirement.code_systems.len()
    {
        return Err(format!(
            "ValueSet requirement '{}' does not match its ELM CodeSystem constraints",
            requirement.id
        ));
    }
    Ok(())
}

impl ExecutableRelationalPlan {
    /// Render the selected definition, operators, output types, and membership binding for display.
    pub fn pretty(&self) -> String {
        let filter = &self.root.input;
        let scan = &filter.input;
        let columns = self
            .root
            .columns
            .iter()
            .map(|column| format!("{} ({})", column.name, column.r#type.fhir_name()))
            .collect::<Vec<_>>()
            .join(", ");
        format!(
            "{} / {}\nSelectDistinct {columns}\n  InValueSet {}\n    Scan {} {} {} in context {} at {} grain\n",
            self.library.name, self.expression, filter.requirement.id,
            self.model, self.model_version, scan.resource, scan.context, scan.coding.for_each_or_null,
        )
    }

    /// Emit the Condition ViewDefinition required by this plan's scan.
    pub fn emit_views(&self, canonical_base: &str) -> ViewGeneration {
        ViewGeneration {
            views: vec![self.root.input.input.view(canonical_base)],
        }
    }

    /// Emit SQL and its SQLQuery Library from the same plan and a compatible view.
    pub fn emit_sql(
        &self,
        views: &[ViewDefinitionArtifact],
        canonical_base: &str,
    ) -> Result<SqlQueryGeneration, String> {
        let filter = &self.root.input;
        let scan = &filter.input;
        let [view] = views else {
            return Err("executable SQL requires exactly one Condition ViewDefinition".to_owned());
        };
        let expected = scan.view(canonical_base);
        if view.resource_type != expected.resource_type
            || view.resource != expected.resource
            || view.name != expected.name
            || view.id != expected.id
        {
            return Err(format!(
                "executable SQL requires the {} Condition ViewDefinition",
                expected.name
            ));
        }
        if view.url != expected.url {
            return Err(format!(
                "ViewDefinition '{}' must have canonical URL '{}' (received '{}')",
                view.name, expected.url, view.url
            ));
        }
        if view.select != expected.select {
            return Err(format!("ViewDefinition '{}' must project Condition and Patient keys and pair system/code at code.coding grain", view.name));
        }

        let table = quote_identifier(&view.name);
        let distinct = self.root.columns.map(Column::sql).join(", ");
        let patient_key = scan.patient_key.sql();
        let system = scan.coding.system.sql();
        let code = scan.coding.code.sql();
        let id = filter.requirement.id.replace('\'', "''");
        let sql = format!(
            "SELECT DISTINCT {distinct}\nFROM {table} AS source\nWHERE {patient_key} IS NOT NULL\n  AND EXISTS (\n    SELECT 1 FROM rh_valueset_members AS member\n    WHERE member.requirement_id = '{id}'\n      AND member.system = {system}\n      AND member.code = {code}\n  );\n"
        );
        let mut requirements = TerminologyRequirements::empty();
        requirements.requirements.push(filter.requirement.clone());
        let requirements_json =
            serde_json::to_string(&requirements).map_err(|error| error.to_string())?;
        let name = format!("{}_{}", self.library.name, self.expression);
        let title = format!("{} {}", self.library.name, self.expression);
        Ok(package_sql_query(
            &name,
            &title,
            views,
            Vec::new(),
            sql,
            &requirements_json,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::compile;
    use crate::library::MemoryLibrarySourceProvider;
    use crate::terminology::extract_terminology_requirements;
    use base64::{engine::general_purpose::STANDARD, Engine};

    const BASE: &str = "https://example.org/sql";
    const EXPRESSION: &str = "Chosen Conditions";
    const SOURCE: &str = r#"
library Pilot version '1.2.3'
using FHIR version '4.0.1'
valueset "Another Set": 'https://example.org/ValueSet/other'
valueset "Chosen Set": 'https://example.org/ValueSet/chosen' version '2'
context Patient
define "Other Conditions": [Condition: "Another Set"]
define "Chosen Conditions": [Condition: "Chosen Set"]
define "Has a Condition": exists "Chosen Conditions"
"#;

    fn fixture() -> (Library, TerminologyRequirements) {
        (
            compile(SOURCE, None).expect("compile").library,
            extract_terminology_requirements(SOURCE, &MemoryLibrarySourceProvider::new())
                .expect("terminology requirements"),
        )
    }

    fn chosen_retrieve(library: &mut Library) -> &mut Retrieve {
        let StatementDef::Expression(definition) =
            &mut library.statements.as_mut().unwrap().defs[1]
        else {
            panic!("expected expression definition");
        };
        let Expression::Retrieve(retrieve) = definition.expression.as_deref_mut().unwrap() else {
            panic!("expected retrieve");
        };
        retrieve
    }

    #[test]
    fn plan_selects_the_exact_named_definition_and_packages_one_binding() {
        let (library, requirements) = fixture();
        validate_executable_cql(SOURCE, EXPRESSION).unwrap();
        let plan = executable_relational_plan(&library, EXPRESSION, &requirements).unwrap();
        let json = serde_json::to_value(&plan).unwrap();
        assert_eq!(json["expression"], EXPRESSION);
        assert_eq!(json["root"]["op"], "SelectDistinct");
        assert_eq!(json["root"]["columns"][1]["name"], "patient_id");
        assert_eq!(json["root"]["columns"][1]["type"], "string");
        assert_eq!(json["root"]["input"]["op"], "InValueSet");
        assert_eq!(json["root"]["input"]["input"]["op"], "Scan");
        assert_eq!(
            json["root"]["input"]["input"]["coding"]["forEachOrNull"],
            "code.coding"
        );
        assert!(plan.pretty().contains("Pilot|1.2.3|Chosen%20Set"));

        let view_generation = plan.emit_views(BASE);
        let views = &view_generation.views;
        assert_eq!(
            views,
            &super::super::emit_view_definitions(&library, BASE).views
        );
        let query = plan.emit_sql(views, BASE).unwrap();
        assert!(query
            .sql
            .contains("SELECT DISTINCT source.\"id\", source.\"patient_id\""));
        assert!(query.sql.contains("source.\"patient_id\" IS NOT NULL"));
        assert!(query
            .sql
            .contains("member.requirement_id = 'Pilot|1.2.3|Chosen%20Set'"));
        assert!(query.sql.contains("member.system = source.\"system\""));
        assert!(query.sql.contains("member.code = source.\"code\""));
        assert!(!query.sql.contains("$requirement_id"));
        assert!(query.library.parameter.is_empty());
        assert_eq!(query.library.related_artifact[0].resource, views[0].url);
        let attachment = &query.library.content[0];
        assert_eq!(attachment.extension[0].value_string, query.sql);
        assert_eq!(
            STANDARD.decode(&attachment.data).unwrap(),
            query.sql.as_bytes()
        );
        let bound: TerminologyRequirements =
            serde_json::from_str(&attachment.extension[1].value_string).unwrap();
        assert_eq!(bound.requirements.len(), 1);
        assert_eq!(bound.requirements[0].id, "Pilot|1.2.3|Chosen%20Set");
        assert_eq!(bound.requirements[0].version.as_deref(), Some("2"));
    }

    #[test]
    fn plan_rejects_missing_ambiguous_or_non_retrieve_definitions() {
        let (mut library, requirements) = fixture();
        assert!(
            executable_relational_plan(&library, "chosen conditions", &requirements)
                .unwrap_err()
                .contains("was not found")
        );
        assert!(
            executable_relational_plan(&library, "Has a Condition", &requirements)
                .unwrap_err()
                .contains("direct Condition Retrieve")
        );
        let statements = &mut library.statements.as_mut().unwrap().defs;
        statements.push(statements[1].clone());
        assert!(
            executable_relational_plan(&library, EXPRESSION, &requirements)
                .unwrap_err()
                .contains("ambiguous")
        );
    }

    #[test]
    fn source_guard_rejects_semantics_the_emitter_drops() {
        let source = SOURCE.replace(
            "[Condition: \"Chosen Set\"]",
            "[OtherPatient -> Condition: \"Chosen Set\"]",
        );
        assert!(validate_executable_cql(&source, EXPRESSION).is_err());
        let source = SOURCE.replace(
            "[Condition: \"Chosen Set\"]",
            "[Condition: code ~ \"Chosen Set\"]",
        );
        assert!(validate_executable_cql(&source, EXPRESSION)
            .unwrap_err()
            .contains("default Condition code path"));
        let source = SOURCE.replace("context Patient", "context Unfiltered\ncontext Patient");
        assert!(validate_executable_cql(&source, EXPRESSION)
            .unwrap_err()
            .contains("single CQL context Patient"));
        let source = SOURCE.replace("context Patient\n", "").replace(
            "define \"Has a Condition\"",
            "context Patient\ndefine \"Has a Condition\"",
        );
        assert!(validate_executable_cql(&source, EXPRESSION).is_err());
    }

    #[test]
    fn plan_rejects_unsupported_elm_scope_comparator_and_additional_filters() {
        let (library, requirements) = fixture();
        let mut invalid = library.clone();
        invalid.usings.as_mut().unwrap().defs[0].version = Some("5.0.0".to_owned());
        assert!(
            executable_relational_plan(&invalid, EXPRESSION, &requirements)
                .unwrap_err()
                .contains("FHIR 4.0.1")
        );

        let mut invalid = library.clone();
        invalid.contexts.as_mut().unwrap().defs[0].name = Some("Unfiltered".to_owned());
        assert!(
            executable_relational_plan(&invalid, EXPRESSION, &requirements)
                .unwrap_err()
                .contains("context Patient")
        );

        let mut invalid = library.clone();
        chosen_retrieve(&mut invalid).code_comparator = Some("~".to_owned());
        assert!(
            executable_relational_plan(&invalid, EXPRESSION, &requirements)
                .unwrap_err()
                .contains("Condition.code")
        );

        let mut invalid = library.clone();
        chosen_retrieve(&mut invalid)
            .other_filter
            .push(crate::elm::OtherFilterElement::default());
        assert!(
            executable_relational_plan(&invalid, EXPRESSION, &requirements)
                .unwrap_err()
                .contains("filter metadata")
        );

        let mut invalid = library;
        chosen_retrieve(&mut invalid).codes = Some(Box::new(Expression::default()));
        assert!(
            executable_relational_plan(&invalid, EXPRESSION, &requirements)
                .unwrap_err()
                .contains("direct ValueSetRef")
        );
    }

    #[test]
    fn plan_rejects_unknown_unresolved_and_mismatched_terminology() {
        let (library, requirements) = fixture();
        assert!(executable_relational_plan(
            &library,
            EXPRESSION,
            &TerminologyRequirements::empty()
        )
        .unwrap_err()
        .contains("unresolved ValueSet"));

        let mut wrong = requirements.clone();
        wrong.requirements[1].canonical = "https://example.org/ValueSet/wrong".to_owned();
        assert!(executable_relational_plan(&library, EXPRESSION, &wrong)
            .unwrap_err()
            .contains("ELM canonical or version"));

        let mut wrong = requirements.clone();
        wrong.requirements.push(wrong.requirements[1].clone());
        assert!(executable_relational_plan(&library, EXPRESSION, &wrong)
            .unwrap_err()
            .contains("ambiguous ValueSet"));

        let mut wrong = requirements;
        wrong.requirements[1].id = "arbitrary binding".to_owned();
        assert!(executable_relational_plan(&library, EXPRESSION, &wrong)
            .unwrap_err()
            .contains("invalid ValueSet membership requirement"));

        let mut wrong = library;
        let Some(Expression::ValueSetRef(reference)) =
            chosen_retrieve(&mut wrong).codes.as_deref_mut()
        else {
            panic!("expected ValueSetRef");
        };
        reference.library_name = Some("unknown".to_owned());
        assert!(
            executable_relational_plan(&wrong, EXPRESSION, &TerminologyRequirements::empty())
                .unwrap_err()
                .contains("unknown library alias")
        );
    }

    #[test]
    fn plan_resolves_a_qualified_valueset_against_its_declaring_library() {
        let (mut library, mut requirements) = fixture();
        let Some(Expression::ValueSetRef(reference)) =
            chosen_retrieve(&mut library).codes.as_deref_mut()
        else {
            panic!("expected ValueSetRef");
        };
        reference.library_name = Some("Shared".to_owned());
        library.includes = Some(crate::elm::IncludeDefs {
            defs: vec![crate::elm::IncludeDef {
                local_identifier: Some("Shared".to_owned()),
                path: Some("SharedTerminology".to_owned()),
                version: Some("3".to_owned()),
            }],
        });
        let mut shared = requirements.requirements[1].clone();
        shared.library.name = "SharedTerminology".to_owned();
        shared.library.version = Some("3".to_owned());
        shared.id = "SharedTerminology|3|Chosen%20Set".to_owned();
        requirements.requirements.push(shared);
        let plan = executable_relational_plan(&library, EXPRESSION, &requirements).unwrap();
        assert_eq!(
            plan.root.input.requirement.id,
            "SharedTerminology|3|Chosen%20Set"
        );
        let includes = &mut library.includes.as_mut().unwrap().defs;
        includes.push(includes[0].clone());
        assert!(
            executable_relational_plan(&library, EXPRESSION, &requirements)
                .unwrap_err()
                .contains("ambiguous library alias")
        );
    }

    #[test]
    fn plan_requires_a_non_blank_valueset_version() {
        for version in ["", " version ' '"] {
            let source = SOURCE.replace(" version '2'", version);
            let library = compile(&source, None).expect("compile").library;
            let requirements =
                extract_terminology_requirements(&source, &MemoryLibrarySourceProvider::new())
                    .expect("terminology requirements");
            assert!(
                executable_relational_plan(&library, EXPRESSION, &requirements)
                    .unwrap_err()
                    .contains("must declare a non-blank version")
            );
        }
    }

    #[test]
    fn plan_rejects_absent_duplicate_and_incompatible_views() {
        let (library, requirements) = fixture();
        let plan = executable_relational_plan(&library, EXPRESSION, &requirements).unwrap();
        assert!(plan
            .emit_sql(&[], BASE)
            .unwrap_err()
            .contains("exactly one"));

        let generated = plan.emit_views(BASE).views.remove(0);
        let mut invalid = generated.clone();
        invalid.resource = "Observation".to_owned();
        assert!(plan
            .emit_sql(&[invalid], BASE)
            .unwrap_err()
            .contains("Condition ViewDefinition"));
        assert!(plan
            .emit_sql(&[generated.clone(), generated.clone()], BASE)
            .unwrap_err()
            .contains("exactly one"));

        let different_base = plan.emit_views("https://example.org/other");
        let error = plan.emit_sql(&different_base.views, BASE).unwrap_err();
        assert!(error.contains("must have canonical URL"));
        assert!(error.contains(&generated.url));

        let mut invalid = generated.clone();
        invalid.select[0].column[1].path = "subject.reference".to_owned();
        assert!(plan
            .emit_sql(&[invalid], BASE)
            .unwrap_err()
            .contains("Patient keys"));

        let mut invalid = generated;
        invalid.select[1].for_each_or_null = Some("category.coding".to_owned());
        assert!(plan
            .emit_sql(&[invalid], BASE)
            .unwrap_err()
            .contains("code.coding grain"));
    }
}
