//! Who is who in a VCF: the options of `hgvs vcf` and the PED file.

use super::report;
use clap::{Args, ValueEnum};
use hgvs_sh::{
    ErrorEnvelope, shown_path,
    vcf::{Cast, Header, Ped, People, Reads, Roles, Sex},
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

#[derive(Clone, Copy, Debug, ValueEnum)]
enum ChildSex {
    Male,
    Female,
}

#[derive(Args)]
pub(super) struct Options {
    /// The child's sample in a family's file. A field without a name in front, such as depth, is then the child's.
    #[arg(long, value_name = "NAME", requires = "reads_sample")]
    child: Option<String>,
    /// The father's sample. A filter and a table then take his values, such as father.genotype.
    #[arg(long, value_name = "NAME", requires = "reads_sample")]
    father: Option<String>,
    /// The mother's sample, for values such as mother.gq.
    #[arg(long, value_name = "NAME", requires = "reads_sample")]
    mother: Option<String>,
    /// The child's sex.
    #[arg(long, value_enum, requires = "reads_sample")]
    sex: Option<ChildSex>,
    /// A PED file that says who the child and the parents are, and the child's sex. It can stand in for --child, --father, --mother and --sex.
    #[arg(long, value_name = "FILE", requires = "reads_sample")]
    ped: Option<PathBuf>,
    /// The tumor's sample in a file with its normal. A field without a name in front, such as depth, is then the tumor's.
    #[arg(long, value_name = "NAME", requires = "reads_sample")]
    tumor: Option<String>,
    /// The sample of the healthy tissue, for values such as normal.allele_fraction.
    #[arg(long, value_name = "NAME", requires = "reads_sample")]
    normal: Option<String>,
}

impl Options {
    /// Whose values the question reads in this file. `chosen` is the name after `--sample`.
    pub(super) fn cast(
        &self,
        header: &Header,
        reads: Reads<'_>,
        chosen: Option<&str>,
        assembly: Option<&str>,
        json: bool,
    ) -> Result<Cast, ExitCode> {
        let refuse = |message: &str| report(json, 2, &ErrorEnvelope::new("usage", message));
        let ped = self.ped.as_deref().map(read_ped).transpose();
        let ped = ped.map_err(|message| refuse(&message))?;
        let roles = Roles {
            child: self.child.clone(),
            father: self.father.clone(),
            mother: self.mother.clone(),
            tumor: self.tumor.clone(),
            normal: self.normal.clone(),
            sex: self.sex.map(|sex| match sex {
                ChildSex::Male => Sex::Male,
                ChildSex::Female => Sex::Female,
            }),
            overrule: false,
        };
        let people = People::find(header, ped.as_ref(), &roles);
        let people = people.map_err(|fault| refuse(&fault.to_string()))?;
        Cast::new(header, &people, reads, chosen, assembly)
            .map_err(|fault| refuse(&fault.message()))
    }
}

fn read_ped(path: &Path) -> Result<Ped, String> {
    let text = fs::read_to_string(path).map_err(|error| {
        format!(
            "Cannot read PED file '{}': {error}. Check the path and permissions.",
            shown_path(path)
        )
    })?;
    Ped::parse(&text).map_err(|fault| fault.to_string())
}
