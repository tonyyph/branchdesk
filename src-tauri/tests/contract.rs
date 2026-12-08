//! IPC contract test: the serialized `open_sample` DTO must match the golden
//! file that the UI tests also use as their mocked response.
//! Regenerate deliberately with: UPDATE_GOLDEN=1 cargo test --test contract

use std::path::PathBuf;

use branchdesk_lib::commands::{app_version_dto, open_sample_dto};
use branchdesk_lib::sources::sample::SAMPLE_ID;

fn golden(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/golden")
        .join(name)
}

fn check_golden(name: &str, value: serde_json::Value) {
    let path = golden(name);
    let actual = serde_json::to_string_pretty(&value).unwrap() + "\n";
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &actual).unwrap();
        return;
    }
    let expected = std::fs::read_to_string(&path)
        .unwrap_or_else(|_| panic!("missing {path:?}; run with UPDATE_GOLDEN=1"));
    assert!(
        expected == actual,
        "{name} drifted from the golden contract. If intended, bump DTO_VERSION when the shape changed and regenerate with UPDATE_GOLDEN=1."
    );
}

#[test]
fn open_sample_v1_matches_golden() {
    let dto = open_sample_dto(SAMPLE_ID).unwrap();
    assert_eq!(dto.dto_version, 1);
    check_golden("open_sample.v1.json", serde_json::to_value(&dto).unwrap());
}

#[test]
fn app_version_v1_shape() {
    let v = serde_json::to_value(app_version_dto("Branchdesk", "0.1.0")).unwrap();
    let mut keys: Vec<_> = v.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "dto_version",
            "event_schema_version",
            "name",
            "tauri_version",
            "version"
        ]
    );
}

#[test]
fn compare_good_bad_v1_matches_golden() {
    let dto = branchdesk_lib::commands::compare_sample_dto(SAMPLE_ID, "good", "bad", None).unwrap();
    assert_eq!(dto.dto_version, 1);
    check_golden(
        "compare_good_bad.v1.json",
        serde_json::to_value(&dto).unwrap(),
    );
}
