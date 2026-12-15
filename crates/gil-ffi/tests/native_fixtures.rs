//! The fixtures a binding's own tests read (`tests/fixtures/core/native/`): the schema path's golden schema and its
//! records in the core's `serde` form — what `gil_schema_new` and `gil_records_new` take — written from the same
//! sources the core's golden tests read, and `selections.json`: calls of the selections, the tuning round trip and the
//! usage counts through this C ABI, each with its inputs and the result it gave (the `selection` tests hold those
//! results to the core's own). A binding that reproduces the file passes its inputs through as the C ABI reads them.
//! This test fails when they are out of date; `GIL_WRITE_FIXTURES=1` rewrites them.

#[path = "../../gil/tests/common/mod.rs"]
mod common;

use std::ptr;

use common::{CHOSEN, fixture, lines, schema, to_record};
use gil_native::*;
use serde_json::{Value, json};

/// A tuning with its version (the crate's, `gil::tuning::VERSION`) replaced by `VERSION_PLACEHOLDER`, so the fixture
/// does not change with every release; .NET puts its own back before comparing.
fn versionless(mut tuning: Value) -> Value {
    assert_eq!(tuning["version"], gil::tuning::VERSION);
    tuning["version"] = Value::from(VERSION_PLACEHOLDER);
    tuning
}

const VERSION_PLACEHOLDER: &str = "{version}";

fn check_or_write(name: &str, expected: &str) {
    let path = format!(
        "{}/../../tests/fixtures/core/native/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    if std::env::var_os("GIL_WRITE_FIXTURES").is_some() {
        std::fs::create_dir_all(std::path::Path::new(&path).parent().unwrap()).unwrap();
        std::fs::write(&path, expected).unwrap();
        return;
    }
    let actual = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("{name} is missing; run with GIL_WRITE_FIXTURES=1"));
    assert!(
        actual == expected,
        "{name} is out of date; run with GIL_WRITE_FIXTURES=1"
    );
}

#[test]
fn the_native_fixtures_are_up_to_date() {
    let golden_schema = schema(&fixture("golden.jsonl"), |_| false);
    check_or_write(
        "schema.json",
        &(serde_json::to_string_pretty(&golden_schema).unwrap() + "\n"),
    );
    let records: String = lines(&fixture("records.jsonl"))
        .map(|r| serde_json::to_string(&to_record(&r)).unwrap() + "\n")
        .collect();
    check_or_write("records.jsonl", &records);
}

fn s(text: &str) -> GilStr {
    GilStr {
        ptr: text.as_ptr(),
        len: text.len(),
    }
}

fn copied(copy: unsafe extern "C" fn(*mut u8, usize) -> usize) -> String {
    let len = unsafe { copy(ptr::null_mut(), 0) };
    let mut buffer = vec![0u8; len];
    assert_eq!(unsafe { copy(buffer.as_mut_ptr(), buffer.len()) }, len);
    String::from_utf8(buffer).unwrap()
}

/// The JSON result of the call just made.
fn result(status: i32) -> Value {
    assert_eq!(status, GIL_OK, "{}", copied(gil_last_error));
    serde_json::from_str(&copied(gil_last_result)).unwrap()
}

const COUNTING: [&str; 6] = [
    "Enter",
    "Accept",
    "Correct",
    "Check",
    "AcceptOther",
    "CorrectOther",
];

#[test]
fn the_selections_fixture_is_up_to_date() {
    let golden_schema = schema(&fixture("golden.jsonl"), |_| false);
    let schema_json = serde_json::to_string(&golden_schema).unwrap();
    let records: String = lines(&fixture("records.jsonl"))
        .take(CHOSEN)
        .map(|r| serde_json::to_string(&to_record(&r)).unwrap() + "\n")
        .collect();
    let (mut schema, mut settled) = (ptr::null_mut(), ptr::null_mut());
    assert_eq!(
        unsafe { gil_schema_new(s(&schema_json), &mut schema) },
        GIL_OK
    );
    assert_eq!(
        unsafe { gil_records_new(s(&records), &mut settled) },
        GIL_OK
    );
    let mut len = 0;
    let mut calls = Vec::new();

    let selections = [
        (
            "layers",
            "team",
            json!({"target_precision": 0.8, "minimum_answered": 10, "counting": COUNTING}),
        ),
        (
            "layers",
            "code",
            json!({"target_precision": 0.7, "minimum_answered": 5, "rule": "pooled", "decisions": true}),
        ),
        (
            "coarse",
            "code",
            json!({"target_precision": 0.8, "minimum_answered": 10, "counting": COUNTING}),
        ),
        (
            "key_fields",
            "team",
            json!({"target_precision": 0.8, "minimum_answered": 10, "typed_longest": 3}),
        ),
    ];
    for (call, attribute, options) in selections {
        let text = options.to_string();
        let select = match call {
            "layers" => gil_select_layers,
            "coarse" => gil_select_coarse,
            _ => gil_select_key_fields,
        };
        let found = result(unsafe { select(schema, s(attribute), settled, s(&text), &mut len) });
        calls.push(
            json!({"call": call, "attribute": attribute, "options": options, "result": found}),
        );
    }
    let found =
        result(unsafe { gil_select_key_concentrations(schema, s("team"), settled, &mut len) });
    calls.push(json!({"call": "key_concentrations", "attribute": "team", "result": found}));

    // A tuning: captured, given the first layers selection's promise, applied, and stale once the records grow by a
    // tenth; and that selection put on the schema.
    // Asked with every setting the fingerprint reads, and another rule than the default: the bindings follow all of it.
    let asked = json!({
        "target_precision": 0.8,
        "minimum_answered": 10,
        "counting": COUNTING,
        "uncounted_batches": ["bulk"],
        "rule": "pooled",
    });
    let asked_text = asked.to_string();
    let counted = result(unsafe { gil_settled_count(schema, settled, s(&asked_text), &mut len) });
    assert_eq!(counted["records"], json!(CHOSEN));
    // What the choice counts of one attribute gone, the records as many.
    let mut emptied = counted.clone();
    emptied["attributes"]["team"] = json!(0);
    let counts = |records: usize| {
        let mut counts = counted.clone();
        counts["records"] = json!(records);
        counts.to_string()
    };
    let captured = result(unsafe {
        gil_tuning_capture(schema, s(&counted.to_string()), s(&asked_text), &mut len)
    });
    let thresholds = calls[0]["result"]["thresholds"].to_string();
    let promised = result(unsafe {
        gil_tuning_promise(
            s(&captured.to_string()),
            s("team"),
            s(&thresholds),
            &mut len,
        )
    });
    let mut applied = ptr::null_mut();
    assert_eq!(
        unsafe { gil_tuning_apply(s(&promised.to_string()), schema, &mut applied) },
        GIL_OK
    );
    let applied_json = result(unsafe { gil_schema_json(applied, &mut len) });
    unsafe { gil_schema_free(applied) };
    let mut with_layers = ptr::null_mut();
    assert_eq!(
        unsafe { gil_schema_with_layers(schema, s("team"), s(&thresholds), &mut with_layers) },
        GIL_OK
    );
    let with_layers_json = result(unsafe { gil_schema_json(with_layers, &mut len) });
    unsafe { gil_schema_free(with_layers) };
    let stale = result(unsafe {
        gil_tuning_stale(
            s(&promised.to_string()),
            schema,
            s(&counts(CHOSEN * 11 / 10)),
            s(&asked_text),
            &mut len,
        )
    });
    let asked_other = json!({
        "target_precision": 0.85,
        "minimum_answered": 10,
        "counting": COUNTING,
        "uncounted_batches": ["bulk"],
        "rule": "pooled",
    });
    let stale_other = result(unsafe {
        gil_tuning_stale(
            s(&promised.to_string()),
            schema,
            s(&counts(CHOSEN)),
            s(&asked_other.to_string()),
            &mut len,
        )
    });
    let stale_attribute = result(unsafe {
        gil_tuning_stale(
            s(&promised.to_string()),
            schema,
            s(&emptied.to_string()),
            s(&asked_text),
            &mut len,
        )
    });
    assert_eq!(
        stale_attribute["attribute_settled"]["attribute"],
        json!("team")
    );
    calls.push(json!({
        "call": "tuning",
        "attribute": "team",
        "settled": CHOSEN,
        "counted": counted,
        "options": asked,
        "captured": versionless(captured),
        "promised": versionless(promised),
        "applied": applied_json,
        "with_layers": with_layers_json,
        "stale_at": CHOSEN * 11 / 10,
        "stale": stale,
        "options_other": asked_other,
        "stale_other": stale_other,
        "stale_attribute": stale_attribute,
    }));

    // Records of every shape: accepted, corrected, checked, entered with no answer, turned down with the answer in
    // view, settled over another suggestion with an answer in view, and a first check that kept the answer without
    // its layer (still an answered decision).
    let lines = [
        r#"{"id":"u1","settled_at":1,"values":{"team":"network"},"settlements":{"team":"Accept"},"suggested":{"team":"network"},"sources":{"team":"KeyMemory"},"promises":{"team":0.85}}"#,
        r#"{"id":"u2","settled_at":2,"values":{"team":"security"},"settlements":{"team":"Correct"},"suggested":{"team":"network"},"sources":{"team":"KeyMemory"},"promises":{"team":0.85}}"#,
        r#"{"id":"u3","settled_at":3,"values":{"team":"network"},"settlements":{"team":"Check"},"probabilities":{"team":0.25},"suggested":{"team":"network"},"sources":{"team":"SimilarRecord"}}"#,
        r#"{"id":"u4","settled_at":4,"values":{"team":"facilities"},"settlements":{"team":"Enter"}}"#,
        r#"{"id":"u5","settled_at":5,"values":{},"suggested":{"team":"network"},"sources":{"team":"KeyMemory"},"promises":{"team":0.85}}"#,
        r#"{"id":"u6","settled_at":6,"values":{"team":"x"},"settlements":{"team":"AcceptOther"},"suggested":{"team":"x"},"sources":{"team":"KeyMemory"},"promises":{"team":0.85}}"#,
        r#"{"id":"u7","settled_at":7,"values":{"team":"network"},"settlements":{"team":"Check"},"probabilities":{"team":0.1},"suggested":{"team":"network"}}"#,
    ]
    .join("\n");
    let mut kept = ptr::null_mut();
    assert_eq!(unsafe { gil_records_new(s(&lines), &mut kept) }, GIL_OK);
    let counts = result(unsafe { gil_usage(schema, kept, &mut len) });
    unsafe { gil_records_free(kept) };
    let records: Vec<Value> = lines
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    calls.push(json!({"call": "usage", "records": records, "result": counts}));

    unsafe {
        gil_records_free(settled);
        gil_schema_free(schema);
    }
    check_or_write(
        "selections.json",
        &(serde_json::to_string_pretty(&calls).unwrap() + "\n"),
    );
}
