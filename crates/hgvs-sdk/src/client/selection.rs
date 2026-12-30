//! Unified settings resolution for the CLI, interactive prompt, Rust SDK and language bindings.

use super::{Client, ClientDefaults, Failure, RetryPolicy};
use crate::{
    Transcripts,
    core::{VALID_FIELDS, defaults, shown_path, words::nearest_match},
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    env, fmt, fs, io,
    num::{NonZeroU32, NonZeroUsize},
    path::{Path, PathBuf},
    time::Duration,
};

pub(super) const DEFAULT_URL: &str = "https://hgvs.sh";
/// What is wrong with an `http://` address that isn't on this computer.
pub(super) const PLAIN_HTTP: &str = "uses plain HTTP, which others on the network can read. Use HTTPS, or set allow_insecure_http (--allow-insecure-http or HGVS_ALLOW_INSECURE_HTTP) to allow it.";
const URL_RULE: &str =
    "must be an HTTPS base URL or HTTP on loopback, without credentials, query or fragment.";
pub(super) const DEFAULT_PARALLEL: usize = 4;
pub(super) const MAX_PARALLEL: usize = 64;
pub(super) const DEFAULT_BATCH_SIZE: usize = crate::limits::FIRST_BATCH;

const TOP_LEVEL_KEYS: &str = "url, allow_insecure_http, assembly, batch_size, parallel, format, profile, profiles, fields, max_retries, timeout_ms";
const PROFILE_KEYS: &str = "url, allow_insecure_http, assembly, batch_size, parallel, format, fields, max_retries, timeout_ms";

/// Output format for CLI and prompt commands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputFormat {
    /// Concise human-readable text.
    #[default]
    Text,
    /// One JSON object per line.
    Json,
    /// Tab-separated columns with a fixed header.
    Tsv,
}

impl OutputFormat {
    /// Lowercase format name used in configuration, environment variables and flags.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Json => "json",
            Self::Tsv => "tsv",
        }
    }
}

impl fmt::Display for OutputFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for OutputFormat {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "text" => Ok(Self::Text),
            "json" => Ok(Self::Json),
            "tsv" => Ok(Self::Tsv),
            _ => Err("invalid output format"),
        }
    }
}

/// Where a resolved setting came from, in priority order from highest to lowest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum SettingOrigin {
    /// Passed as a command-line flag or explicit SDK argument.
    Flag,
    /// Set interactively in the prompt session.
    Session,
    /// Read from an HGVS environment variable.
    Environment,
    /// Defined by the active named profile in the configuration file.
    Profile,
    /// Defined at the top level of the configuration file.
    File,
    /// Built-in default.
    Default,
}

impl SettingOrigin {
    /// Lowercase origin name used in `hgvs config show` and prompt `:show`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::Session => "session",
            Self::Environment => "environment",
            Self::Profile => "profile",
            Self::File => "file",
            Self::Default => "default",
        }
    }
}

impl fmt::Display for SettingOrigin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Explicit overrides for constructing a configured [`Client`] and its default options.
#[derive(Clone, Default)]
pub struct ClientOptions {
    /// Service base URL. Overrides `HGVS_URL`, profile, config file and default.
    pub url: Option<String>,
    /// Allow a plain `http://` address that isn't on this computer. Off by default, because
    /// others on the network can read what is sent. An API key is never sent that way.
    pub allow_insecure_http: Option<bool>,
    /// Explicit TOML file. Overrides `HGVS_CONFIG` and XDG discovery.
    pub config: Option<PathBuf>,
    /// Named profile in the TOML file. Overrides `HGVS_PROFILE` and file default.
    pub profile: Option<String>,
    /// Default reference assembly (`GRCh38` or `GRCh37`).
    pub assembly: Option<String>,
    /// Default annotation field paths (for example `["names", "clinvar"]`).
    pub fields: Option<Vec<String>>,
    /// Maximum inputs per batch request. By default, 25 and then the service's own limit.
    pub batch_size: Option<NonZeroUsize>,
    /// Concurrent batch requests per call (1 to 64). By default up to 4, or 2 when they are large.
    pub parallel: Option<NonZeroUsize>,
    /// Maximum additional attempts after a transient failure.
    pub max_retries: Option<u32>,
    /// Total time for one request or batch chunk in milliseconds.
    pub timeout_ms: Option<NonZeroU32>,
    /// Optional API key (currently rejected when nonempty, matching anonymous CLI builds).
    pub api_key: Option<String>,
}

impl fmt::Debug for ClientOptions {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let url = self.url.as_deref().map(super::redacted_url);
        let api_key = if self.api_key.as_deref().is_some_and(|key| !key.is_empty()) {
            "set"
        } else {
            "not set"
        };
        f.debug_struct("ClientOptions")
            .field("url", &url)
            .field("allow_insecure_http", &self.allow_insecure_http)
            .field("config", &self.config)
            .field("profile", &self.profile)
            .field("assembly", &self.assembly)
            .field("fields", &self.fields)
            .field("batch_size", &self.batch_size)
            .field("parallel", &self.parallel)
            .field("max_retries", &self.max_retries)
            .field("timeout_ms", &self.timeout_ms)
            .field("api_key", &api_key)
            .finish()
    }
}

/// Resolved client settings and the origin of every setting.
#[derive(Clone)]
pub struct ResolvedSettings {
    /// Loaded configuration file path, if any.
    pub config: Option<PathBuf>,
    /// Where the configuration file choice came from.
    pub config_origin: SettingOrigin,
    /// Active profile name, if any.
    pub profile: Option<String>,
    /// Where the active profile choice came from.
    pub profile_origin: SettingOrigin,
    /// Validated service base URL without trailing slashes.
    pub url: String,
    /// Where `url` came from.
    pub url_origin: SettingOrigin,
    /// Whether a plain `http://` address that isn't on this computer is allowed.
    pub allow_insecure_http: bool,
    /// Where `allow_insecure_http` came from.
    pub allow_insecure_http_origin: SettingOrigin,
    /// Effective default assembly (`GRCh38` or `GRCh37`).
    pub assembly: String,
    /// Where `assembly` came from.
    pub assembly_origin: SettingOrigin,
    /// Effective annotation field paths.
    pub fields: Vec<String>,
    /// Where `fields` came from.
    pub fields_origin: SettingOrigin,
    /// Maximum inputs per batch chunk.
    pub batch_size: NonZeroUsize,
    /// Where `batch_size` came from.
    pub batch_size_origin: SettingOrigin,
    /// Concurrent batch requests per call.
    pub parallel: NonZeroUsize,
    /// Where the concurrency limit came from.
    pub parallel_origin: SettingOrigin,
    /// Effective CLI/prompt output format.
    pub format: OutputFormat,
    /// Where `format` came from.
    pub format_origin: SettingOrigin,
    /// Effective retry and timeout policy.
    pub retry: RetryPolicy,
    /// Where `max_retries` came from.
    pub max_retries_origin: SettingOrigin,
    /// Where `timeout_ms` came from.
    pub timeout_ms_origin: SettingOrigin,
}

impl fmt::Debug for ResolvedSettings {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ResolvedSettings")
            .field("config", &self.config)
            .field("config_origin", &self.config_origin)
            .field("profile", &self.profile)
            .field("profile_origin", &self.profile_origin)
            .field("url", &super::redacted_url(&self.url))
            .field("url_origin", &self.url_origin)
            .field("allow_insecure_http", &self.allow_insecure_http)
            .field(
                "allow_insecure_http_origin",
                &self.allow_insecure_http_origin,
            )
            .field("assembly", &self.assembly)
            .field("assembly_origin", &self.assembly_origin)
            .field("fields", &self.fields)
            .field("fields_origin", &self.fields_origin)
            .field("batch_size", &self.batch_size)
            .field("batch_size_origin", &self.batch_size_origin)
            .field("parallel", &self.parallel)
            .field("parallel_origin", &self.parallel_origin)
            .field("format", &self.format)
            .field("format_origin", &self.format_origin)
            .field("retry", &self.retry)
            .field("max_retries_origin", &self.max_retries_origin)
            .field("timeout_ms_origin", &self.timeout_ms_origin)
            .finish()
    }
}

#[derive(Default)]
struct ConfigFile {
    url: Option<String>,
    allow_insecure_http: Option<bool>,
    assembly: Option<String>,
    batch_size: Option<NonZeroUsize>,
    parallel: Option<NonZeroUsize>,
    format: Option<OutputFormat>,
    profile: Option<String>,
    profiles: BTreeMap<String, ProfileFile>,
    fields: Option<Vec<String>>,
    max_retries: Option<u32>,
    timeout_ms: Option<NonZeroU32>,
}

#[derive(Default)]
struct ProfileFile {
    url: Option<String>,
    allow_insecure_http: Option<bool>,
    assembly: Option<String>,
    batch_size: Option<NonZeroUsize>,
    parallel: Option<NonZeroUsize>,
    format: Option<OutputFormat>,
    fields: Option<Vec<String>>,
    max_retries: Option<u32>,
    timeout_ms: Option<NonZeroU32>,
}

/// Configuration failure with the origin of the invalid setting value, when known.
#[derive(Debug)]
pub struct SettingFailure {
    /// Underlying SDK failure (`invalid_config`, `invalid_url`, or `unsupported_config`).
    pub failure: Failure,
    /// Setting origin when the error came from an invalid value rather than local I/O.
    pub origin: Option<SettingOrigin>,
}

impl SettingFailure {
    fn new(failure: Failure) -> Self {
        Self {
            failure,
            origin: None,
        }
    }

    fn at(failure: Failure, origin: SettingOrigin) -> Self {
        Self {
            failure,
            origin: Some(origin),
        }
    }
}

impl From<Failure> for SettingFailure {
    fn from(failure: Failure) -> Self {
        Self::new(failure)
    }
}

fn invalid(message: &str) -> Failure {
    Failure::local("invalid_config", message)
}

fn sanitize_display(raw: &str) -> String {
    raw.chars()
        .take(128)
        .map(|ch| {
            if crate::core::words::is_harmful(ch) {
                ' '
            } else {
                ch
            }
        })
        .collect()
}

fn line_and_column(contents: &str, byte_offset: usize) -> (usize, usize) {
    let mut line = 1usize;
    let mut col = 1usize;
    for (idx, ch) in contents.char_indices() {
        if idx >= byte_offset {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 1;
        } else if ch != '\r' {
            col += 1;
        }
    }
    (line, col)
}

fn origin_noun(origin: SettingOrigin, key: &str, env_var: &str, capitalize: bool) -> String {
    let the = if capitalize { "The" } else { "the" };
    match origin {
        SettingOrigin::Flag => format!("{the} {key} given"),
        SettingOrigin::Session => format!("{the} session's {key}"),
        SettingOrigin::Environment => env_var.to_owned(),
        SettingOrigin::Profile => format!("{the} profile's {key}"),
        SettingOrigin::File => format!("{the} file's {key}"),
        SettingOrigin::Default => format!("{the} default {key}"),
    }
}

fn sanitize_key(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.' | '-'))
        .take(96)
        .collect();
    if cleaned.is_empty() {
        "(invalid)".into()
    } else {
        cleaned
    }
}

fn unknown_key_error(key: &str, container: &str, allowed: &str) -> Failure {
    let name = sanitize_key(key);
    invalid(&format!(
        "Unknown key '{name}' in {container}. Allowed keys are {allowed}."
    ))
}

fn discover() -> Option<PathBuf> {
    let absolute = |name| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let home = absolute("XDG_CONFIG_HOME").or_else(|| {
        if cfg!(windows) {
            absolute("APPDATA")
        } else {
            absolute("HOME").map(|home| home.join(".config"))
        }
    })?;
    Some(home.join("hgvs/config.toml"))
}

fn check_assembly(
    assembly: &str,
    location: &str,
    origin: SettingOrigin,
) -> Result<(), SettingFailure> {
    if matches!(assembly, "GRCh38" | "GRCh37") {
        Ok(())
    } else {
        Err(SettingFailure::at(
            invalid(&format!("{location} must be GRCh38 or GRCh37.")),
            origin,
        ))
    }
}

fn check_url(
    url: &str,
    origin: SettingOrigin,
    allow_insecure_http: bool,
) -> Result<String, SettingFailure> {
    Client::for_base(url, allow_insecure_http).map_err(|_| {
        let loc = origin_noun(origin, "url", "HGVS_URL", true);
        let only_insecure = Client::for_base(url, true).is_ok();
        let reason = if only_insecure { PLAIN_HTTP } else { URL_RULE };
        SettingFailure::at(
            Failure::local("invalid_url", &format!("{loc} {reason}")),
            origin,
        )
    })?;
    Ok(url.trim_end_matches('/').to_owned())
}

fn check_fields(
    fields: &[String],
    location: &str,
    origin: SettingOrigin,
) -> Result<(), SettingFailure> {
    if fields.is_empty() {
        return Err(SettingFailure::at(
            invalid(&format!(
                "Empty field list in {location}. Choose from {}.",
                VALID_FIELDS.join(", ")
            )),
            origin,
        ));
    }
    let mut seen = BTreeSet::new();
    for field in fields {
        if field.is_empty() {
            return Err(SettingFailure::at(
                invalid(&format!(
                    "Empty field name in {location}. Choose from {}.",
                    VALID_FIELDS.join(", ")
                )),
                origin,
            ));
        }
        if !seen.insert(field.as_str()) {
            let shown = sanitize_display(field);
            return Err(SettingFailure::at(
                invalid(&format!(
                    "Duplicate field '{shown}' in {location}. List each field once."
                )),
                origin,
            ));
        }
    }
    Ok(())
}

impl Client {
    /// Check unfamiliar paths against the same reply that sizes long lists.
    pub(super) fn check_paths(&self, fields: &[String], location: &str) -> Result<(), Failure> {
        let wanted: Vec<_> = fields
            .iter()
            .map(String::as_str)
            .filter(|field| !VALID_FIELDS.contains(field))
            .collect();
        if wanted.is_empty() {
            return Ok(());
        }
        let discovery = self.discovery(&wanted)?;
        let reported = &discovery.fields;
        for field in wanted {
            if reported.iter().any(|path| path == field) {
                continue;
            }
            let paths: Vec<_> = reported.iter().map(String::as_str).collect();
            let choices = if paths.is_empty() {
                VALID_FIELDS
            } else {
                &paths
            };
            let shown = sanitize_display(field);
            let suggestion = nearest_match(&shown, choices)
                .map(|path| format!(" Did you mean '{path}'?"))
                .unwrap_or_default();
            return Err(invalid(&format!(
                "Unknown field '{shown}' in {location}.{suggestion} Choose from {}.",
                choices.join(", ")
            )));
        }
        Ok(())
    }
}

pub(super) fn check_assembly_arg(assembly: &str) -> Result<(), Failure> {
    check_assembly(assembly, "The assembly argument", SettingOrigin::Flag)
        .map_err(|err| err.failure)
}

pub(super) fn check_fields_arg(fields: &[String]) -> Result<(), Failure> {
    check_fields(fields, "the fields argument", SettingOrigin::Flag).map_err(|err| err.failure)
}

/// The fields that a call or the settings chose, or none if nobody did.
pub(super) fn chosen_fields(
    settings: Option<&Vec<String>>,
    fields: Option<Vec<String>>,
) -> Result<Option<Vec<String>>, Failure> {
    if let Some(fields) = &fields {
        check_fields_arg(fields)?;
    }
    Ok(fields.or_else(|| settings.cloned()))
}

pub(super) fn check_transcripts_arg(transcripts: &Transcripts) -> Result<(), Failure> {
    transcripts.check().map_err(invalid)
}

fn expect_toml_string(value: toml::Value, code: &str, message: &str) -> Result<String, Failure> {
    match value {
        toml::Value::String(text) => Ok(text),
        _ => Err(Failure::local(code, message)),
    }
}

fn parse_toml_format(value: toml::Value, origin: SettingOrigin) -> Result<OutputFormat, Failure> {
    let loc = origin_noun(origin, "format", "HGVS_FORMAT", true);
    let message = format!("{loc} must be text, json or tsv.");
    let text = expect_toml_string(value, "invalid_config", &message)?;
    text.parse().map_err(|_| invalid(&message))
}

pub(super) fn check_parallel(
    value: NonZeroUsize,
    origin: SettingOrigin,
) -> Result<(), SettingFailure> {
    if value.get() > MAX_PARALLEL {
        let loc = origin_noun(origin, "parallel", "HGVS_PARALLEL", true);
        return Err(SettingFailure::at(
            invalid(&format!("{loc} must be a whole number from 1 to 64.")),
            origin,
        ));
    }
    Ok(())
}

fn parse_toml_size(
    key: &str,
    value: toml::Value,
    origin: SettingOrigin,
) -> Result<NonZeroUsize, Failure> {
    let loc = origin_noun(origin, key, &format!("HGVS_{}", key.to_uppercase()), true);
    let message = format!("{loc} must be a positive whole number (1 or greater).");
    match value {
        toml::Value::Integer(n) => usize::try_from(n)
            .ok()
            .and_then(NonZeroUsize::new)
            .ok_or_else(|| invalid(&message)),
        _ => Err(invalid(&message)),
    }
}

fn parse_toml_allow_insecure_http(
    value: &toml::Value,
    origin: SettingOrigin,
) -> Result<bool, Failure> {
    value.as_bool().ok_or_else(|| {
        let loc = origin_noun(
            origin,
            "allow_insecure_http",
            "HGVS_ALLOW_INSECURE_HTTP",
            true,
        );
        invalid(&format!("{loc} must be true or false."))
    })
}

fn parse_toml_max_retries(value: toml::Value, origin: SettingOrigin) -> Result<u32, Failure> {
    let loc = origin_noun(origin, "max_retries", "HGVS_MAX_RETRIES", true);
    let message = format!("{loc} must be a whole number from 0 to 4294967295.");
    match value {
        toml::Value::Integer(n) => u32::try_from(n).map_err(|_| invalid(&message)),
        _ => Err(invalid(&message)),
    }
}

fn parse_toml_timeout_ms(value: toml::Value, origin: SettingOrigin) -> Result<NonZeroU32, Failure> {
    let loc = origin_noun(origin, "timeout_ms", "HGVS_TIMEOUT_MS", true);
    let message = format!("{loc} must be a whole number of milliseconds from 1 to 4294967295.");
    match value {
        toml::Value::Integer(n) => u32::try_from(n)
            .ok()
            .and_then(NonZeroU32::new)
            .ok_or_else(|| invalid(&message)),
        _ => Err(invalid(&message)),
    }
}

fn parse_toml_string_list(value: toml::Value, message: &str) -> Result<Vec<String>, Failure> {
    let toml::Value::Array(items) = value else {
        return Err(invalid(message));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let toml::Value::String(text) = item else {
            return Err(invalid(message));
        };
        out.push(text);
    }
    Ok(out)
}

fn parse_toml_profile(table: toml::Table) -> Result<ProfileFile, Failure> {
    let mut profile = ProfileFile::default();
    let origin = SettingOrigin::Profile;
    for (key, value) in table {
        match key.as_str() {
            "url" => {
                let loc = origin_noun(origin, "url", "HGVS_URL", true);
                let msg = format!("{loc} {URL_RULE}");
                profile.url = Some(expect_toml_string(value, "invalid_url", &msg)?);
            }
            "allow_insecure_http" => {
                profile.allow_insecure_http = Some(parse_toml_allow_insecure_http(&value, origin)?);
            }
            "assembly" => {
                let loc = origin_noun(origin, "assembly", "HGVS_ASSEMBLY", true);
                let msg = format!("{loc} must be GRCh38 or GRCh37.");
                let asm = expect_toml_string(value, "invalid_config", &msg)?;
                check_assembly(&asm, &loc, origin).map_err(|err| err.failure)?;
                profile.assembly = Some(asm);
            }
            "batch_size" => {
                profile.batch_size = Some(parse_toml_size("batch_size", value, origin)?)
            }
            "parallel" => profile.parallel = Some(parse_toml_size("parallel", value, origin)?),
            "format" => profile.format = Some(parse_toml_format(value, origin)?),
            "max_retries" => profile.max_retries = Some(parse_toml_max_retries(value, origin)?),
            "timeout_ms" => profile.timeout_ms = Some(parse_toml_timeout_ms(value, origin)?),
            "fields" => {
                profile.fields = Some(parse_toml_string_list(
                    value,
                    &format!(
                        "The profile's fields must be a list of field paths. Choose from {}.",
                        VALID_FIELDS.join(", ")
                    ),
                )?);
            }
            _ => {
                return Err(unknown_key_error(
                    &key,
                    "a profile in the configuration file",
                    PROFILE_KEYS,
                ));
            }
        }
    }
    Ok(profile)
}

fn parse_toml_profiles(value: toml::Value) -> Result<BTreeMap<String, ProfileFile>, Failure> {
    let message = "The file's profiles must be a table of named profile tables.";
    let toml::Value::Table(entries) = value else {
        return Err(invalid(message));
    };
    let mut profiles = BTreeMap::new();
    for (name, entry) in entries {
        let toml::Value::Table(profile_table) = entry else {
            return Err(invalid(message));
        };
        profiles.insert(name, parse_toml_profile(profile_table)?);
    }
    Ok(profiles)
}

fn parse_toml_config(contents: &str, path: &Path) -> Result<ConfigFile, Failure> {
    let table: toml::Table = toml::from_str(contents).map_err(|err| {
        let display = shown_path(path);
        match err.span() {
            Some(span) => {
                let (line, col) = line_and_column(contents, span.start);
                invalid(&format!(
                    "Invalid TOML syntax in '{display}' at line {line}, column {col}. Fix the syntax and try again."
                ))
            }
            None => invalid(&format!(
                "Invalid TOML syntax in '{display}'. Fix the syntax and try again."
            )),
        }
    })?;
    let mut config = ConfigFile::default();
    let origin = SettingOrigin::File;
    for (key, value) in table {
        match key.as_str() {
            "url" => {
                let loc = origin_noun(origin, "url", "HGVS_URL", true);
                let msg = format!("{loc} {URL_RULE}");
                config.url = Some(expect_toml_string(value, "invalid_url", &msg)?);
            }
            "allow_insecure_http" => {
                config.allow_insecure_http = Some(parse_toml_allow_insecure_http(&value, origin)?);
            }
            "assembly" => {
                let loc = origin_noun(origin, "assembly", "HGVS_ASSEMBLY", true);
                let msg = format!("{loc} must be GRCh38 or GRCh37.");
                let asm = expect_toml_string(value, "invalid_config", &msg)?;
                check_assembly(&asm, &loc, origin).map_err(|err| err.failure)?;
                config.assembly = Some(asm);
            }
            "batch_size" => config.batch_size = Some(parse_toml_size("batch_size", value, origin)?),
            "parallel" => config.parallel = Some(parse_toml_size("parallel", value, origin)?),
            "format" => config.format = Some(parse_toml_format(value, origin)?),
            "max_retries" => config.max_retries = Some(parse_toml_max_retries(value, origin)?),
            "timeout_ms" => config.timeout_ms = Some(parse_toml_timeout_ms(value, origin)?),
            "fields" => {
                config.fields = Some(parse_toml_string_list(
                    value,
                    &format!(
                        "The file's fields must be a list of field paths. Choose from {}.",
                        VALID_FIELDS.join(", ")
                    ),
                )?);
            }
            "profile" => {
                config.profile = Some(expect_toml_string(
                    value,
                    "invalid_config",
                    "The file's profile must be a string naming a table under [profiles].",
                )?);
            }
            "profiles" => config.profiles = parse_toml_profiles(value)?,
            _ => {
                return Err(unknown_key_error(
                    &key,
                    "the configuration file",
                    TOP_LEVEL_KEYS,
                ));
            }
        }
    }
    Ok(config)
}

fn load_config(
    explicit: Option<(PathBuf, SettingOrigin)>,
    discovery: bool,
) -> Result<(ConfigFile, Option<PathBuf>, SettingOrigin), Failure> {
    let required = explicit.is_some();
    let (path, origin) = match explicit {
        Some((path, origin)) => (path, origin),
        None => match discovery.then(discover).flatten() {
            Some(path) => (path, SettingOrigin::File),
            None => return Ok((ConfigFile::default(), None, SettingOrigin::Default)),
        },
    };
    #[cfg(windows)]
    super::disk_path(&path).map_err(|err| invalid(&err.to_string()))?;
    match fs::read_to_string(&path) {
        Ok(contents) => Ok((parse_toml_config(&contents, &path)?, Some(path), origin)),
        Err(err) if !required && err.kind() == io::ErrorKind::NotFound => {
            Ok((ConfigFile::default(), None, SettingOrigin::Default))
        }
        Err(err) => {
            let display = shown_path(&path);
            let message = match origin {
                SettingOrigin::Environment => format!(
                    "Cannot read configuration file '{display}' from HGVS_CONFIG: {err}. Check the path and permissions."
                ),
                SettingOrigin::Session => format!(
                    "Cannot read configuration file '{display}' from the session's config: {err}. Check the path and permissions."
                ),
                SettingOrigin::Flag
                | SettingOrigin::File
                | SettingOrigin::Profile
                | SettingOrigin::Default => format!(
                    "Cannot read configuration file '{display}': {err}. Check the path and permissions."
                ),
            };
            Err(invalid(&message))
        }
    }
}

fn env_string(name: &str, code: &str) -> Result<Option<String>, Failure> {
    env::var_os(name)
        .map(|value| {
            value
                .into_string()
                .map_err(|_| Failure::local(code, &format!("{name} must be valid UTF-8.")))
        })
        .transpose()
}

fn env_list(name: &str) -> Result<Option<Vec<String>>, Failure> {
    Ok(env_string(name, "invalid_config")?
        .map(|raw| raw.split(',').map(|item| item.trim().to_owned()).collect()))
}

fn env_parsed<T: std::str::FromStr>(name: &str, message: &str) -> Result<Option<T>, Failure> {
    env_string(name, "invalid_config")?
        .map(|raw| raw.parse().map_err(|_| invalid(message)))
        .transpose()
}

fn check_api_key(layers: &[(&ClientOptions, SettingOrigin)], use_env: bool) -> Result<(), Failure> {
    let explicit_nonempty = layers
        .iter()
        .any(|(opts, _)| opts.api_key.as_deref().is_some_and(|key| !key.is_empty()));
    let env_nonempty = use_env && env::var_os("HGVS_API_KEY").is_some_and(|key| !key.is_empty());
    if explicit_nonempty || env_nonempty {
        return Err(Failure::local(
            "unsupported_config",
            "Only anonymous requests are supported. Unset HGVS_API_KEY.",
        ));
    }
    Ok(())
}

fn pick_layer<T: Clone>(
    layers: &[(&ClientOptions, SettingOrigin)],
    extract: impl Fn(&ClientOptions) -> Option<&T>,
) -> Option<(T, SettingOrigin)> {
    for &(opts, origin) in layers {
        if let Some(value) = extract(opts) {
            return Some((value.clone(), origin));
        }
    }
    None
}

fn pick_first<T>(
    candidates: impl IntoIterator<Item = Option<(T, SettingOrigin)>>,
) -> Option<(T, SettingOrigin)> {
    candidates.into_iter().flatten().next()
}

fn build_retry_policy(max_retries: Option<u32>, timeout_ms: Option<NonZeroU32>) -> RetryPolicy {
    let defaults = RetryPolicy::default();
    RetryPolicy {
        max_retries: max_retries.unwrap_or(defaults.max_retries),
        timeout: timeout_ms.map_or(defaults.timeout, |ms| {
            Duration::from_millis(ms.get().into())
        }),
    }
}

#[derive(Default)]
struct EnvSettings {
    config: Option<PathBuf>,
    profile: Option<String>,
    url: Option<String>,
    allow_insecure_http: Option<bool>,
    assembly: Option<String>,
    batch_size: Option<NonZeroUsize>,
    parallel: Option<NonZeroUsize>,
    format: Option<OutputFormat>,
    max_retries: Option<u32>,
    timeout_ms: Option<NonZeroU32>,
    fields: Option<Vec<String>>,
}

impl EnvSettings {
    fn read(
        layers: &[(&ClientOptions, SettingOrigin)],
        format_layers: &[(Option<OutputFormat>, SettingOrigin)],
    ) -> Result<Self, Failure> {
        let has_config = layers.iter().any(|(o, _)| o.config.is_some());
        let has_profile = layers.iter().any(|(o, _)| o.profile.is_some());
        let has_url = layers.iter().any(|(o, _)| o.url.is_some());
        let has_assembly = layers.iter().any(|(o, _)| o.assembly.is_some());
        let has_batch = layers.iter().any(|(o, _)| o.batch_size.is_some());
        let has_format =
            format_layers.is_empty() || format_layers.iter().any(|(fmt, _)| fmt.is_some());
        let has_retries = layers.iter().any(|(o, _)| o.max_retries.is_some());
        let has_timeout = layers.iter().any(|(o, _)| o.timeout_ms.is_some());
        let has_fields = layers.iter().any(|(o, _)| o.fields.is_some());

        Ok(Self {
            config: (!has_config)
                .then(|| env::var_os("HGVS_CONFIG").map(PathBuf::from))
                .flatten(),
            profile: if has_profile {
                None
            } else {
                env_string("HGVS_PROFILE", "invalid_config")?
            },
            url: if has_url {
                None
            } else {
                env_string("HGVS_URL", "invalid_url")?
            },
            allow_insecure_http: if layers.iter().any(|(o, _)| o.allow_insecure_http.is_some()) {
                None
            } else {
                env_parsed(
                    "HGVS_ALLOW_INSECURE_HTTP",
                    "HGVS_ALLOW_INSECURE_HTTP must be true or false.",
                )?
            },
            assembly: if has_assembly {
                None
            } else {
                env_string("HGVS_ASSEMBLY", "invalid_config")?
            },
            parallel: if layers.iter().any(|(o, _)| o.parallel.is_some()) {
                None
            } else {
                env_parsed(
                    "HGVS_PARALLEL",
                    "HGVS_PARALLEL must be a whole number from 1 to 64.",
                )?
            },
            batch_size: if has_batch {
                None
            } else {
                env_parsed(
                    "HGVS_BATCH_SIZE",
                    "HGVS_BATCH_SIZE must be a positive whole number (1 or greater).",
                )?
            },
            format: if has_format {
                None
            } else {
                env_parsed("HGVS_FORMAT", "HGVS_FORMAT must be text, json or tsv.")?
            },
            max_retries: if has_retries {
                None
            } else {
                env_parsed(
                    "HGVS_MAX_RETRIES",
                    "HGVS_MAX_RETRIES must be a whole number from 0 to 4294967295.",
                )?
            },
            timeout_ms: if has_timeout {
                None
            } else {
                env_parsed(
                    "HGVS_TIMEOUT_MS",
                    "HGVS_TIMEOUT_MS must be a whole number of milliseconds from 1 to 4294967295.",
                )?
            },
            fields: if has_fields {
                None
            } else {
                env_list("HGVS_FIELDS")?
            },
        })
    }
}

fn pick_setting<T: Clone>(
    layers: &[(&ClientOptions, SettingOrigin)],
    extract: impl Fn(&ClientOptions) -> Option<&T>,
    env_val: Option<T>,
    profile_val: Option<T>,
    file_val: Option<T>,
) -> Option<(T, SettingOrigin)> {
    pick_first([
        pick_layer(layers, extract),
        env_val.map(|v| (v, SettingOrigin::Environment)),
        profile_val.map(|v| (v, SettingOrigin::Profile)),
        file_val.map(|v| (v, SettingOrigin::File)),
    ])
}

struct ResolvedLimits {
    batch_size: NonZeroUsize,
    batch_size_origin: SettingOrigin,
    retry: RetryPolicy,
    max_retries_origin: SettingOrigin,
    timeout_ms_origin: SettingOrigin,
}

fn resolve_limits(
    layers: &[(&ClientOptions, SettingOrigin)],
    [env_batch, prof_batch, file_batch]: [Option<NonZeroUsize>; 3],
    [env_retries, prof_retries, file_retries]: [Option<u32>; 3],
    [env_timeout, prof_timeout, file_timeout]: [Option<NonZeroU32>; 3],
) -> ResolvedLimits {
    let default_batch = NonZeroUsize::MIN.saturating_add(DEFAULT_BATCH_SIZE - 1);
    let (batch_size, batch_size_origin) = pick_setting(
        layers,
        |o| o.batch_size.as_ref(),
        env_batch,
        prof_batch,
        file_batch,
    )
    .unwrap_or((default_batch, SettingOrigin::Default));
    let (max_retries, max_retries_origin) = pick_setting(
        layers,
        |o| o.max_retries.as_ref(),
        env_retries,
        prof_retries,
        file_retries,
    )
    .map_or((None, SettingOrigin::Default), |(v, o)| (Some(v), o));
    let (timeout_ms, timeout_ms_origin) = pick_setting(
        layers,
        |o| o.timeout_ms.as_ref(),
        env_timeout,
        prof_timeout,
        file_timeout,
    )
    .map_or((None, SettingOrigin::Default), |(v, o)| (Some(v), o));
    ResolvedLimits {
        batch_size,
        batch_size_origin,
        retry: build_retry_policy(max_retries, timeout_ms),
        max_retries_origin,
        timeout_ms_origin,
    }
}

struct ResolvedTarget {
    url: String,
    url_origin: SettingOrigin,
    allow_insecure_http: bool,
    allow_insecure_http_origin: SettingOrigin,
    assembly: String,
    assembly_origin: SettingOrigin,
}

fn resolve_target(
    layers: &[(&ClientOptions, SettingOrigin)],
    urls: [Option<String>; 3],
    [env_insecure, prof_insecure, file_insecure]: [Option<bool>; 3],
    assemblies: [Option<String>; 3],
) -> Result<ResolvedTarget, SettingFailure> {
    let [env_url, prof_url, file_url] = urls;
    let [env_asm, prof_asm, file_asm] = assemblies;
    let (raw_url, url_origin) =
        pick_setting(layers, |o| o.url.as_ref(), env_url, prof_url, file_url)
            .unwrap_or_else(|| (DEFAULT_URL.into(), SettingOrigin::Default));
    let (allow_insecure_http, allow_insecure_http_origin) = pick_setting(
        layers,
        |o| o.allow_insecure_http.as_ref(),
        env_insecure,
        prof_insecure,
        file_insecure,
    )
    .unwrap_or((false, SettingOrigin::Default));
    let url = check_url(&raw_url, url_origin, allow_insecure_http)?;
    let (assembly, assembly_origin) =
        pick_setting(layers, |o| o.assembly.as_ref(), env_asm, prof_asm, file_asm)
            .unwrap_or_else(|| (defaults::ASSEMBLY.into(), SettingOrigin::Default));
    check_assembly(
        &assembly,
        &origin_noun(assembly_origin, "assembly", "HGVS_ASSEMBLY", true),
        assembly_origin,
    )?;
    Ok(ResolvedTarget {
        url,
        url_origin,
        allow_insecure_http,
        allow_insecure_http_origin,
        assembly,
        assembly_origin,
    })
}

fn resolve_format(
    format_layers: &[(Option<OutputFormat>, SettingOrigin)],
    env_fmt: Option<OutputFormat>,
    profile_fmt: Option<OutputFormat>,
    file_fmt: Option<OutputFormat>,
) -> (OutputFormat, SettingOrigin) {
    pick_first([
        format_layers
            .iter()
            .find_map(|&(fmt, origin)| fmt.map(|value| (value, origin))),
        env_fmt.map(|v| (v, SettingOrigin::Environment)),
        profile_fmt.map(|v| (v, SettingOrigin::Profile)),
        file_fmt.map(|v| (v, SettingOrigin::File)),
    ])
    .unwrap_or((OutputFormat::Text, SettingOrigin::Default))
}

fn unknown_profile_error(
    name: &str,
    origin: SettingOrigin,
    profiles: &BTreeMap<String, ProfileFile>,
) -> SettingFailure {
    let loc = origin_noun(origin, "profile", "HGVS_PROFILE", false);
    let shown = sanitize_display(name);
    let fix = if profiles.is_empty() {
        format!("Define [profiles.{shown}] in the configuration file.")
    } else {
        let available: Vec<&str> = profiles.keys().map(String::as_str).collect();
        format!(
            "Choose from {} or define [profiles.{shown}] in the configuration file.",
            available.join(", ")
        )
    };
    SettingFailure::at(
        invalid(&format!("Unknown profile '{shown}' in {loc}. {fix}")),
        origin,
    )
}

impl ClientOptions {
    /// Return the configuration file path that would be read, even when it does not exist yet.
    pub fn config_path(explicit: Option<&Path>) -> Option<(PathBuf, SettingOrigin)> {
        if let Some(path) = explicit {
            return Some((path.to_path_buf(), SettingOrigin::Flag));
        }
        if let Some(path) = env::var_os("HGVS_CONFIG") {
            return Some((PathBuf::from(path), SettingOrigin::Environment));
        }
        discover().map(|path| (path, SettingOrigin::File))
    }

    /// Resolve explicit options and any requested file without consulting environment or XDG discovery.
    pub fn resolve(self) -> Result<ResolvedSettings, Failure> {
        Self::resolve_internal(&[(&self, SettingOrigin::Flag)], &[], false)
            .map_err(|err| err.failure)
    }

    /// Resolve all client settings with precedence: flag/argument, environment (excluding `HGVS_FORMAT`), profile, file, default.
    pub fn resolve_with_env(self) -> Result<ResolvedSettings, Failure> {
        Self::resolve_internal(&[(&self, SettingOrigin::Flag)], &[], true)
            .map_err(|err| err.failure)
    }

    /// Resolve all client settings including an optional CLI output format flag override.
    pub fn resolve_with_format(
        self,
        format: Option<OutputFormat>,
    ) -> Result<ResolvedSettings, Failure> {
        self.resolve_with_format_origin(format)
            .map_err(|err| err.failure)
    }

    /// Resolve all client settings including an optional CLI output format flag override,
    /// returning the offending setting's origin when resolution fails on a value.
    pub fn resolve_with_format_origin(
        self,
        format: Option<OutputFormat>,
    ) -> Result<ResolvedSettings, SettingFailure> {
        Self::resolve_internal(
            &[(&self, SettingOrigin::Flag)],
            &[(format, SettingOrigin::Flag)],
            true,
        )
    }

    /// Resolve all client settings and output format from explicit layers (highest priority first).
    pub fn resolve_with_layers_and_format(
        layers: &[(&Self, SettingOrigin)],
        format_layers: &[(Option<OutputFormat>, SettingOrigin)],
    ) -> Result<ResolvedSettings, Failure> {
        Self::resolve_internal(layers, format_layers, true).map_err(|err| err.failure)
    }

    /// Resolve all client settings and output format from explicit layers, returning the
    /// offending setting's origin when resolution fails on a value.
    pub fn resolve_with_layers_and_format_origin(
        layers: &[(&Self, SettingOrigin)],
        format_layers: &[(Option<OutputFormat>, SettingOrigin)],
    ) -> Result<ResolvedSettings, SettingFailure> {
        Self::resolve_internal(layers, format_layers, true)
    }

    fn resolve_internal(
        layers: &[(&Self, SettingOrigin)],
        format_layers: &[(Option<OutputFormat>, SettingOrigin)],
        use_env: bool,
    ) -> Result<ResolvedSettings, SettingFailure> {
        check_api_key(layers, use_env)?;
        let env_vals = if use_env {
            EnvSettings::read(layers, format_layers)?
        } else {
            EnvSettings::default()
        };

        let explicit_config = pick_layer(layers, |o| o.config.as_ref())
            .or_else(|| env_vals.config.map(|p| (p, SettingOrigin::Environment)));
        let (mut config, config_path, config_origin) = load_config(explicit_config, use_env)?;

        let (profile, profile_origin) = pick_setting(
            layers,
            |o| o.profile.as_ref(),
            env_vals.profile,
            None,
            config.profile,
        )
        .map_or((None, SettingOrigin::Default), |(v, o)| (Some(v), o));
        let active = match &profile {
            Some(name) => config
                .profiles
                .remove(name)
                .ok_or_else(|| unknown_profile_error(name, profile_origin, &config.profiles))?,
            None => ProfileFile::default(),
        };

        let target = resolve_target(
            layers,
            [env_vals.url, active.url, config.url],
            [
                env_vals.allow_insecure_http,
                active.allow_insecure_http,
                config.allow_insecure_http,
            ],
            [env_vals.assembly, active.assembly, config.assembly],
        )?;
        let (parallel, parallel_origin) = pick_setting(
            layers,
            |o| o.parallel.as_ref(),
            env_vals.parallel,
            active.parallel,
            config.parallel,
        )
        .unwrap_or((
            NonZeroUsize::MIN.saturating_add(DEFAULT_PARALLEL - 1),
            SettingOrigin::Default,
        ));
        check_parallel(parallel, parallel_origin)?;
        let limits = resolve_limits(
            layers,
            [env_vals.batch_size, active.batch_size, config.batch_size],
            [env_vals.max_retries, active.max_retries, config.max_retries],
            [env_vals.timeout_ms, active.timeout_ms, config.timeout_ms],
        );
        let (format, format_origin) =
            resolve_format(format_layers, env_vals.format, active.format, config.format);
        let (fields, fields_origin) = pick_setting(
            layers,
            |o| o.fields.as_ref(),
            env_vals.fields,
            active.fields,
            config.fields,
        )
        .unwrap_or_else(|| (defaults::fields(), SettingOrigin::Default));
        check_fields(
            &fields,
            &origin_noun(fields_origin, "fields", "HGVS_FIELDS", false),
            fields_origin,
        )?;

        Ok(ResolvedSettings {
            config: config_path,
            config_origin,
            profile,
            profile_origin,
            url: target.url,
            url_origin: target.url_origin,
            allow_insecure_http: target.allow_insecure_http,
            allow_insecure_http_origin: target.allow_insecure_http_origin,
            assembly: target.assembly,
            assembly_origin: target.assembly_origin,
            fields,
            fields_origin,
            parallel,
            parallel_origin,
            batch_size: limits.batch_size,
            batch_size_origin: limits.batch_size_origin,
            format,
            format_origin,
            retry: limits.retry,
            max_retries_origin: limits.max_retries_origin,
            timeout_ms_origin: limits.timeout_ms_origin,
        })
    }
}

impl ResolvedSettings {
    /// Construct a fresh [`Client`] applying these resolved URL, defaults, batch size and retry limits.
    pub fn build_client(&self) -> Result<Client, Failure> {
        let client = Client::for_base(&self.url, self.allow_insecure_http)?;
        self.apply_to(client)
    }

    /// Give a client for the same URL these defaults and its batch, retry and timeout settings.
    ///
    /// A batch size or concurrency that nobody set leaves the client free to follow the
    /// service's own limit.
    pub fn apply_to(&self, client: Client) -> Result<Client, Failure> {
        let mut client = client.with_defaults(ClientDefaults {
            assembly: (self.assembly_origin != SettingOrigin::Default)
                .then(|| self.assembly.clone()),
            names_build: matches!(
                self.assembly_origin,
                SettingOrigin::Flag | SettingOrigin::Session
            ),
            fields: self.chosen_fields().cloned(),
        });
        let own = |origin, value: NonZeroUsize, default| {
            (origin != SettingOrigin::Default || value.get() != default).then_some(value)
        };
        client.parallel = None;
        client.batch_size = None;
        if let Some(parallel) = own(self.parallel_origin, self.parallel, DEFAULT_PARALLEL) {
            client = client.with_parallel(parallel)?;
        }
        if let Some(size) = own(self.batch_size_origin, self.batch_size, DEFAULT_BATCH_SIZE) {
            client = client.with_batch_size(size);
        }
        Ok(client.with_retry_policy(self.retry))
    }

    /// Check the selected paths before starting a command or changing a shell setting.
    #[doc(hidden)]
    pub fn check_selection(&self, client: &Client) -> Result<(), SettingFailure> {
        let location = origin_noun(self.fields_origin, "fields", "HGVS_FIELDS", false);
        client
            .check_paths(&self.fields, &location)
            .map_err(|failure| {
                if failure.code() == "invalid_config" {
                    SettingFailure::at(failure, self.fields_origin)
                } else {
                    failure.into()
                }
            })
    }

    /// The fields that somebody set. Without any, one variant comes with its summary.
    pub fn chosen_fields(&self) -> Option<&Vec<String>> {
        (self.fields_origin != SettingOrigin::Default).then_some(&self.fields)
    }

    /// Check the `fields` of a call.
    pub fn check_fields(
        &self,
        fields: Option<Vec<String>>,
    ) -> Result<Option<Vec<String>>, Failure> {
        chosen_fields(None, fields)
    }

    /// Validate a per-call `transcripts` argument and return it when valid.
    pub fn check_transcripts(&self, transcripts: Transcripts) -> Result<Transcripts, Failure> {
        check_transcripts_arg(&transcripts)?;
        Ok(transcripts)
    }

    /// Validate an assembly override, or return this client's default assembly.
    pub fn assembly_or_default<'a>(
        &'a self,
        assembly: Option<&'a str>,
    ) -> Result<&'a str, Failure> {
        match assembly {
            Some(value) => {
                check_assembly_arg(value)?;
                Ok(value)
            }
            None => Ok(&self.assembly),
        }
    }
}
