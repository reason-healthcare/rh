//! VCL to FHIR ValueSet translator
//!
//! This module provides functionality to translate VCL expressions into FHIR ValueSet.compose structures.

use crate::{
    ast::{self, *},
    error::{VclError, VclResult},
    fhir::{self, *},
};

/// Translator for converting VCL expressions to FHIR ValueSet compose structures
#[derive(Debug, Clone)]
pub struct VclTranslator {
    /// Default system URI to use when none is specified
    pub default_system: Option<String>,

    /// Default version to use when none is specified and default system is used
    pub default_version: Option<String>,

    /// Legacy mode: render conjunction terms as separate includes (union), not an intersection.
    pub separate_conjunction_includes: bool,
}

impl VclTranslator {
    /// Create a new translator with default settings
    pub fn new() -> Self {
        Self {
            default_system: None,
            default_version: None,
            separate_conjunction_includes: false, // Default to combining conjunctions
        }
    }

    /// Create a new translator with a default code system
    pub fn with_default_system(system: String) -> Self {
        // Parse system|version if present
        let (system, version) = if let Some(pipe_pos) = system.find('|') {
            let (sys, ver) = system.split_at(pipe_pos);
            (sys.to_string(), Some(ver[1..].to_string())) // Skip the '|' character
        } else {
            (system, None)
        };

        Self {
            default_system: Some(system),
            default_version: version,
            separate_conjunction_includes: false, // Default to combining conjunctions
        }
    }

    /// Create a new translator with a default code system and version
    pub fn with_default_system_and_version(system: String, version: Option<String>) -> Self {
        Self {
            default_system: Some(system),
            default_version: version,
            separate_conjunction_includes: false, // Default to combining conjunctions
        }
    }

    /// Set whether to create separate includes for conjunctions
    pub fn set_separate_conjunction_includes(mut self, separate: bool) -> Self {
        self.separate_conjunction_includes = separate;
        self
    }

    /// Translate a VCL expression into a FHIR ValueSet compose structure.
    pub fn translate(&self, vcl_expr: &VclExpression) -> VclResult<ValueSetCompose> {
        self.translate_root(&vcl_expr.expr, self.default_scope())
    }

    fn default_scope(&self) -> (Option<&str>, Option<&str>) {
        (
            self.default_system.as_deref(),
            self.default_version.as_deref(),
        )
    }

    fn translate_root(&self, expr: &Expression, scope: Scope<'_>) -> VclResult<ValueSetCompose> {
        match &expr.operation {
            Some(Operation::Exclusion(excluded)) => Ok(ValueSetCompose {
                include: self.translate_part(&expr.sub_expr, scope)?,
                exclude: self.translate_part(excluded, scope)?,
                ..ValueSetCompose::new()
            }),
            None => {
                if let SubExpressionContent::Nested(inner) = &expr.sub_expr.content {
                    return self.translate_root(inner, part_scope(&expr.sub_expr, scope));
                }
                Ok(ValueSetCompose {
                    include: self.translate_part(&expr.sub_expr, scope)?,
                    ..ValueSetCompose::new()
                })
            }
            _ => Ok(ValueSetCompose {
                include: self.translate_union_or_intersection(expr, scope)?,
                ..ValueSetCompose::new()
            }),
        }
    }

    fn translate_union_or_intersection(
        &self,
        expr: &Expression,
        scope: Scope<'_>,
    ) -> VclResult<Vec<ValueSetInclude>> {
        let mut includes = self.translate_part(&expr.sub_expr, scope)?;
        match &expr.operation {
            Some(Operation::Disjunction(parts)) => {
                for part in parts {
                    for include in self.translate_part(part, scope)? {
                        union_include(&mut includes, include);
                    }
                }
            }
            Some(Operation::Conjunction(parts)) => {
                // Reference-suite convention: an unqualified, *simple* term in an
                // intersection can use the first term's system when there is no enclosing scope.
                // Never leak that scope across a union or into a sibling group.
                let scope_for = |part: &SubExpression| {
                    if scope.0.is_none() && matches!(part.content, SubExpressionContent::Simple(_))
                    {
                        part_scope(&expr.sub_expr, scope)
                    } else {
                        scope
                    }
                };

                if self.separate_conjunction_includes {
                    // Explicit compatibility option for clients using the historical
                    // union-by-includes behavior. The default is an intersection.
                    for part in parts {
                        includes.extend(self.translate_part(part, scope_for(part))?);
                    }
                } else {
                    let mut result = if includes.len() == 1 {
                        includes.remove(0)
                    } else {
                        implicit_part(&expr.sub_expr, scope)?
                    };
                    for part in parts {
                        let part_scope = scope_for(part);
                        let mut operands = self.translate_part(part, part_scope)?;
                        if operands.len() == 1 && intersect_include(&mut result, &operands[0])? {
                            continue;
                        }
                        // A single component cannot express this operand directly.
                        // Reference only that operand; no URL points back to the
                        // whole intersection that produced it.
                        let fallback = if operands.len() == 1
                            && operands[0].system.is_none()
                            && operands[0].value_set.len() == 1
                        {
                            operands.remove(0)
                        } else {
                            implicit_part(part, part_scope)?
                        };
                        for reference in fallback.value_set {
                            push_unique(&mut result.value_set, reference);
                        }
                    }
                    includes = vec![result];
                }
            }
            _ => unreachable!("only conjunction and disjunction have multiple operands"),
        }
        Ok(includes)
    }

    fn translate_part(
        &self,
        part: &SubExpression,
        inherited: Scope<'_>,
    ) -> VclResult<Vec<ValueSetInclude>> {
        let scope = part_scope(part, inherited);
        match &part.content {
            SubExpressionContent::Nested(inner) => {
                let mut compose = self.translate_root(inner, scope)?;
                if compose.exclude.is_empty() {
                    Ok(std::mem::take(&mut compose.include))
                } else {
                    Ok(vec![implicit_part(part, inherited)?])
                }
            }
            SubExpressionContent::Simple(simple) => Ok(vec![translate_simple(simple, scope)?]),
        }
    }
}

type Scope<'a> = (Option<&'a str>, Option<&'a str>);

fn part_scope<'a>(part: &'a SubExpression, scope: Scope<'a>) -> Scope<'a> {
    part.system_uri.as_ref().map_or(scope, |system| {
        (Some(system.uri.as_str()), system.version.as_deref())
    })
}

fn translate_simple(simple: &SimpleExpression, scope: Scope<'_>) -> VclResult<ValueSetInclude> {
    if let SimpleExpression::IncludeValueSet(reference) = simple {
        let canonical = match reference {
            IncludeValueSet::Uri(uri) => uri.clone(),
            IncludeValueSet::SystemUri(system) => canonical(&system.uri, system.version.as_deref()),
        };
        let mut include = ValueSetInclude::new_valueset(canonical);
        include.system = scope.0.map(str::to_owned);
        include.version = scope.1.map(str::to_owned);
        return Ok(include);
    }

    let (system, version) = scope;
    let system = system
        .ok_or_else(|| translation_error("Code, filter, or wildcard requires a system URI"))?;
    let mut include =
        ValueSetInclude::new_system_with_version(system.to_owned(), version.map(str::to_owned));
    match simple {
        SimpleExpression::Wildcard => {}
        SimpleExpression::Code(code) => include.add_concept(code.value().to_owned(), None),
        SimpleExpression::Filter(filter) => add_filter(&mut include, filter, system, version)?,
        SimpleExpression::FilterList(filters) => {
            for filter in filters {
                add_filter(&mut include, filter, system, version)?;
            }
        }
        SimpleExpression::IncludeValueSet(_) => unreachable!("handled above"),
    }
    Ok(include)
}

fn add_filter(
    include: &mut ValueSetInclude,
    filter: &Filter,
    system: &str,
    version: Option<&str>,
) -> VclResult<()> {
    let Filter::PropertyFilter {
        property,
        operator,
        value,
    } = filter
    else {
        return Err(translation_error(
            "Of operations represent value sets and require the R6 operator extension, which this compose profile does not emit",
        ));
    };
    let mapped = match operator {
        ast::FilterOperator::Equals => fhir::FilterOperator::Equal,
        ast::FilterOperator::IsA => fhir::FilterOperator::IsA,
        ast::FilterOperator::IsNotA => fhir::FilterOperator::IsNotA,
        ast::FilterOperator::DescendantOf => fhir::FilterOperator::DescendentOf,
        ast::FilterOperator::Regex => fhir::FilterOperator::Regex,
        ast::FilterOperator::In => fhir::FilterOperator::In,
        ast::FilterOperator::NotIn => fhir::FilterOperator::NotIn,
        ast::FilterOperator::Generalizes => fhir::FilterOperator::Generalizes,
        ast::FilterOperator::ChildOf => fhir::FilterOperator::ChildOf,
        ast::FilterOperator::DescendantLeaf => fhir::FilterOperator::DescendentLeaf,
        ast::FilterOperator::Exists => fhir::FilterOperator::Exists,
    };
    let value = match value {
        FilterValue::Code(code) => code.value().to_owned(),
        FilterValue::String(value) | FilterValue::Uri(value) => value.clone(),
        FilterValue::CodeList(codes) => {
            if codes.iter().any(|code| code.value().contains(',')) {
                return Err(translation_error(
                    "Comma inside a list member cannot be represented in a FHIR filter value",
                ));
            }
            codes.iter().map(Code::value).collect::<Vec<_>>().join(",")
        }
        FilterValue::FilterList(filters) => {
            let expression = format!(
                "({})({})",
                canonical(system, version),
                render_filters(filters)?
            );
            checked_implicit_url(&expression)?
        }
    };
    include.add_filter(property.value().to_owned(), mapped, value);
    Ok(())
}

fn union_include(includes: &mut Vec<ValueSetInclude>, operand: ValueSetInclude) {
    let concepts_only = |include: &ValueSetInclude| {
        !include.concept.is_empty() && include.filter.is_empty() && include.value_set.is_empty()
    };
    if concepts_only(&operand) {
        if let Some(target) = includes.iter_mut().find(|target| {
            concepts_only(target)
                && target.system == operand.system
                && target.version == operand.version
        }) {
            for concept in operand.concept {
                push_unique(&mut target.concept, concept);
            }
            return;
        }
    }
    push_unique(includes, operand);
}

/// Intersect directly when the compose component can preserve the operand's meaning.
/// An incompatible operand is represented independently by the caller.
fn intersect_include(target: &mut ValueSetInclude, operand: &ValueSetInclude) -> VclResult<bool> {
    if target.system.is_some()
        && operand.system.is_some()
        && (target.system != operand.system || target.version != operand.version)
    {
        return Ok(false);
    }
    let concepts = match (target.concept.is_empty(), operand.concept.is_empty()) {
        (true, _) => operand.concept.clone(),
        (false, true) => target.concept.clone(),
        (false, false) => {
            let common: Vec<_> = target
                .concept
                .iter()
                .filter(|concept| operand.concept.contains(concept))
                .cloned()
                .collect();
            if common.is_empty() {
                return Ok(false);
            }
            common
        }
    };
    if target.system.is_none() {
        target.system.clone_from(&operand.system);
        target.version.clone_from(&operand.version);
    }
    target.concept = concepts;
    for filter in &operand.filter {
        push_unique(&mut target.filter, filter.clone());
    }
    for reference in &operand.value_set {
        push_unique(&mut target.value_set, reference.clone());
    }
    // R4/R5 vsd-3 prohibits both concept and filter in one component. Keep
    // the filter and reference the exact (system-scoped) concept set instead.
    if !target.concept.is_empty() && !target.filter.is_empty() {
        let system = target
            .system
            .as_deref()
            .ok_or_else(|| translation_error("Concept set requires a system URI"))?;
        let codes = target
            .concept
            .iter()
            .map(|c| render_code(&c.code))
            .collect::<Vec<_>>()
            .join(";");
        let expression = format!(
            "({})({codes})",
            canonical(system, target.version.as_deref())
        );
        push_unique(&mut target.value_set, checked_implicit_url(&expression)?);
        target.concept.clear();
    }
    Ok(true)
}

fn push_unique<T: PartialEq>(values: &mut Vec<T>, value: T) {
    if !values.contains(&value) {
        values.push(value);
    }
}

fn translation_error(message: &str) -> VclError {
    VclError::TranslationError {
        message: message.to_owned(),
    }
}

fn canonical(uri: &str, version: Option<&str>) -> String {
    version.map_or_else(|| uri.to_owned(), |version| format!("{uri}|{version}"))
}

fn render_code(code: &str) -> String {
    let mut bytes = code.bytes();
    if bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphanumeric())
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
    {
        code.to_owned()
    } else {
        render_quoted(code)
    }
}

fn render_quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

fn render_filters(filters: &[Filter]) -> VclResult<String> {
    filters
        .iter()
        .map(render_filter)
        .collect::<VclResult<Vec<_>>>()
        .map(|v| v.join(","))
}

fn render_filter(filter: &Filter) -> VclResult<String> {
    let Filter::PropertyFilter {
        property,
        operator,
        value,
    } = filter
    else {
        return Err(translation_error(
            "Nested of operations require the R6 operator extension",
        ));
    };
    let op = match operator {
        ast::FilterOperator::Equals => "=",
        ast::FilterOperator::IsA => "<<",
        ast::FilterOperator::IsNotA => "~<<",
        ast::FilterOperator::DescendantOf => "<",
        ast::FilterOperator::Regex => "/",
        ast::FilterOperator::In => "^",
        ast::FilterOperator::NotIn => "~^",
        ast::FilterOperator::Generalizes => ">>",
        ast::FilterOperator::ChildOf => "<!",
        ast::FilterOperator::DescendantLeaf => "!!<",
        ast::FilterOperator::Exists => "?",
    };
    let value = match value {
        FilterValue::Code(code) => render_code(code.value()),
        FilterValue::String(value) => render_quoted(value),
        FilterValue::Uri(value) => value.clone(),
        FilterValue::CodeList(codes) => format!(
            "{{{}}}",
            codes
                .iter()
                .map(|c| render_code(c.value()))
                .collect::<Vec<_>>()
                .join(",")
        ),
        FilterValue::FilterList(filters) => format!("{{{}}}", render_filters(filters)?),
    };
    Ok(format!("{}{op}{value}", render_code(property.value())))
}

fn render_part(part: &SubExpression) -> VclResult<String> {
    let mut rendered = match &part.system_uri {
        Some(system) => format!("({})", canonical(&system.uri, system.version.as_deref())),
        None => String::new(),
    };
    let expression = match &part.content {
        SubExpressionContent::Nested(nested) if nested.operation.is_none() => {
            render_part(&nested.sub_expr)?
        }
        SubExpressionContent::Nested(nested) => format!("({})", render_expression(nested)?),
        SubExpressionContent::Simple(simple) => match simple {
            SimpleExpression::Wildcard => "*".to_owned(),
            SimpleExpression::Code(code) => render_code(code.value()),
            SimpleExpression::Filter(filter) => render_filter(filter)?,
            SimpleExpression::FilterList(filters) => format!("{{{}}}", render_filters(filters)?),
            SimpleExpression::IncludeValueSet(IncludeValueSet::Uri(uri)) => format!("^{uri}"),
            SimpleExpression::IncludeValueSet(IncludeValueSet::SystemUri(system)) => {
                format!("^{}", canonical(&system.uri, system.version.as_deref()))
            }
        },
    };
    // Adjacent scopes such as (a)(b)x are ambiguous; preserve the nested group.
    if part.system_uri.is_some()
        && matches!(&part.content, SubExpressionContent::Nested(nested)
            if nested.operation.is_none() && nested.sub_expr.system_uri.is_some())
    {
        rendered.push('(');
        rendered.push_str(&expression);
        rendered.push(')');
    } else {
        rendered.push_str(&expression);
    }
    Ok(rendered)
}

fn render_expression(expr: &Expression) -> VclResult<String> {
    let mut rendered = render_part(&expr.sub_expr)?;
    match &expr.operation {
        None => {}
        Some(Operation::Exclusion(part)) => {
            rendered = format!("({rendered})-({})", render_part(part)?);
        }
        Some(Operation::Conjunction(parts) | Operation::Disjunction(parts)) => {
            let op = if matches!(expr.operation, Some(Operation::Conjunction(_))) {
                ','
            } else {
                ';'
            };
            for part in parts {
                rendered.push(op);
                rendered.push_str(&render_part(part)?);
            }
        }
    }
    Ok(rendered)
}

fn implicit_part(part: &SubExpression, scope: Scope<'_>) -> VclResult<ValueSetInclude> {
    let mut expression = render_part(part)?;
    if part.system_uri.is_none() {
        if let Some(system) = scope.0 {
            let inner = match &part.content {
                SubExpressionContent::Nested(nested) => render_expression(nested)?,
                SubExpressionContent::Simple(_) => expression,
            };
            expression = format!("({})({inner})", canonical(system, scope.1));
        } else if matches!(&part.content, SubExpressionContent::Nested(nested)
            if matches!(nested.operation, Some(Operation::Exclusion(_))))
        {
            if let SubExpressionContent::Nested(nested) = &part.content {
                expression = render_expression(nested)?;
            }
        }
    }
    Ok(ValueSetInclude::new_valueset(checked_implicit_url(
        &expression,
    )?))
}

fn checked_implicit_url(expression: &str) -> VclResult<String> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut url = crate::parser::IMPLICIT_VALUE_SET_PREFIX.to_owned();
    for byte in expression.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            url.push(char::from(byte));
        } else {
            url.push('%');
            url.push(char::from(HEX[usize::from(byte >> 4)]));
            url.push(char::from(HEX[usize::from(byte & 15)]));
        }
    }
    crate::parse_vcl(&url).map_err(|error| {
        translation_error(&format!(
            "Cannot represent this operand as an implicit ValueSet: {error}"
        ))
    })?;
    Ok(url)
}

impl Default for VclTranslator {
    fn default() -> Self {
        Self::new()
    }
}

/// Convenience function to translate VCL expression to FHIR ValueSet compose
pub fn translate_vcl_to_fhir(vcl_expr: &VclExpression) -> VclResult<ValueSetCompose> {
    let translator = VclTranslator::new();
    translator.translate(vcl_expr)
}

/// Convenience function to translate VCL string to FHIR ValueSet compose  
pub fn translate_vcl_string_to_fhir(vcl_str: &str) -> VclResult<ValueSetCompose> {
    let expr = crate::parse_vcl(vcl_str)?;
    translate_vcl_to_fhir(&expr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_vcl;

    #[test]
    fn test_simple_code_translation() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("123456").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        assert_eq!(compose.exclude.len(), 0);

        let include = &compose.include[0];
        assert_eq!(include.system, Some("http://snomed.info/sct".to_string()));
        assert_eq!(include.concept.len(), 1);
        assert_eq!(include.concept[0].code, "123456");
    }

    #[test]
    fn test_code_with_system_uri() {
        let translator = VclTranslator::new();
        let expr = parse_vcl("(http://loinc.org)8302-2").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.system, Some("http://loinc.org".to_string()));
        assert_eq!(include.concept.len(), 1);
        assert_eq!(include.concept[0].code, "8302-2");
    }

    #[test]
    fn test_code_with_system_uri_and_version() {
        let translator = VclTranslator::new();
        let expr = parse_vcl("(http://snomed.info/sct|2025)123456789").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.system, Some("http://snomed.info/sct".to_string()));
        assert_eq!(include.version, Some("2025".to_string()));
        assert_eq!(include.concept.len(), 1);
        assert_eq!(include.concept[0].code, "123456789");
    }

    #[test]
    fn test_code_with_system_uri_and_complex_version() {
        let translator = VclTranslator::new();
        let expr = parse_vcl("(http://loinc.org|v2.76)8302-2").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.system, Some("http://loinc.org".to_string()));
        assert_eq!(include.version, Some("v2.76".to_string()));
        assert_eq!(include.concept.len(), 1);
        assert_eq!(include.concept[0].code, "8302-2");
    }

    #[test]
    fn test_default_system_with_version() {
        let translator =
            VclTranslator::with_default_system("http://snomed.info/sct|2025".to_string());
        let expr = parse_vcl("123456").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.system, Some("http://snomed.info/sct".to_string()));
        assert_eq!(include.version, Some("2025".to_string()));
        assert_eq!(include.concept.len(), 1);
        assert_eq!(include.concept[0].code, "123456");
    }

    #[test]
    fn test_default_system_with_wildcard_and_version() {
        let translator =
            VclTranslator::with_default_system("http://snomed.info/sct|2025".to_string());
        let expr = parse_vcl("*").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.system, Some("http://snomed.info/sct".to_string()));
        assert_eq!(include.version, Some("2025".to_string()));
        // Wildcard should not have concepts
        assert_eq!(include.concept.len(), 0);
    }

    #[test]
    fn test_quoted_code() {
        let translator = VclTranslator::with_default_system("http://example.org".to_string());
        let expr = parse_vcl("\"code with spaces\"").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.concept.len(), 1);
        assert_eq!(include.concept[0].code, "code with spaces");
    }

    #[test]
    fn test_wildcard_translation() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("*").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.system, Some("http://snomed.info/sct".to_string()));
        // Wildcard creates an include with no specific concepts or filters (includes all)
        assert_eq!(include.concept.len(), 0);
    }

    #[test]
    fn test_property_filter_equals() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("status = \"active\"").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.filter.len(), 1);

        let filter = &include.filter[0];
        assert_eq!(filter.property, "status");
        assert_eq!(filter.op, fhir::FilterOperator::Equal);
        assert_eq!(filter.value, "active");
    }

    #[test]
    fn test_property_filter_is_a() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("category << 123456").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.filter.len(), 1);

        let filter = &include.filter[0];
        assert_eq!(filter.property, "category");
        assert_eq!(filter.op, fhir::FilterOperator::IsA);
        assert_eq!(filter.value, "123456");
    }

    #[test]
    fn test_conjunction_translation() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("code1, code2, code3").unwrap();
        let compose = translator.translate(&expr).unwrap();

        // The other two codes become separate intersected references, not
        // alternative concepts in the include.
        assert_eq!(compose.include.len(), 1);
        assert!(compose.exclude.is_empty());
        let include = &compose.include[0];
        assert_eq!(include.concept.len(), 1);
        assert_eq!(include.concept[0].code, "code1");
        assert_eq!(
            include
                .value_set
                .iter()
                .map(|uri| crate::decode_implicit_vcl_url(uri).unwrap())
                .collect::<Vec<_>>(),
            [
                "(http://snomed.info/sct)(code2)",
                "(http://snomed.info/sct)(code3)"
            ]
        );
    }

    #[test]
    fn test_conjunction_translation_separate_includes() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string())
            .set_separate_conjunction_includes(true);
        let expr = parse_vcl("code1, code2, code3").unwrap();
        let compose = translator.translate(&expr).unwrap();

        // With separate_conjunction_includes=true, should create multiple includes
        assert_eq!(compose.include.len(), 3);
        assert_eq!(compose.exclude.len(), 0);

        let codes: Vec<&str> = compose
            .include
            .iter()
            .flat_map(|inc| inc.concept.iter().map(|c| c.code.as_str()))
            .collect();
        assert!(codes.contains(&"code1"));
        assert!(codes.contains(&"code2"));
        assert!(codes.contains(&"code3"));
    }

    #[test]
    fn test_disjunction_translation() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("code1; code2; code3").unwrap();
        let compose = translator.translate(&expr).unwrap();

        // Disjunction with concepts should create one include with multiple concepts
        assert_eq!(compose.include.len(), 1);
        assert_eq!(compose.exclude.len(), 0);

        let include = &compose.include[0];
        assert_eq!(include.concept.len(), 3);

        let codes: Vec<&str> = include.concept.iter().map(|c| c.code.as_str()).collect();
        assert!(codes.contains(&"code1"));
        assert!(codes.contains(&"code2"));
        assert!(codes.contains(&"code3"));
    }

    #[test]
    fn test_disjunction_with_filters_creates_separate_includes() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("status = \"active\"; concept << 123456").unwrap();
        let compose = translator.translate(&expr).unwrap();

        // Disjunction with filters should create separate includes (OR logic)
        assert_eq!(compose.include.len(), 2);
        assert_eq!(compose.exclude.len(), 0);

        // First include should have status filter
        let first_include = &compose.include[0];
        assert_eq!(first_include.filter.len(), 1);
        assert_eq!(first_include.concept.len(), 0);
        assert_eq!(first_include.filter[0].property, "status");
        assert_eq!(first_include.filter[0].value, "active");

        // Second include should have concept filter
        let second_include = &compose.include[1];
        assert_eq!(second_include.filter.len(), 1);
        assert_eq!(second_include.concept.len(), 0);
        assert_eq!(second_include.filter[0].property, "concept");
        assert_eq!(second_include.filter[0].value, "123456");
    }

    #[test]
    fn test_conjunction_with_filters_creates_combined_filters() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("status = \"active\", concept << 123456").unwrap();
        let compose = translator.translate(&expr).unwrap();

        // Conjunction with filters should create single include with multiple filters (AND logic)
        assert_eq!(compose.include.len(), 1);
        assert_eq!(compose.exclude.len(), 0);

        let include = &compose.include[0];
        assert_eq!(include.filter.len(), 2);
        assert_eq!(include.concept.len(), 0);

        // Should have both filters
        let filter_properties: Vec<&str> =
            include.filter.iter().map(|f| f.property.as_str()).collect();
        assert!(filter_properties.contains(&"status"));
        assert!(filter_properties.contains(&"concept"));
    }

    #[test]
    fn test_exclusion_translation() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("* - inactive").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        assert_eq!(compose.exclude.len(), 1);

        // Include should be wildcard (all codes)
        let include = &compose.include[0];
        assert_eq!(include.system, Some("http://snomed.info/sct".to_string()));

        // Exclude should contain the excluded code
        let exclude = &compose.exclude[0];
        assert_eq!(exclude.concept.len(), 1);
        assert_eq!(exclude.concept[0].code, "inactive");
    }

    #[test]
    fn test_include_valueset() {
        let translator = VclTranslator::new();
        let expr = parse_vcl("^http://example.org/valueset").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.value_set.len(), 1);
        assert_eq!(include.value_set[0], "http://example.org/valueset");
    }

    #[test]
    fn test_system_uri_include_valueset() {
        let translator = VclTranslator::new();
        let expr = parse_vcl("^(http://example.org/vs|2026.1)").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.system, None);
        assert_eq!(include.value_set, ["http://example.org/vs|2026.1"]);
    }

    #[test]
    fn test_nested_expression() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("(code1, code2)").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        // The nested conjunction should be flattened into concepts
        assert!(!include.concept.is_empty());
    }

    #[test]
    fn test_complex_expression() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr =
            parse_vcl("(http://snomed.info/sct)status = \"active\", category << 123456").unwrap();
        let compose = translator.translate(&expr).unwrap();

        // Should create one include combining the conjunction concepts/filters
        assert_eq!(compose.include.len(), 1);

        // The combined include should have both status and category filters
        let include = &compose.include[0];
        assert_eq!(include.system, Some("http://snomed.info/sct".to_string()));
        assert!(include.filter.iter().any(|f| f.property == "status"));
        assert!(include.filter.iter().any(|f| f.property == "category"));
    }

    #[test]
    fn test_of_operation() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("*.category").unwrap();
        let result = translator.translate(&expr);

        // Of operations should not be translatable to FHIR compose
        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(error.to_string().contains("Of operations"));
        assert!(error.to_string().contains("represent value sets"));
    }

    #[test]
    fn test_code_list_with_property_uses_in_operator() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("{123456, 789012, 345678}.status").unwrap();
        let result = translator.translate(&expr);

        // Code list with property access should not be translatable to FHIR compose
        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(error.to_string().contains("Of operations"));
        assert!(error.to_string().contains("represent value sets"));
    }

    #[test]
    fn test_single_code_with_property_uses_equals_operator() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("123456.status").unwrap();
        let result = translator.translate(&expr);

        // Single code with property access should not be translatable to FHIR compose
        assert!(result.is_err());
        let error = result.unwrap_err();
        assert!(error.to_string().contains("Of operations"));
        assert!(error.to_string().contains("represent value sets"));
    }

    #[test]
    fn test_translation_validation_examples() {
        use crate::parse_vcl;
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());

        // TRANSLATABLE: Simple codes
        assert!(translator.translate(&parse_vcl("123456").unwrap()).is_ok());

        // TRANSLATABLE: Property filters with operators
        assert!(translator
            .translate(&parse_vcl("status = \"active\"").unwrap())
            .is_ok());
        assert!(translator
            .translate(&parse_vcl("concept << 123456").unwrap())
            .is_ok());

        // TRANSLATABLE: Conjunctions/disjunctions of valid expressions
        assert!(translator
            .translate(&parse_vcl("(123456, 789012)").unwrap())
            .is_ok());
        assert!(translator
            .translate(&parse_vcl("status = \"active\"; concept << 123456").unwrap())
            .is_ok());

        // NOT TRANSLATABLE: Of operations (value set expressions)
        assert!(translator
            .translate(&parse_vcl("*.concept").unwrap())
            .is_err());
        assert!(translator
            .translate(&parse_vcl("B.codeprop").unwrap())
            .is_err());
        assert!(translator
            .translate(&parse_vcl("123456.status").unwrap())
            .is_err());
        assert!(translator
            .translate(&parse_vcl("{123456, 789012}.status").unwrap())
            .is_err());
    }

    #[test]
    fn test_filter_list_translation() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("{status=\"active\", category<<12345}").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.filter.len(), 2);

        // First filter: status = "active"
        let filter1 = &include.filter[0];
        assert_eq!(filter1.property, "status");
        assert_eq!(filter1.op, fhir::FilterOperator::Equal);
        assert_eq!(filter1.value, "active");

        // Second filter: category << 12345
        let filter2 = &include.filter[1];
        assert_eq!(filter2.property, "category");
        assert_eq!(filter2.op, fhir::FilterOperator::IsA);
        assert_eq!(filter2.value, "12345");
    }

    #[test]
    fn test_simple_filter_list() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("{has_ingredient=1886, has_dose_form=317541}").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.filter.len(), 2);

        // First filter: has_ingredient = 1886
        let filter1 = &include.filter[0];
        assert_eq!(filter1.property, "has_ingredient");
        assert_eq!(filter1.op, fhir::FilterOperator::Equal);
        assert_eq!(filter1.value, "1886");

        // Second filter: has_dose_form = 317541
        let filter2 = &include.filter[1];
        assert_eq!(filter2.property, "has_dose_form");
        assert_eq!(filter2.op, fhir::FilterOperator::Equal);
        assert_eq!(filter2.value, "317541");
    }

    #[test]
    fn test_parentheses_filter_conjunction() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("(has_ingredient=1886, has_dose_form=317541)").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.filter.len(), 2);

        // First filter: has_ingredient = 1886
        let filter1 = &include.filter[0];
        assert_eq!(filter1.property, "has_ingredient");
        assert_eq!(filter1.op, fhir::FilterOperator::Equal);
        assert_eq!(filter1.value, "1886");

        // Second filter: has_dose_form = 317541
        let filter2 = &include.filter[1];
        assert_eq!(filter2.property, "has_dose_form");
        assert_eq!(filter2.op, fhir::FilterOperator::Equal);
        assert_eq!(filter2.value, "317541");
    }

    #[test]
    fn test_complex_nested_filter_list() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("{has_ingredient=1886, has_dose_form^{concept<<1151133}}").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.filter.len(), 2);

        // First filter: has_ingredient = 1886
        let filter1 = &include.filter[0];
        assert_eq!(filter1.property, "has_ingredient");
        assert_eq!(filter1.op, fhir::FilterOperator::Equal);
        assert_eq!(filter1.value, "1886");

        // Second filter: has_dose_form << 1151133 (transformed from ^{concept<<1151133})
        let filter2 = &include.filter[1];
        assert_eq!(filter2.property, "has_dose_form");
        assert_eq!(filter2.op, fhir::FilterOperator::In);
        assert_eq!(
            crate::decode_implicit_vcl_url(&filter2.value).unwrap(),
            "(http://snomed.info/sct)(concept<<1151133)"
        );
    }

    #[test]
    fn test_deeply_nested_filter_preserves_original_constraints() {
        let translator = VclTranslator::with_default_system("http://example.org".to_string());
        let expr = parse_vcl("prop1^{prop2~^{prop3=value}}").unwrap();
        let compose = translator.translate(&expr).unwrap();
        let filter = &compose.include[0].filter[0];
        assert_eq!(filter.op, fhir::FilterOperator::In);
        let nested_ast = parse_vcl(&filter.value).unwrap();
        let nested = VclTranslator::new().translate(&nested_ast).unwrap();
        let nested_filter = &nested.include[0].filter[0];
        assert_eq!(nested_filter.op, fhir::FilterOperator::NotIn);
        assert_eq!(
            crate::decode_implicit_vcl_url(&nested_filter.value).unwrap(),
            "(http://example.org)(prop3=value)"
        );
    }

    #[test]
    fn test_convenience_function() {
        let compose = translate_vcl_string_to_fhir("(http://snomed.info/sct)123456").unwrap();

        assert_eq!(compose.include.len(), 1);
        let include = &compose.include[0];
        assert_eq!(include.system, Some("http://snomed.info/sct".to_string()));
        assert_eq!(include.concept.len(), 1);
        assert_eq!(include.concept[0].code, "123456");
    }

    #[test]
    fn test_filter_operator_mapping() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());

        let test_cases = vec![
            ("prop = value", fhir::FilterOperator::Equal),
            ("prop << value", fhir::FilterOperator::IsA),
            ("prop ~<< value", fhir::FilterOperator::IsNotA),
            ("prop < value", fhir::FilterOperator::DescendentOf),
            ("prop ^ {A,B}", fhir::FilterOperator::In),
            ("prop ~^ http://example.org/vs", fhir::FilterOperator::NotIn),
            ("prop >> value", fhir::FilterOperator::Generalizes),
            ("prop <! value", fhir::FilterOperator::ChildOf),
            ("prop !!< value", fhir::FilterOperator::DescendentLeaf),
            ("prop ? true", fhir::FilterOperator::Exists),
        ];

        for (vcl_expr, expected_op) in test_cases {
            let expr = parse_vcl(vcl_expr).unwrap();
            let compose = translator.translate(&expr).unwrap();

            assert_eq!(compose.include.len(), 1);
            let include = &compose.include[0];
            assert_eq!(include.filter.len(), 1);
            assert_eq!(
                include.filter[0].op, expected_op,
                "Failed for expression: {vcl_expr}"
            );
        }
    }

    #[test]
    fn test_empty_compose() {
        let compose = ValueSetCompose::new();
        assert!(compose.is_empty());

        let mut compose = ValueSetCompose::new();
        compose.add_include(ValueSetInclude::new_system(
            "http://example.org".to_string(),
        ));
        assert!(!compose.is_empty());
    }

    #[test]
    fn test_json_serialization() {
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl("status = \"active\"").unwrap();
        let compose = translator.translate(&expr).unwrap();

        let json = serde_json::to_string_pretty(&compose).unwrap();
        assert!(json.contains("status"));
        assert!(json.contains("active"));
        assert!(json.contains("include"));

        // Test deserialization
        let deserialized: ValueSetCompose = serde_json::from_str(&json).unwrap();
        assert_eq!(deserialized, compose);
    }

    #[test]
    fn test_mixed_explicit_and_default_systems() {
        // Test the case where some parts have explicit systems and others use default
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr =
            parse_vcl("(http://loinc.org)(parent^{LP46821-2,LP259418-4}) ; concept <<123455")
                .unwrap();
        let compose = translator.translate(&expr).unwrap();

        // Should have two includes
        assert_eq!(compose.include.len(), 2);

        // First include should use explicit LOINC system
        let loinc_include = &compose.include[0];
        assert_eq!(loinc_include.system, Some("http://loinc.org".to_string()));
        assert_eq!(loinc_include.filter.len(), 1);
        assert_eq!(loinc_include.filter[0].property, "parent");
        assert_eq!(loinc_include.filter[0].op, fhir::FilterOperator::In);
        assert_eq!(loinc_include.filter[0].value, "LP46821-2,LP259418-4");

        // Second include should use default SNOMED system
        let snomed_include = &compose.include[1];
        assert_eq!(
            snomed_include.system,
            Some("http://snomed.info/sct".to_string())
        );
        assert_eq!(snomed_include.filter.len(), 1);
        assert_eq!(snomed_include.filter[0].property, "concept");
        assert_eq!(snomed_include.filter[0].op, fhir::FilterOperator::IsA);
        assert_eq!(snomed_include.filter[0].value, "123455");
    }

    #[test]
    fn test_mixed_systems_with_codes_and_filters() {
        // Test mixed explicit/default systems with both codes and filters
        let translator = VclTranslator::with_default_system("http://acme.org".to_string());
        let expr = parse_vcl("(http://loinc.org)12345-6 ; concept <<654321").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 2);

        // First include: explicit LOINC with specific code
        let loinc_include = &compose.include[0];
        assert_eq!(loinc_include.system, Some("http://loinc.org".to_string()));
        assert_eq!(loinc_include.concept.len(), 1);
        assert_eq!(loinc_include.concept[0].code, "12345-6");

        // Second include: default ACME with filter
        let acme_include = &compose.include[1];
        assert_eq!(acme_include.system, Some("http://acme.org".to_string()));
        assert_eq!(acme_include.filter.len(), 1);
        assert_eq!(acme_include.filter[0].property, "concept");
        assert_eq!(acme_include.filter[0].op, fhir::FilterOperator::IsA);
        assert_eq!(acme_include.filter[0].value, "654321");
    }

    #[test]
    fn test_all_explicit_systems_ignores_default() {
        // Test that when all parts have explicit systems, default is ignored
        let translator = VclTranslator::with_default_system("http://acme.org".to_string());
        let expr =
            parse_vcl("(http://loinc.org)12345-6 ; (http://snomed.info/sct)concept <<654321")
                .unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 2);

        // First include: LOINC
        let loinc_include = &compose.include[0];
        assert_eq!(loinc_include.system, Some("http://loinc.org".to_string()));
        assert_eq!(loinc_include.concept.len(), 1);
        assert_eq!(loinc_include.concept[0].code, "12345-6");

        // Second include: SNOMED (not ACME default)
        let snomed_include = &compose.include[1];
        assert_eq!(
            snomed_include.system,
            Some("http://snomed.info/sct".to_string())
        );
        assert_eq!(snomed_include.filter.len(), 1);
        assert_eq!(snomed_include.filter[0].property, "concept");
        assert_eq!(snomed_include.filter[0].op, fhir::FilterOperator::IsA);
        assert_eq!(snomed_include.filter[0].value, "654321");
    }

    #[test]
    fn test_all_default_systems() {
        // Test that when no parts have explicit systems, all use default
        let translator = VclTranslator::with_default_system("http://acme.org".to_string());
        let expr = parse_vcl("12345-6 ; concept <<654321").unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 2);

        // Both includes should use default system
        for include in &compose.include {
            assert_eq!(include.system, Some("http://acme.org".to_string()));
        }

        // First include: code
        assert_eq!(compose.include[0].concept.len(), 1);
        assert_eq!(compose.include[0].concept[0].code, "12345-6");

        // Second include: filter
        assert_eq!(compose.include[1].filter.len(), 1);
        assert_eq!(compose.include[1].filter[0].property, "concept");
        assert_eq!(compose.include[1].filter[0].op, fhir::FilterOperator::IsA);
        assert_eq!(compose.include[1].filter[0].value, "654321");
    }

    #[test]
    fn test_mixed_systems_with_nested_expressions() {
        // Test mixed systems with nested expressions
        let translator = VclTranslator::with_default_system("http://snomed.info/sct".to_string());
        let expr = parse_vcl(
            "(http://loinc.org)(parent^{LP123,LP124}) ; (status = \"active\", category <<123)",
        )
        .unwrap();
        let compose = translator.translate(&expr).unwrap();

        assert_eq!(compose.include.len(), 2);

        // First include: explicit LOINC
        let loinc_include = &compose.include[0];
        assert_eq!(loinc_include.system, Some("http://loinc.org".to_string()));
        assert_eq!(loinc_include.filter.len(), 1);
        assert_eq!(loinc_include.filter[0].property, "parent");

        // Second include: default SNOMED for nested expression
        let snomed_include = &compose.include[1];
        assert_eq!(
            snomed_include.system,
            Some("http://snomed.info/sct".to_string())
        );
        assert_eq!(snomed_include.filter.len(), 2); // Combined filters for the conjunction
    }
}
