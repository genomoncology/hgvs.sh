//! Inspect resolved settings, print the config path, or write a commented template.

use super::{
    Options, early_structured_stderr, offline, report, resolve_flag_or_env_format,
    resolve_settings, setting_exit_code, table::write_tsv_cells,
};
use clap::{Args, Subcommand};
use hgvs_sh::{
    ClientOptions, ErrorEnvelope, OutputFormat, ResolvedSettings, SettingOrigin, shown_path,
};
use serde::Serialize;
use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    num::NonZeroUsize,
    path::{Path, PathBuf},
    process::ExitCode,
};

const TEMPLATE: &str = "\
# hgvs configuration file
# Precedence: flag > shell session > environment > profile > file > default
# Uncomment and edit the settings you want to change.

# Service base URL (HGVS_URL). HTTPS, or HTTP on this computer.
# url = \"https://hgvs.sh\"

# Allow plain HTTP elsewhere (HGVS_ALLOW_INSECURE_HTTP). Others on the network can read what is sent.
# allow_insecure_http = false

# Reference assembly: GRCh38 or GRCh37 (HGVS_ASSEMBLY).
# assembly = \"GRCh38\"

# Maximum inputs per batch request (HGVS_BATCH_SIZE). Unset, a long job follows the service's limit.
# batch_size = 25
# parallel = 4

# Output format: text, json or tsv (HGVS_FORMAT).
# format = \"text\"

# Annotation reply field paths (HGVS_FIELDS).
# fields = [\"names\", \"clinvar\"]

# Additional attempts after a transient failure (HGVS_MAX_RETRIES).
# max_retries = 2

# Total request deadline in milliseconds, including retries (HGVS_TIMEOUT_MS).
# timeout_ms = 30000

# Default named profile from [profiles.<name>] below (HGVS_PROFILE).
# profile = \"clinvar\"

# [profiles.clinvar]
# url = \"https://hgvs.sh\"
# assembly = \"GRCh38\"
# batch_size = 25
# parallel = 4
# format = \"text\"
# fields = [\"clinvar\"]
# max_retries = 2
# timeout_ms = 30000
";

#[derive(Args)]
pub(super) struct ConfigCmd {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    /// Print each effective setting with its value and origin without contacting a service.
    #[command(after_help = offline::CONFIG_SHOW)]
    Show(ShowArgs),
    /// Print the configuration file path that would be read, even when it does not exist yet.
    #[command(after_help = offline::CONFIG_PATH)]
    Path,
    /// Write a commented template without overwriting. On Unix the file gets mode 0600 and a new folder gets 0700. Existing folders keep their permissions.
    #[command(after_help = offline::CONFIG_INIT)]
    Init,
}

#[derive(Args)]
struct ShowArgs {
    /// Reference assembly (HGVS_ASSEMBLY, default GRCh38).
    #[arg(long, value_parser = ["GRCh37", "GRCh38"])]
    assembly: Option<String>,
    /// Maximum inputs in one batch request (HGVS_BATCH_SIZE, default 25, or the service's limit in a long job).
    #[arg(long)]
    batch_size: Option<NonZeroUsize>,
    /// Reply field paths, such as names,clinvar (HGVS_FIELDS).
    #[arg(long, value_delimiter = ',')]
    fields: Option<Vec<String>>,
}

#[derive(Serialize)]
struct Entry<T: Serialize> {
    value: T,
    origin: SettingOrigin,
}

#[derive(Serialize)]
struct ShowReport<'a> {
    config: Entry<Option<String>>,
    profile: Entry<Option<&'a str>>,
    url: Entry<&'a str>,
    allow_insecure_http: Entry<bool>,
    assembly: Entry<&'a str>,
    batch_size: Entry<usize>,
    parallel: Entry<usize>,
    format: Entry<OutputFormat>,
    fields: Entry<&'a [String]>,
    max_retries: Entry<u32>,
    timeout_ms: Entry<u128>,
}

#[derive(Serialize)]
struct PathReport {
    path: String,
}

impl ConfigCmd {
    pub(super) fn run(
        self,
        cli: Options,
        flag_format: Option<OutputFormat>,
    ) -> io::Result<ExitCode> {
        match self.action {
            Action::Show(args) => run_show(cli, flag_format, args),
            Action::Path => run_path(&cli, flag_format),
            Action::Init => run_init(&cli, flag_format),
        }
    }
}

fn run_show(
    cli: Options,
    flag_format: Option<OutputFormat>,
    args: ShowArgs,
) -> io::Result<ExitCode> {
    let early = early_structured_stderr(flag_format);
    let options = ClientOptions {
        allow_insecure_http: cli.allows_insecure_http(),
        url: cli.url,
        config: cli.config,
        profile: cli.profile,
        assembly: args.assembly,
        fields: args.fields,
        batch_size: args.batch_size,
        parallel: cli.parallel,
        max_retries: cli.max_retries,
        timeout_ms: cli.timeout,
        api_key: None,
    };
    let resolved = match resolve_settings(
        &[(&options, SettingOrigin::Flag)],
        &[(flag_format, SettingOrigin::Flag)],
    ) {
        Ok(resolved) => resolved,
        Err(err) => return Ok(report(early, setting_exit_code(&err), &err.failure.body)),
    };
    let mut out = crate::terminal::out(resolved.format);
    match resolved.format {
        OutputFormat::Json => write_show_json(&mut out, &resolved)?,
        _ => write_settings(&mut out, &resolved, None)?,
    }
    out.flush()?;
    Ok(ExitCode::SUCCESS)
}

fn shown_url(resolved: &ResolvedSettings) -> &str {
    if resolved.build_client().is_ok() {
        &resolved.url
    } else {
        "<redacted>"
    }
}

fn write_show_json(out: &mut dyn Write, resolved: &ResolvedSettings) -> io::Result<()> {
    let payload = ShowReport {
        config: Entry {
            value: resolved
                .config
                .as_ref()
                .map(|path| path.display().to_string()),
            origin: resolved.config_origin,
        },
        profile: Entry {
            value: resolved.profile.as_deref(),
            origin: resolved.profile_origin,
        },
        url: Entry {
            value: shown_url(resolved),
            origin: resolved.url_origin,
        },
        allow_insecure_http: Entry {
            value: resolved.allow_insecure_http,
            origin: resolved.allow_insecure_http_origin,
        },
        assembly: Entry {
            value: &resolved.assembly,
            origin: resolved.assembly_origin,
        },
        parallel: Entry {
            value: resolved.parallel.get(),
            origin: resolved.parallel_origin,
        },
        batch_size: Entry {
            value: resolved.batch_size.get(),
            origin: resolved.batch_size_origin,
        },
        format: Entry {
            value: resolved.format,
            origin: resolved.format_origin,
        },
        fields: Entry {
            value: &resolved.fields,
            origin: resolved.fields_origin,
        },
        max_retries: Entry {
            value: resolved.retry.max_retries,
            origin: resolved.max_retries_origin,
        },
        timeout_ms: Entry {
            value: resolved.retry.timeout.as_millis(),
            origin: resolved.timeout_ms_origin,
        },
    };
    serde_json::to_writer(&mut *out, &payload).map_err(io::Error::other)?;
    writeln!(out)
}

/// Both displays put one value on each line. The shell puts the active settings first.
pub(super) fn write_settings(
    out: &mut dyn Write,
    r: &ResolvedSettings,
    verb: Option<(&str, SettingOrigin)>,
) -> io::Result<()> {
    let tsv = verb.is_none() && r.format == OutputFormat::Tsv;
    if tsv {
        write_tsv_cells(&["setting", "value", "origin"], out)?;
    }
    let mut show = |key: &str, value: &str, origin: SettingOrigin| {
        if tsv {
            write_tsv_cells(&[key, value, origin.as_str()], out)
        } else {
            let value = hgvs_sh::cells::sanitize(value);
            writeln!(out, "{key:<15} {value} ({origin})")
        }
    };
    let none = if tsv { "" } else { "none" };
    let path = r.config.as_ref().map(|p| p.to_string_lossy());
    let source = [
        ("config", path.as_deref().unwrap_or(none), r.config_origin),
        (
            "profile",
            r.profile.as_deref().unwrap_or(none),
            r.profile_origin,
        ),
    ];
    if verb.is_none() {
        for (key, value, origin) in source {
            show(key, value, origin)?;
        }
    }
    show("url", shown_url(r), r.url_origin)?;
    show(
        "allow_insecure_http",
        &r.allow_insecure_http.to_string(),
        r.allow_insecure_http_origin,
    )?;
    show("assembly", &r.assembly, r.assembly_origin)?;
    show("batch_size", &r.batch_size.to_string(), r.batch_size_origin)?;
    show("parallel", &r.parallel.to_string(), r.parallel_origin)?;
    if let Some((name, origin)) = verb {
        show("verb", name, origin)?;
    }
    show("format", &r.format.to_string(), r.format_origin)?;
    if verb.is_some() {
        for (key, value, origin) in source {
            show(key, value, origin)?;
        }
    }
    show(
        "fields",
        &r.fields.join(if tsv { "|" } else { "," }),
        r.fields_origin,
    )?;
    show(
        "max_retries",
        &r.retry.max_retries.to_string(),
        r.max_retries_origin,
    )?;
    show(
        "timeout_ms",
        &r.retry.timeout.as_millis().to_string(),
        r.timeout_ms_origin,
    )
}

fn target_path(cli: &Options, structured: bool) -> Result<PathBuf, ExitCode> {
    ClientOptions::config_path(cli.config.as_deref())
        .map(|(path, _)| path)
        .ok_or_else(|| {
            report(
                structured,
                5,
                &ErrorEnvelope::new(
                    "invalid_config",
                    if cfg!(windows) {
                        "Cannot locate the configuration file path. Pass --config, or set HGVS_CONFIG, XDG_CONFIG_HOME or APPDATA to an absolute path."
                    } else {
                        "Cannot locate the configuration file path. Pass --config, or set HGVS_CONFIG, XDG_CONFIG_HOME or HOME to an absolute path."
                    },
                ),
            )
        })
}

fn write_path(format: OutputFormat, path: &Path) -> io::Result<()> {
    let mut out = crate::terminal::out(format);
    match format {
        OutputFormat::Json => {
            let payload = PathReport {
                path: path.display().to_string(),
            };
            serde_json::to_writer(&mut out, &payload).map_err(io::Error::other)?;
            writeln!(out)?;
        }
        OutputFormat::Tsv => {
            write_tsv_cells(&["path"], &mut out)?;
            let rendered = path.display().to_string();
            write_tsv_cells(&[&rendered], &mut out)?;
        }
        OutputFormat::Text => writeln!(out, "{}", shown_path(path))?,
    }
    out.flush()
}

fn run_path(cli: &Options, flag_format: Option<OutputFormat>) -> io::Result<ExitCode> {
    let format = match resolve_flag_or_env_format(flag_format) {
        Ok(format) => format,
        Err(body) => return Ok(report(false, 5, &body)),
    };
    let structured = matches!(format, OutputFormat::Json | OutputFormat::Tsv);
    let path = match target_path(cli, structured) {
        Ok(path) => path,
        Err(code) => return Ok(code),
    };
    write_path(format, &path)?;
    Ok(ExitCode::SUCCESS)
}

fn run_init(cli: &Options, flag_format: Option<OutputFormat>) -> io::Result<ExitCode> {
    let format = match resolve_flag_or_env_format(flag_format) {
        Ok(format) => format,
        Err(body) => return Ok(report(false, 5, &body)),
    };
    let structured = matches!(format, OutputFormat::Json | OutputFormat::Tsv);
    let path = match target_path(cli, structured) {
        Ok(path) => path,
        Err(code) => return Ok(code),
    };
    #[cfg(windows)]
    if let Err(err) = hgvs_sh::disk_path(&path) {
        return Ok(report(
            structured,
            5,
            &ErrorEnvelope::new("io_error", &err.to_string()),
        ));
    }
    if let Some(dir) = path.parent().filter(|p| !p.as_os_str().is_empty())
        && let Err(err) = ensure_private_dir(dir)
    {
        return Ok(report(
            structured,
            5,
            &ErrorEnvelope::new(
                "io_error",
                &format!("Cannot create configuration directory: {err}"),
            ),
        ));
    }
    match write_new_private_file(&path, TEMPLATE.as_bytes()) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
            return Ok(report(
                structured,
                5,
                &ErrorEnvelope::new(
                    "invalid_config",
                    &format!(
                        "Configuration file '{}' already exists. Edit or remove it instead of running 'hgvs config init'.",
                        shown_path(&path)
                    ),
                ),
            ));
        }
        Err(err) => {
            return Ok(report(
                structured,
                5,
                &ErrorEnvelope::new(
                    "io_error",
                    &format!("Cannot write configuration file: {err}"),
                ),
            ));
        }
    }
    write_path(format, &path)?;
    Ok(ExitCode::SUCCESS)
}

#[cfg(unix)]
fn open_new_private_file(path: &Path) -> io::Result<fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

// Protect the empty file before writing. Pass the path as data, never as PowerShell source.
#[cfg(windows)]
pub(super) fn protect(path: &Path) -> io::Result<()> {
    let system =
        std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("Missing SystemRoot"))?;
    let shell = PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
    let result = std::process::Command::new(shell)
        .env("HGVS_PRIVATE_PATH", std::path::absolute(path)?)
        .args(["-NoProfile", "-NonInteractive", "-Command", r#"
$ErrorActionPreference = 'Stop'
$user = [Security.Principal.WindowsIdentity]::GetCurrent().User
$acl = New-Object Security.AccessControl.FileSecurity
$acl.SetAccessRuleProtection($true, $false)
$acl.AddAccessRule([Security.AccessControl.FileSystemAccessRule]::new($user,'FullControl','Allow'))
[IO.File]::SetAccessControl($env:HGVS_PRIVATE_PATH, $acl)
$actual = [IO.File]::GetAccessControl($env:HGVS_PRIVATE_PATH)
$rules = $actual.GetAccessRules($true, $true, [Security.Principal.SecurityIdentifier])
if (!$actual.AreAccessRulesProtected -or $rules.Count -ne 1 -or $rules[0].IdentityReference -ne $user) { exit 1 }
"#])
        .output()?;
    if result.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(
            "Cannot make this file private. Choose a folder in your Windows profile.",
        ))
    }
}

#[cfg(not(unix))]
fn open_new_private_file(path: &Path) -> io::Result<fs::File> {
    let mut options = OpenOptions::new();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    options.write(true).create_new(true).open(path)
}

fn write_new_private_file(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = open_new_private_file(path)?;
    let result = (|| {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(fs::Permissions::from_mode(0o600))?;
        }
        #[cfg(windows)]
        protect(path)?;
        file.write_all(bytes)?;
        file.flush()
    })();
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(path);
    }
    result
}

#[cfg(unix)]
fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    if let Some(parent) = dir.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    if !dir.exists() {
        fs::DirBuilder::new().mode(0o700).create(dir)?;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn ensure_private_dir(dir: &Path) -> io::Result<()> {
    fs::create_dir_all(dir)
}

#[cfg(test)]
#[test]
fn config_show_writers_replace_hostile_urls_with_fixed_word() {
    let pw = "SecretPass7c3d";
    let half_a = "SecretP";
    let half_b = "Pass7c3d";
    let secrets = [pw, half_a, half_b, "user:"];
    let mut resolved = ClientOptions {
        url: Some("http://127.0.0.1:1".to_owned()),
        ..ClientOptions::default()
    }
    .resolve()
    .unwrap();
    for bad in [
        format!("https://user:{pw}?rest@host"),
        format!("https://user:{pw}#rest@host"),
        format!("https://user:{half_a}/{half_b}@host"),
        format!("https://user:{pw}"),
        format!("user:{pw}@host"),
        format!("https://example.com/{pw}@host"),
    ] {
        resolved.url = bad.clone();
        resolved.format = OutputFormat::Text;
        let mut text = Vec::new();
        write_settings(&mut text, &resolved, None).unwrap();
        let text = String::from_utf8(text).unwrap();
        resolved.format = OutputFormat::Tsv;
        let mut tsv = Vec::new();
        write_settings(&mut tsv, &resolved, None).unwrap();
        let tsv = String::from_utf8(tsv).unwrap();
        let mut json_buf = Vec::new();
        write_show_json(&mut json_buf, &resolved).unwrap();
        let json = String::from_utf8(json_buf).unwrap();
        for (kind, out) in [("text", text), ("tsv", tsv), ("json", json)] {
            assert!(
                out.contains("<redacted>"),
                "{kind} must replace {bad} with <redacted>: {out}"
            );
            for secret in secrets {
                assert!(
                    !out.contains(secret),
                    "{kind} leaked {secret:?} for {bad}: {out}"
                );
            }
        }
    }
}
