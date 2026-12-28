//! Cookie, BotGuard token, and WebKit2GTK helper payload parsers for `efny-messages pair`.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

use anyhow::Context;
use grcs::GaiaPairingInput;
use serde::{Deserialize, Serialize};

pub const DEFAULT_SIGN_IN_URL: &str =
    "https://accounts.google.com/AccountChooser?continue=https://messages.google.com/web/config";

#[derive(Debug, Serialize)]
pub struct HelperConfig<'a> {
    pub url: &'a str,
    pub botguard_js: &'a str,
    pub required_cookies: &'a [&'a str],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedAuth {
    pub cookies: BTreeMap<String, String>,
    pub botguard_token: String,
}

#[derive(Deserialize)]
struct HelperOutput {
    #[serde(default)]
    cookies: BTreeMap<String, String>,
    #[serde(default)]
    botguard_token: String,
    #[serde(default)]
    error: String,
    #[serde(default)]
    unavailable: bool,
}

pub fn parse_helper_output(raw: &[u8]) -> anyhow::Result<CapturedAuth> {
    let trimmed = std::str::from_utf8(raw)
        .context("helper output was not UTF-8")?
        .trim();
    if trimmed.is_empty() {
        anyhow::bail!("browser pairing helper returned empty output");
    }
    let out: HelperOutput =
        serde_json::from_str(trimmed).context("decode browser pairing helper JSON")?;
    if out.unavailable {
        let detail = if out.error.is_empty() {
            "GTK3 / WebKit2 4.1 unavailable".to_owned()
        } else {
            out.error
        };
        anyhow::bail!(
            "browser pairing helper unavailable ({detail}); install python3-gi and gir1.2-webkit2-4.1, or pass --cookies and --botguard"
        );
    }
    if !out.error.is_empty() {
        anyhow::bail!("browser pairing failed: {}", out.error);
    }
    if out.cookies.is_empty() {
        anyhow::bail!("browser pairing helper returned no cookies");
    }
    if out.botguard_token.trim().is_empty() {
        anyhow::bail!("browser pairing helper returned no BotGuard token");
    }
    Ok(CapturedAuth {
        cookies: out.cookies,
        botguard_token: out.botguard_token,
    })
}

pub fn load_cookie_spec(spec: &str, keep_all: bool) -> anyhow::Result<BTreeMap<String, String>> {
    let raw = if spec == "-" {
        read_stdin("cookies")?
    } else if Path::new(spec).exists() {
        fs::read_to_string(spec).with_context(|| format!("read cookies file {spec}"))?
    } else if spec.trim_start().starts_with('{') || spec.contains('=') {
        spec.to_owned()
    } else {
        fs::read_to_string(spec).with_context(|| format!("read cookies file {spec}"))?
    };

    let parsed = parse_cookies(&raw)?;
    if keep_all {
        Ok(parsed)
    } else {
        Ok(filter_known_cookies(&parsed))
    }
}

pub fn load_botguard_spec(spec: &str) -> anyhow::Result<String> {
    let raw = if spec == "-" {
        read_stdin("botguard token")?
    } else if Path::new(spec).exists() {
        fs::read_to_string(spec).with_context(|| format!("read BotGuard file {spec}"))?
    } else if spec.trim_start().starts_with('{') {
        spec.to_owned()
    } else if spec.contains('/') || spec.contains('\\') || spec.ends_with(".json") {
        fs::read_to_string(spec).with_context(|| format!("read BotGuard file {spec}"))?
    } else {
        spec.to_owned()
    };

    let trimmed = raw.trim().to_owned();
    if trimmed.is_empty() {
        anyhow::bail!("BotGuard token input is empty");
    }
    Ok(trimmed)
}

pub fn parse_cookies(raw: &str) -> anyhow::Result<BTreeMap<String, String>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        anyhow::bail!("cookie input is empty");
    }
    if trimmed.starts_with('{') {
        let map: BTreeMap<String, String> =
            serde_json::from_str(trimmed).context("invalid JSON cookie map")?;
        return Ok(map
            .into_iter()
            .filter_map(|(k, v)| {
                let (kt, vt) = (k.trim(), v.trim());
                (!kt.is_empty() && !vt.is_empty()).then(|| (kt.to_owned(), vt.to_owned()))
            })
            .collect());
    }
    if let Some(curl_cookies) = extract_curl_cookie_arg(trimmed) {
        return Ok(parse_cookie_pairs(curl_cookies, ';'));
    }
    let body = strip_cookie_header_prefix(trimmed);
    let sep = if !body.contains(';') && body.contains('\n') {
        '\n'
    } else {
        ';'
    };
    Ok(parse_cookie_pairs(body, sep))
}

pub fn filter_known_cookies(cookies: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    cookies
        .iter()
        .filter(|(k, _)| {
            GaiaPairingInput::REQUIRED_COOKIES.contains(&k.as_str())
                || GaiaPairingInput::OPTIONAL_COOKIES.contains(&k.as_str())
        })
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn strip_cookie_header_prefix(s: &str) -> &str {
    if let Some(prefix) = s.get(..7)
        && prefix.eq_ignore_ascii_case("cookie:")
    {
        return s.get(7..).unwrap_or("").trim();
    }
    s
}

fn extract_curl_cookie_arg(s: &str) -> Option<&str> {
    let tokens = ["-H", "--header", "-b", "--cookie"];
    let mut rest = s;
    while !rest.is_empty() {
        let pos = tokens
            .iter()
            .filter_map(|t| rest.find(t).map(|idx| (idx, *t)))
            .min_by_key(|(idx, _)| *idx)?;
        let after_flag = rest.get(pos.0 + pos.1.len()..)?.trim_start();
        let quote = after_flag.chars().next()?;
        if matches!(quote, '\'' | '"') {
            let inner = after_flag.get(1..)?;
            if let Some(end) = inner.find(quote) {
                let candidate = &inner[..end];
                if matches!(pos.1, "-b" | "--cookie") {
                    return Some(candidate);
                }
                let stripped = strip_cookie_header_prefix(candidate.trim());
                if stripped.len() != candidate.trim().len() {
                    return Some(stripped);
                }
            }
        }
        rest = after_flag;
    }
    None
}

fn parse_cookie_pairs(s: &str, sep: char) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for part in s.split(sep) {
        let Some((k, v)) = part.trim().split_once('=') else {
            continue;
        };
        let (kt, vt) = (k.trim(), v.trim());
        if !kt.is_empty() && !vt.is_empty() {
            out.insert(kt.to_owned(), vt.to_owned());
        }
    }
    out
}

fn read_stdin(label: &str) -> anyhow::Result<String> {
    let mut buf = String::new();
    io::stdin()
        .read_to_string(&mut buf)
        .with_context(|| format!("read {label} from stdin"))?;
    Ok(buf)
}
