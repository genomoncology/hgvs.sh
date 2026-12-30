//! What the page of a variant says at a glance, and the request that opens a line of it.

use super::{
    AnnotationRequest, GeneRequest, Transcripts,
    annotate::field_path,
    cells::unquoted,
    defaults, optional,
    table::{Address, is_read},
};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// One line of a summary: a kind of evidence, and what it says about the variant.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SummaryLine {
    /// What the line is about, in one word, such as `frequency`, `inherited`, `tumor`, `gene` or `names`. A new source brings a new word.
    #[schemars(length(min = 1))]
    pub about: String,
    /// What was found, as a sentence for people. Its words can change.
    #[schemars(length(min = 1))]
    pub finding: String,
    /// Where sources disagree, or where somebody could draw a wrong conclusion.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>")]
    pub warnings: Option<Vec<String>>,
    /// The rest of the line.
    #[serde(
        rename = "more",
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub rest: Option<String>,
    /// Who says so, and as of when.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub source: Option<String>,
    /// The word of `gnomad.status`, on the line about `frequency`.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub status: Option<String>,
    /// What to ask for everything behind the line. Missing if there is nothing more.
    #[serde(
        default,
        deserialize_with = "super::annotate::optional_object",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "OpenWith")]
    pub open: Option<OpenWith>,
    /// The addresses of the other genes that hold the variant.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>")]
    pub other_genes: Option<Vec<String>>,
    /// The address of the variant on the other genome build.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub other_build: Option<String>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// What to ask to open a line: `fields`, and perhaps `transcripts`, for the same variant, or an `address`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct OpenWith {
    /// Reply paths to ask for.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "Vec<String>")]
    pub fields: Option<Vec<String>>,
    /// Which transcripts to ask for, such as `all`. Missing for the default ones.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub transcripts: Option<String>,
    /// The path of a gene or of another variant on the service.
    #[serde(
        default,
        deserialize_with = "optional",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub address: Option<String>,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// Something that the service doesn't have, so nobody looked for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct NotHeld {
    /// What is missing, in one word, such as `predictions`. A source that comes takes its word away.
    #[schemars(length(min = 1))]
    pub about: String,
    /// The same as a text for people. Its words can change.
    #[schemars(length(min = 1))]
    pub finding: String,
    /// Fields that this version doesn't know.
    #[serde(flatten)]
    pub more: Map<String, Value>,
}

/// The request that opens a line. Both name the genome build.
#[derive(Debug)]
pub(crate) enum Question {
    Variant(AnnotationRequest),
    Gene(GeneRequest),
}

/// The signs of a path that stand as `%` and two digits.
fn decoded(path: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(path.len());
    let mut rest = path.bytes();
    while let Some(byte) = rest.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let mut digit = || char::from(rest.next()?).to_digit(16);
        bytes.push(u8::try_from(digit()? * 16 + digit()?).ok()?);
    }
    String::from_utf8(bytes).ok()
}

/// `/gene/BRAF?assembly=GRCh37` or `/variant/GRCh38-7-140753336-A-T`. A gene without a build in its
/// path is the one on `assembly`, the build of the answer.
fn at_address(address: &str, assembly: &str) -> Option<Question> {
    let (path, query) = address.split_once('?').unwrap_or((address, ""));
    let stated = query
        .split('&')
        .find_map(|part| part.strip_prefix("assembly="));
    if stated.is_some_and(|build| !is_read(build)) {
        return None;
    }
    if let Some(gene) = path.strip_prefix("/gene/").filter(|g| !g.contains('/')) {
        let build = stated.unwrap_or(assembly);
        return Some(Question::Gene(
            GeneRequest::new(decoded(gene)?).assembly(build),
        ));
    }
    let name = decoded(path.strip_prefix("/variant/")?)?;
    let build = stated.unwrap_or_else(|| inferred(&name));
    Some(Question::Variant(
        AnnotationRequest::new(&name)
            .assembly(build)
            .fields(OpenWith::address_fields()),
    ))
}

/// The build that a name alone stands for.
fn inferred(name: &str) -> &'static str {
    Address::label(name).unwrap_or(defaults::ASSEMBLY)
}

impl OpenWith {
    /// A variant address opens the page's summary and usual details, even with saved fields.
    #[doc(hidden)]
    pub fn address_fields() -> Vec<String> {
        let mut fields = defaults::fields();
        fields.insert(0, "summary".to_owned());
        fields
    }

    /// The request, for the variant and the build of the answer that the line is in.
    pub(crate) fn question(&self, variant: &str, assembly: &str) -> Option<Question> {
        if !is_read(assembly) {
            return None;
        }
        if let Some(address) = &self.address {
            return at_address(address, assembly);
        }
        let which = self.transcripts.as_deref().unwrap_or("canonical");
        Some(Question::Variant(
            AnnotationRequest::new(variant)
                .assembly(assembly)
                .transcripts(which.parse().ok()?)
                .fields(self.fields.as_ref()?),
        ))
    }
}

impl SummaryLine {
    pub(super) fn is_valid(&self) -> bool {
        !self.about.trim().is_empty() && !self.finding.trim().is_empty()
    }

    /// The `hgvs` command that opens the line, for the variant and the build of its answer. None if
    /// there is nothing to open, or only a newer version can. `names_build` says that the settings
    /// choose a build, so that the command has to name its own.
    #[doc(hidden)]
    pub fn command(&self, variant: &str, assembly: &str, names_build: bool) -> Option<String> {
        let quoted = |text: &str| {
            let text = unquoted(text.trim());
            if text.is_empty() || text.starts_with('-') {
                return None;
            }
            Some(format!("'{}'", text.replace('\'', r"'\''")))
        };
        let (mut command, build, alone) = match self.open.as_ref()?.question(variant, assembly)? {
            Question::Gene(gene) => {
                let name = quoted(&gene.gene)?;
                (
                    format!("hgvs gene {name}"),
                    gene.assembly,
                    defaults::ASSEMBLY,
                )
            }
            Question::Variant(asked) => {
                let mut command = format!("hgvs annotate {}", quoted(&asked.variant)?);
                match asked.transcripts {
                    Transcripts::Canonical => {}
                    Transcripts::All => command.push_str(" --transcripts all"),
                    Transcripts::List(list) => {
                        command.push_str(&format!(" --transcripts {}", quoted(&list.join(","))?));
                    }
                }
                if let Some(fields) = &asked.fields {
                    if fields.is_empty() || !fields.iter().all(|f| field_path(f)) {
                        return None;
                    }
                    command.push_str(&format!(" --fields {}", fields.join(",")));
                }
                (command, asked.assembly, inferred(asked.variant.trim()))
            }
        };
        if let Some(build) = build.filter(|build| names_build || build != alone) {
            command.push_str(&format!(" --assembly {build}"));
        }
        Some(command)
    }
}

impl NotHeld {
    pub(super) fn is_valid(&self) -> bool {
        !self.about.trim().is_empty() && !self.finding.trim().is_empty()
    }
}
