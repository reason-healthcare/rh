use rh_vcl::{decode_implicit_vcl_url, parse_vcl, translate_vcl_string_to_fhir, VclTranslator};
use serde_json::{json, Value};

const SYSTEM: &str = "http://example.org/system";
const FIRST: &str = "http://example.org/one";
const SECOND: &str = "http://example.org/two";

fn compose(input: &str) -> Value {
    serde_json::to_value(translate_vcl_string_to_fhir(input).expect(input)).unwrap()
}

#[test]
fn versioned_references_and_uri_delimiters() {
    assert_eq!(
        compose(&format!("^{FIRST}|1.0;^({SECOND}|2.0)")),
        json!({"include":[{"valueSet":[format!("{FIRST}|1.0")]},{"valueSet":[format!("{SECOND}|2.0")]}]})
    );
    assert_eq!(
        compose(&format!("^{FIRST}|1.0,^({SECOND})")),
        json!({"include":[{"valueSet":[format!("{FIRST}|1.0"),SECOND]}]})
    );
    assert_eq!(
        compose(&format!(
            "({SYSTEM}|http://example.org/releases/5.0.0)^(urn:oid:1.2.3|7)"
        )),
        json!({"include":[{"system":SYSTEM,"version":"http://example.org/releases/5.0.0","valueSet":["urn:oid:1.2.3|7"]}]})
    );
}

#[test]
fn grouped_union_and_exclusion_preserve_every_operand() {
    let result = compose(&format!(
        "(({FIRST})a;({SECOND})(b;c))-(({FIRST})d;({SECOND})e)"
    ));
    assert_eq!(
        result,
        json!({
            "include": [{"system":FIRST,"concept":[{"code":"a"}]},{"system":SECOND,"concept":[{"code":"b"},{"code":"c"}]}],
            "exclude": [{"system":FIRST,"concept":[{"code":"d"}]},{"system":SECOND,"concept":[{"code":"e"}]}]
        })
    );
    assert!(translate_vcl_string_to_fhir(&format!("({SYSTEM})a;b")).is_err());
    assert!(translate_vcl_string_to_fhir(&format!("({SYSTEM})a;(* - b)")).is_err());
    assert_eq!(
        compose(&format!("({SYSTEM})((a;b),(b;c))")),
        json!({"include":[{"system":SYSTEM,"concept":[{"code":"b"}]}]})
    );
    let result = compose(&format!("({SYSTEM})(concept<<a;concept<<b)"));
    assert_eq!(result["include"].as_array().unwrap().len(), 2);
    assert_eq!(result["include"][1]["filter"][0]["value"], "b");
}

#[test]
fn complex_sets_use_bounded_implicit_subsets_not_lossy_flattening() {
    let result = compose(&format!("({SYSTEM})((a;b),parent=x)"));
    let include = &result["include"][0];
    assert!(include.get("concept").is_none(), "violates ValueSet vsd-3");
    assert_eq!(include["filter"][0]["value"], "x");
    let subset = include["valueSet"][0].as_str().unwrap();
    assert_eq!(
        compose(subset),
        json!({"include":[{"system":SYSTEM,"concept":[{"code":"a"},{"code":"b"}]}]})
    );

    let result = compose(&format!("({SYSTEM})(a;(* - b))"));
    let exclude_case = compose(result["include"][1]["valueSet"][0].as_str().unwrap());
    assert_eq!(exclude_case["include"][0]["system"], SYSTEM);
    assert_eq!(exclude_case["exclude"][0]["concept"][0]["code"], "b");

    let result = compose(&format!("({SYSTEM})(a,b)"));
    let disjoint = compose(result["include"][0]["valueSet"][0].as_str().unwrap());
    assert_eq!(disjoint["include"][0]["concept"][0]["code"], "b");
    assert!(disjoint["include"][0].get("valueSet").is_none());

    let result = compose(&format!("({SYSTEM})a,({SECOND})b"));
    let cross_system = compose(result["include"][0]["valueSet"][0].as_str().unwrap());
    assert_eq!(cross_system["include"][0]["system"], SECOND);
}

#[test]
fn implicit_url_is_utf8_and_decoded_once() {
    let vcl = r#"(http://example.org/a%28b)(code/"😀+a" ; "x+y")"#;
    let encoded = "http://fhir.org/VCL?v1=%28http%3A%2F%2Fexample.org%2Fa%2528b%29%28code%2F%22%F0%9F%98%80%2Ba%22%20%3B%20%22x+y%22%29";
    assert_eq!(decode_implicit_vcl_url(encoded).unwrap(), vcl);
    assert_eq!(compose(encoded), compose(vcl));
    assert_eq!(
        compose(encoded)["include"][0]["system"],
        "http://example.org/a%28b"
    );
    for invalid in ["%", "%2", "%GG", "%+F", "%C3", "%FF"] {
        assert!(decode_implicit_vcl_url(&format!("http://fhir.org/VCL?v1={invalid}")).is_err());
    }
    assert!(parse_vcl("http://fhir.org/VCL?v1=a").is_err());
    let scoped_and = "http://fhir.org/VCL?v1=%28http%3A%2F%2Fexample.org%2Fsystem%29x%2Cparent%3Dy";
    assert_eq!(
        compose(scoped_and),
        compose(&format!("({SYSTEM})x,parent=y"))
    );
    assert!(
        parse_vcl("http://fhir.org/VCL?v1=%28http%3A%2F%2Fexample.org%2Fsystem%29x%3By").is_err()
    );
    assert!(parse_vcl(
        "http://fhir.org/VCL?v1=%28http%3A%2F%2Fexample.org%2Fsystem%29x%2C%28parent%3Dy%29"
    )
    .is_err());
}

#[test]
fn reference_lexer_rejects_invalid_operands_without_panicking() {
    for invalid in [
        r#"""#,
        "property/",
        "property/abc",
        r#"property="a\xb""#,
        "property?maybe",
        r#"property?"true""#,
        "property^{one}",
        "property= {a,b}",
        "\na",
        "a\n;b",
        "a;b,c",
        r#"(http://example.org/system|release"4)a"#,
        r#"(http://example.org/system|release\4)a"#,
        r#""😀ä" !"#,
    ] {
        assert!(
            parse_vcl(invalid).is_err(),
            "{invalid:?} unexpectedly accepted"
        );
    }
    assert!(parse_vcl(&format!("{}a{}", "(".repeat(100), ")".repeat(100))).is_err());
    assert_eq!(
        compose(&format!("({SYSTEM})a-b"))["include"][0]["concept"][0]["code"],
        "a-b"
    );
    assert_eq!(
        compose(&format!("({SYSTEM})(a)-({SYSTEM})b"))["exclude"][0]["concept"][0]["code"],
        "b"
    );
}

#[test]
fn nested_filter_is_a_scoped_value_set_and_of_stays_parse_only() {
    let result = compose(&format!("({SYSTEM}|v2)parent~^{{a=x,b>>q}}"));
    let filter = &result["include"][0]["filter"][0];
    assert_eq!(filter["op"], "not-in");
    let nested = compose(filter["value"].as_str().unwrap());
    assert_eq!(
        nested,
        json!({"include":[{"system":SYSTEM,"version":"v2","filter":[
            {"property":"a","op":"=","value":"x"},{"property":"b","op":"generalizes","value":"q"}
        ]}]})
    );
    let projection = format!("({SYSTEM}){{a=x,b>>q}}.p");
    assert!(parse_vcl(&projection).is_ok());
    assert!(translate_vcl_string_to_fhir(&projection).is_err());
}

/// Run against the exact upstream fixture, fetched separately:
/// https://github.com/FHIR/fhir-test-cases/blob/a1492c50d42ea2339c1dc988dbf7397e650d1852/vcl/vcl-tests.json
#[test]
#[ignore = "requires VCL_REFERENCE_FIXTURE pointing to the pinned upstream JSON"]
fn upstream_reference_fixture() {
    let path = std::env::var("VCL_REFERENCE_FIXTURE").expect("set VCL_REFERENCE_FIXTURE");
    let upstream: Value = serde_json::from_reader(std::fs::File::open(path).unwrap()).unwrap();
    let mut differences = Vec::new();
    let cases = upstream["cases"].as_array().unwrap();
    for case in cases {
        let input = case["vcl"].as_str().unwrap();
        let translator = case["system"]
            .as_str()
            .map_or_else(VclTranslator::new, |system| {
                VclTranslator::with_default_system(system.to_owned())
            });
        let actual = parse_vcl(input).and_then(|ast| translator.translate(&ast));
        let matches = match &actual {
            Ok(compose) => {
                for include in compose.include.iter().chain(&compose.exclude) {
                    for value in include
                        .value_set
                        .iter()
                        .chain(include.filter.iter().map(|f| &f.value))
                    {
                        if value.starts_with("http://fhir.org/VCL?v1=") {
                            parse_vcl(value).unwrap_or_else(|error| {
                                panic!("{} emitted invalid {value:?}: {error}", case["name"])
                            });
                        }
                    }
                }
                serde_json::to_value(compose).unwrap() == case["compose"]
            }
            Err(_) => case["error"].as_bool() == Some(true),
        };
        if !matches {
            let name = case["name"].as_str().unwrap();
            eprintln!("{name}: {actual:?}");
            differences.push(name);
        }
    }
    let urls = upstream["implicitUrls"].as_array().unwrap();
    for case in urls {
        let result = decode_implicit_vcl_url(case["url"].as_str().unwrap());
        if case["error"].as_bool() == Some(true) {
            assert!(result.is_err(), "{}", case["name"]);
        } else {
            assert_eq!(
                result.unwrap(),
                case["vcl"].as_str().unwrap(),
                "{}",
                case["name"]
            );
        }
    }
    eprintln!(
        "exact compose/error: {}/{}; URL decoding: {}/{}",
        cases.len() - differences.len(),
        cases.len(),
        urls.len(),
        urls.len()
    );
    assert_eq!(
        differences,
        [
            // R6 projection ("of") and the dependent URI delimiter scenarios.
            "uri-ends-at-brace",
            "version-ends-at-brace",
            // Our equivalent lowering keeps FHIR R4/R5 invariant vsd-3.
            "and-code-filter",
            "and-scope-first-only",
            "and-of-or-codes",
            // The default translator does not emit the draft R6 _op extension.
            "of-code",
            "of-codes",
            "of-star",
            "of-filters",
            "of-uri",
            "of-uri-version",
            "of-uri-implicit",
        ]
    );
}
