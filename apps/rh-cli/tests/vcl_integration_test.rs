use assert_cmd::Command;
use predicates::prelude::*;
use serde_json::{json, Value};
use std::path::PathBuf;

fn rh_cmd() -> Command {
    let bin_path = env!("CARGO_BIN_EXE_rh");
    Command::new(PathBuf::from(bin_path))
}

const VALID_VCL: &str = "(http://snomed.info/sct)123456";

#[test]
fn test_vcl_help() {
    rh_cmd()
        .args(["vcl", "--help"])
        .assert()
        .success()
        .stdout(predicate::str::contains("VCL"));
}

#[test]
fn test_vcl_parse_human_output() {
    rh_cmd()
        .args(["vcl", "parse", VALID_VCL])
        .assert()
        .success()
        .stdout(
            predicate::str::contains("AST").or(predicate::str::contains("parsed successfully")),
        );
}

#[test]
fn test_vcl_parse_json_output() {
    let output = rh_cmd()
        .args(["--format", "json", "vcl", "parse", VALID_VCL])
        .assert()
        .success()
        .stdout(predicate::str::contains(r#""ok": true"#))
        .get_output()
        .stdout
        .clone();

    let json: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(json["ok"], json!(true));
}

#[test]
fn test_vcl_translate_json_output() {
    let output = rh_cmd()
        .args(["--format", "json", "vcl", "translate", VALID_VCL])
        .assert()
        .success()
        .stdout(predicate::str::contains(r#""ok": true"#))
        .get_output()
        .stdout
        .clone();

    let json: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(json["ok"], json!(true));
}

#[test]
fn test_vcl_explain_json_output() {
    let output = rh_cmd()
        .args(["--format", "json", "vcl", "explain", VALID_VCL])
        .assert()
        .success()
        .stdout(predicate::str::contains(r#""ok": true"#))
        .get_output()
        .stdout
        .clone();

    let json: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(json["ok"], json!(true));
}

#[test]
fn test_vcl_parse_invalid_expression_fails() {
    rh_cmd().args(["vcl", "parse", "((("]).assert().failure();
}

#[test]
fn test_vcl_translate_implicit_url() {
    let output = rh_cmd()
        .args([
            "vcl",
            "translate",
            "http://fhir.org/VCL?v1=%28http%3A%2F%2Floinc.org%29%28a%3Bb%29",
        ])
        .assert()
        .success()
        .get_output()
        .stdout
        .clone();
    let compose: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(
        compose,
        json!({"include": [{"system": "http://loinc.org", "concept": [{"code": "a"}, {"code": "b"}]}]})
    );
}

#[test]
fn test_vcl_translate_fails_an_unscoped_union_branch() {
    rh_cmd()
        .args(["vcl", "translate", "(http://loinc.org)a;b"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("requires a system URI"));
}
