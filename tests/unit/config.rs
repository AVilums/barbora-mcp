use super::*;

#[test]
fn reads_quoted_and_plain_values_literally() {
    let text = r#"
# comment
export BARBORA_EMAIL = me@example.invalid  # trailing comment
BARBORA_PASSWORD='p@$$ w#rd'
BARBORA_REGION="e\"e"
BARBORA_PASSWORD=ignored
OTHER=x
BARBORA_ACCESS_KEY=abc#def
"#;
    let values = parse(text).unwrap();
    assert_eq!(values["BARBORA_EMAIL"], "me@example.invalid");
    assert_eq!(values["BARBORA_PASSWORD"], "p@$$ w#rd");
    assert_eq!(values["BARBORA_REGION"], "e\"e");
    assert_eq!(values["BARBORA_ACCESS_KEY"], "abc#def");
    assert!(!values.contains_key("OTHER"));
}

#[test]
fn reports_bad_lines_by_number_only() {
    assert_eq!(parse("A=1\nBARBORA_PASSWORD='secret"), Err(2));
    assert_eq!(parse("secret"), Err(1));
    assert_eq!(parse("BARBORA_X=\"a\" b"), Err(1));
    assert_eq!(parse("\u{feff}BARBORA_X=1").unwrap()["BARBORA_X"], "1");
}
