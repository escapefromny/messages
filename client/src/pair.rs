//! Standalone `efny-messages pair` CLI subcommand powered by `grcs` (zero Go `messagesd`).

use std::io::{self, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

use anyhow::Context;
use grcs::GaiaPairingInput;

use crate::config::Config;
use crate::pair_cookies::{
    CapturedAuth, DEFAULT_SIGN_IN_URL, HelperConfig, load_botguard_spec, load_cookie_spec,
    parse_helper_output,
};

const PAIR_HELPER_PY: &str = include_str!("pair_helper.py");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PairCommand {
    Help,
    PrintBotGuardJs,
    Run(PairOptions),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PairOptions {
    pub cookies: Option<String>,
    pub botguard: Option<String>,
    pub data_dir: Option<PathBuf>,
    pub device_index: usize,
    pub all_cookies: bool,
}

impl PairCommand {
    pub fn parse(args: &[String]) -> anyhow::Result<Self> {
        let mut opts = PairOptions::default();
        let mut i = 0;
        while i < args.len() {
            let arg = args[i].as_str();
            match arg {
                "-h" | "--help" => return Ok(Self::Help),
                "--print-botguard-js" => return Ok(Self::PrintBotGuardJs),
                "--all-cookies" => opts.all_cookies = true,
                "--cookies" => {
                    opts.cookies = Some(next_value(args, &mut i, "--cookies")?);
                }
                "--botguard" => {
                    opts.botguard = Some(next_value(args, &mut i, "--botguard")?);
                }
                "--data-dir" => {
                    opts.data_dir = Some(PathBuf::from(next_value(args, &mut i, "--data-dir")?));
                }
                "--device-index" => {
                    let raw = next_value(args, &mut i, "--device-index")?;
                    opts.device_index = raw
                        .parse::<usize>()
                        .with_context(|| format!("invalid --device-index {raw:?}"))?;
                }
                _ if arg.starts_with("--cookies=") => {
                    opts.cookies = Some(inline_value(arg, "--cookies=")?);
                }
                _ if arg.starts_with("--botguard=") => {
                    opts.botguard = Some(inline_value(arg, "--botguard=")?);
                }
                _ if arg.starts_with("--data-dir=") => {
                    opts.data_dir = Some(PathBuf::from(inline_value(arg, "--data-dir=")?));
                }
                _ if arg.starts_with("--device-index=") => {
                    let raw = inline_value(arg, "--device-index=")?;
                    opts.device_index = raw
                        .parse::<usize>()
                        .with_context(|| format!("invalid --device-index {raw:?}"))?;
                }
                other => anyhow::bail!("unknown `pair` option {other:?}\n\n{}", usage_text()),
            }
            i += 1;
        }

        if opts.cookies.is_some() != opts.botguard.is_some() {
            anyhow::bail!(
                "manual pairing requires both `--cookies <file-or-header>` and `--botguard <token-or-file>`"
            );
        }

        Ok(Self::Run(opts))
    }
}

pub fn maybe_run_cli(args: &[String], cfg: &Config) -> Option<anyhow::Result<()>> {
    match args.first().map(String::as_str) {
        Some("pair") => Some(run_pair(&args[1..], cfg)),
        Some("-h" | "--help") => Some(write_line(&mut io::stdout(), &top_level_usage())),
        _ => None,
    }
}

pub fn run_pair(args: &[String], cfg: &Config) -> anyhow::Result<()> {
    match PairCommand::parse(args)? {
        PairCommand::Help => write_line(&mut io::stdout(), &usage_text()),
        PairCommand::PrintBotGuardJs => {
            write_line(&mut io::stdout(), grcs::Client::botguard_script())
        }
        PairCommand::Run(opts) => execute_pairing(opts, cfg),
    }
}

fn execute_pairing(opts: PairOptions, cfg: &Config) -> anyhow::Result<()> {
    let data_dir = match opts.data_dir.filter(|p| !p.as_os_str().is_empty()) {
        Some(dir) => dir,
        None => cfg.effective_data_dir()?,
    };

    let captured = match (&opts.cookies, &opts.botguard) {
        (Some(cookie_spec), Some(bg_spec)) => CapturedAuth {
            cookies: load_cookie_spec(cookie_spec, opts.all_cookies)?,
            botguard_token: load_botguard_spec(bg_spec)?,
        },
        _ => capture_via_webkit_helper()?,
    };

    let mut input = GaiaPairingInput::new(captured.cookies, captured.botguard_token);
    input.device_index = opts.device_index;
    input.validate().context("validate pairing credentials")?;

    let client = grcs::Client::open(grcs::Config::new(&data_dir))
        .with_context(|| format!("open grcs data directory {}", data_dir.display()))?;

    let session = client
        .pair_with_cookies(input)
        .context("start Google Messages Gaia pairing")?;

    write_line(
        &mut io::stdout(),
        &format_pairing_prompt(session.emoji(), &session.emoji_svg_url()),
    )?;

    let phone_id = session
        .wait_for_confirmation()
        .context("wait for phone pairing confirmation")?;

    write_line(
        &mut io::stdout(),
        &format!(
            "Paired successfully (phone ID: {phone_id}). Session stored in {}",
            data_dir.display()
        ),
    )
}

fn capture_via_webkit_helper() -> anyhow::Result<CapturedAuth> {
    let _ = writeln!(io::stderr(), "Opening Google Messages sign-in window...");
    let payload = serde_json::to_vec(&HelperConfig {
        url: DEFAULT_SIGN_IN_URL,
        botguard_js: grcs::Client::botguard_script(),
        required_cookies: GaiaPairingInput::REQUIRED_COOKIES,
    })
    .context("encode WebKit2GTK helper config")?;

    let mut child = Command::new("python3")
        .arg("-c")
        .arg(PAIR_HELPER_PY)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|err| {
            anyhow::anyhow!(
                "failed to launch python3 for WebKit2GTK pairing ({err}); install python3-gi and gir1.2-webkit2-4.1, or pass --cookies and --botguard"
            )
        })?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(&payload)
            .context("write config to pairing helper stdin")?;
    }

    let out = child
        .wait_with_output()
        .context("wait for WebKit2GTK pairing helper")?;

    match out.status.code() {
        Some(0) => parse_helper_output(&out.stdout),
        Some(2) => anyhow::bail!("sign-in window closed before completing login"),
        Some(3) => {
            let Err(err) = parse_helper_output(&out.stdout) else {
                anyhow::bail!("browser pairing helper exited with code 3");
            };
            Err(err)
        }
        _ => {
            if !out.stdout.iter().all(u8::is_ascii_whitespace) {
                let Err(err) = parse_helper_output(&out.stdout) else {
                    anyhow::bail!("browser pairing helper failed ({})", out.status);
                };
                return Err(err);
            }
            anyhow::bail!("browser pairing helper exited with {}", out.status)
        }
    }
}

pub fn format_pairing_prompt(emoji: &str, svg_url: &str) -> String {
    format!(
        "\nConfirm pairing on your phone by tapping this emoji:\n\n    {emoji}\n\nIf it looks ambiguous in your terminal:\n    {svg_url}\n\nWaiting for confirmation..."
    )
}

fn next_value(args: &[String], idx: &mut usize, flag: &str) -> anyhow::Result<String> {
    *idx += 1;
    let val = args
        .get(*idx)
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| anyhow::anyhow!("missing value for {flag}"))?;
    Ok(val.to_owned())
}

fn inline_value(arg: &str, prefix: &str) -> anyhow::Result<String> {
    let val = arg.strip_prefix(prefix).unwrap_or("").trim();
    if val.is_empty() {
        anyhow::bail!("missing value for {}", prefix.trim_end_matches('='));
    }
    Ok(val.to_owned())
}

fn write_line(out: &mut dyn Write, text: &str) -> anyhow::Result<()> {
    writeln!(out, "{text}")?;
    out.flush()?;
    Ok(())
}

fn top_level_usage() -> String {
    "Usage:\n  efny-messages               Launch the desktop client\n  efny-messages pair [FLAGS]  Pair Google Messages directly via grcs".to_owned()
}

fn usage_text() -> String {
    "Usage: efny-messages pair [OPTIONS]\n\nOptions:\n  --cookies <file-or-header>  Manual cookies (file path, `-` for stdin, JSON, curl, or Cookie header)\n  --botguard <token-or-file>  Manual BotGuard JSON payload or file path\n  --all-cookies               Forward all parsed cookies instead of standard Google session cookies\n  --data-dir <dir>            Override data directory for grcs.db\n  --device-index <n>          Select Android device index when multiple devices exist (default: 0)\n  --print-botguard-js         Print BotGuard extraction script for manual browser console use\n  -h, --help                  Show this help message".to_owned()
}
