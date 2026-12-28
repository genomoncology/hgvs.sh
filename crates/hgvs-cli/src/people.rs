//! Who is who in a VCF: the options of `hgvs vcf` and the PED file.

use clap::{Args, ValueEnum};
use hgvs_sh::vcf::{Roles, Sex};
use std::path::{Path, PathBuf};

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
    pub(super) fn roles(&self) -> Roles {
        Roles {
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
        }
    }

    pub(super) fn ped(&self) -> Option<&Path> {
        self.ped.as_deref()
    }
}
