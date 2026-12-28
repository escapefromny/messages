//! Unit tests for `efny-messages pair` flag parsing, cookie specs, BotGuard specs, and helper output.

use std::fs;
use std::path::PathBuf;

use crate::config::Config;
use crate::pair::{PairCommand, PairOptions, format_pairing_prompt, maybe_run_cli};
use crate::pair_cookies::{load_botguard_spec, load_cookie_spec, parse_cookies, parse_helper_output};

fn args(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn parses_default_webkit_mode() {
    let cmd = PairCommand::parse(&args(&[])).unwrap();
    assert_eq!(cmd, PairCommand::Run(PairOptions::default()));
}

#[test]
fn parses_manual_flags_split_and_inline() {
    let split = PairCommand::parse(&args(&[
        "--cookies",
        "SID=1; HSID=2",
        "--botguard",
        "{\"token\":\"t\",\"salt\":\"s\"}",
        "--data-dir",
        "/tmp/test-grcs",
        "--device-index",
        "2",
        "--all-cookies",
    ]))
    .unwrap();
    assert_eq!(
        split,
        PairCommand::Run(PairOptions {
            cookies: Some("SID=1; HSID=2".to_owned()),
            botguard: Some("{\"token\":\"t\",\"salt\":\"s\"}".to_owned()),
            data_dir: Some(PathBuf::from("/tmp/test-grcs")),
            device_index: 2,
            all_cookies: true,
        })
    );

    let inline = PairCommand::parse(&args(&[
        "--cookies=/tmp/cookies.json",
        "--botguard=/tmp/bg.json",
        "--data-dir=/tmp/d2",
        "--device-index=1",
    ]))
    .unwrap();
    assert_eq!(
        inline,
        PairCommand::Run(PairOptions {
            cookies: Some("/tmp/cookies.json".to_owned()),
            botguard: Some("/tmp/bg.json".to_owned()),
            data_dir: Some(PathBuf::from("/tmp/d2")),
            device_index: 1,
            all_cookies: false,
        })
    );
}

#[test]
fn parses_help_and_botguard_js_and_rejects_partial_manual_flags() {
    assert_eq!(PairCommand::parse(&args(&["--help"])).unwrap(), PairCommand::Help);
    assert_eq!(PairCommand::parse(&args(&["-h"])).unwrap(), PairCommand::Help);
    assert_eq!(
        PairCommand::parse(&args(&["--print-botguard-js"])).unwrap(),
        PairCommand::PrintBotGuardJs
    );

    assert!(PairCommand::parse(&args(&["--cookies", "SID=1"])).is_err());
    assert!(PairCommand::parse(&args(&["--botguard", "{\"token\":\"a\"}"])).is_err());
    assert!(PairCommand::parse(&args(&["--bogus"])).is_err());

    // Verify GUI launch args return None from maybe_run_cli without side effects:
    let cfg = Config::default();
    assert!(maybe_run_cli(&args(&[]), &cfg).is_none());
}

#[test]
fn loads_cookies_and_botguard_from_files_headers_curl_and_json() {
    let dir = tempfile::tempdir().unwrap();
    let cookie_file = dir.path().join("cookies.json");
    fs::write(
        &cookie_file,
        r#"{"SID":"s","HSID":"h","OSID":"o","SSID":"ss","APISID":"a","SAPISID":"sa","EXTRA":"ignored"}"#,
    )
    .unwrap();

    let filtered = load_cookie_spec(&cookie_file.to_string_lossy(), false).unwrap();
    assert_eq!(filtered.get("SID").map(String::as_str), Some("s"));
    assert!(!filtered.contains_key("EXTRA"));

    let unfiltered = load_cookie_spec(&cookie_file.to_string_lossy(), true).unwrap();
    assert_eq!(unfiltered.get("EXTRA").map(String::as_str), Some("ignored"));

    let header_parsed = load_cookie_spec(
        "Cookie: SID=1; HSID=2; OSID=3; SSID=4; APISID=5; SAPISID=6; __Secure-1PSIDTS=7; _ga=x",
        false,
    )
    .unwrap();
    assert_eq!(header_parsed.len(), 7);
    assert!(!header_parsed.contains_key("_ga"));

    let curl_parsed = parse_cookies(
        "curl 'https://messages.google.com/web/config' -H 'Cookie: SID=c1; HSID=c2'",
    )
    .unwrap();
    assert_eq!(curl_parsed.get("SID").map(String::as_str), Some("c1"));
    assert_eq!(curl_parsed.get("HSID").map(String::as_str), Some("c2"));

    let lines_parsed = parse_cookies("SID=l1\nHSID=l2\n").unwrap();
    assert_eq!(lines_parsed.get("SID").map(String::as_str), Some("l1"));

    let bg_file = dir.path().join("bg.json");
    fs::write(&bg_file, "  {\"token\":\"tok\",\"salt\":\"slt\"} \n").unwrap();
    assert_eq!(
        load_botguard_spec(&bg_file.to_string_lossy()).unwrap(),
        "{\"token\":\"tok\",\"salt\":\"slt\"}"
    );
    assert_eq!(
        load_botguard_spec("{\"botguard_token\":\"inner\"}").unwrap(),
        "{\"botguard_token\":\"inner\"}"
    );
}

#[test]
fn parses_webkit_helper_output_and_formats_prompt() {
    let ok_json = br#"{"cookies":{"SID":"1"},"botguard_token":"{\"token\":\"t\"}"}"#;
    let auth = parse_helper_output(ok_json).unwrap();
    assert_eq!(auth.cookies.get("SID").map(String::as_str), Some("1"));
    assert_eq!(auth.botguard_token, "{\"token\":\"t\"}");

    let unavail = br#"{"error":"no gi","unavailable":true}"#;
    assert!(
        parse_helper_output(unavail)
            .unwrap_err()
            .to_string()
            .contains("python3-gi")
    );

    let prompt = format_pairing_prompt("🚀", "https://fonts.gstatic.com/s/e/notoemoji/latest/1f680/emoji.svg");
    assert!(prompt.contains("🚀"));
    assert!(prompt.contains("https://fonts.gstatic.com/s/e/notoemoji/latest/1f680/emoji.svg"));
}
