//! Tests of the judgement of one record and of the faults that are the program's own.

use serde_json::json;

use super::*;

fn example(path: &str) -> Value {
    let file = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples")
        .join(path);
    let text = std::fs::read_to_string(&file).expect("the example can be read");
    serde_json::from_str(&text).expect("the example is JSON")
}

#[test]
fn an_accepted_example_is_accepted() {
    let record = example("exchange-a/accepted/task-original.json");
    assert_eq!(
        judge(&record, Exchange::A, Level::Detailed).expect("the judgement is made"),
        Verdict::Accepted
    );
}

#[test]
fn a_refused_example_is_refused_with_the_lines_of_its_items() {
    let record = example("exchange-a/refused/missing-task-id.json");
    assert_eq!(
        judge(&record, Exchange::A, Level::Detailed).expect("the judgement is made"),
        Verdict::Refused(vec!["refused: missing A2 task ID".to_string()])
    );
}

#[test]
fn the_level_chooses_the_schema_of_a_report() {
    let record = example("exchange-b/light/accepted/report-followed.json");
    assert_eq!(
        judge(&record, Exchange::B, Level::Light).expect("the judgement is made"),
        Verdict::Accepted
    );
    assert_eq!(
        judge(&record, Exchange::B, Level::Detailed).expect("the judgement is made"),
        Verdict::Refused(vec![
            "refused: missing B5 status for each requirement".to_string()
        ])
    );
}

#[test]
fn a_record_that_is_not_an_object_is_refused_and_is_not_a_fault() {
    let verdict = judge(&json!([]), Exchange::C, Level::Detailed).expect("the judgement is made");
    assert!(matches!(verdict, Verdict::Refused(lines) if !lines.is_empty()));
}

#[test]
fn a_fault_of_the_schemas_says_so_and_names_the_fault() {
    let problem = Registry::compile(&["{"]).expect_err("the text is not JSON");
    assert_eq!(
        CheckError::from(problem).to_string(),
        "the built-in schemas cannot be used: schema 0 is not JSON: EOF while parsing an object at line 1 column 1"
    );
}

#[test]
fn a_fault_of_the_name_lists_says_so_and_names_the_fault() {
    let problem = Names::from_documents("A", &["{}"]).expect_err("the list has no exchanges");
    assert_eq!(
        CheckError::from(problem).to_string(),
        "the built-in name lists cannot be used: name list 0 has no list for exchange A"
    );
}
