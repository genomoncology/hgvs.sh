//! The caller's decision, only when the header establishes a tumor and its normal.

use super::{Header, Row, meta_fields};

/// A caller whose paired output the file identifies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Caller {
    /// GATK Mutect2.
    Mutect2,
    /// DRAGEN somatic small variants.
    Dragen,
    /// Strelka2 somatic substitutions and indels.
    Strelka2,
    /// VarDict paired analysis.
    VarDict,
    /// VarScan2 somatic analysis.
    VarScan2,
}

#[derive(Default)]
pub(super) struct Origin {
    caller: Option<Caller>,
    other: bool,
    mixed: bool,
    gatk3: bool,
    unfiltered_mutect2: bool,
    pair_ids: [bool; 2],
    sq: bool,
    somatic: bool,
    status: bool,
    ss: bool,
}

impl Origin {
    fn source(&mut self, source: &str) {
        let caller = match source {
            // A header merge can keep the filter's source and drop Mutect2's.
            // https://github.com/samtools/htsjdk/blob/0c954897a52fd826d1a214531a47225b4629d94a/src/main/java/htsjdk/variant/vcf/VCFUtils.java#L73-L153
            "Mutect2" | "FilterMutectCalls" => Caller::Mutect2,
            // GATK writes the tool's class name as a source even for steps that
            // only select, trim, filter or annotate existing variants.
            // https://github.com/broadinstitute/gatk/blob/322bbd1303c9f205e184740cd0416619d2c77e2b/src/main/java/org/broadinstitute/hellbender/engine/GATKTool.java#L981-L993
            // https://github.com/broadinstitute/gatk/blob/322bbd1303c9f205e184740cd0416619d2c77e2b/src/main/java/org/broadinstitute/hellbender/utils/variant/GATKVariantContextUtils.java#L70-L79
            "FilterAlignmentArtifacts"
            | "Funcotator"
            | "LeftAlignAndTrimVariants"
            | "SelectVariants"
            | "VariantFiltration" => return,
            "strelka" | "Strelka2" => Caller::Strelka2,
            "VarDict" => Caller::VarDict,
            name if name.strip_prefix("VarDict_v").is_some_and(|v| {
                v.split('.')
                    .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()))
            }) =>
            {
                Caller::VarDict
            }
            "VarScan2" => Caller::VarScan2,
            _ => {
                self.other = true;
                return;
            }
        };
        self.identify(caller);
    }

    fn identify(&mut self, caller: Caller) {
        self.mixed |= self.caller.replace(caller).is_some_and(|old| old != caller);
    }

    pub(super) fn info(&mut self, fields: &[(&str, &str)]) {
        self.somatic |= fields.contains(&("ID", "SOMATIC")) && fields.contains(&("Type", "Flag"));
        self.status |= fields.contains(&("ID", "STATUS"));
        self.ss |= fields.contains(&("ID", "SS"));
    }

    pub(super) fn read(&mut self, line: &str) {
        let fields = |prefix| {
            line.strip_prefix(prefix)?
                .strip_suffix('>')
                .map(meta_fields)
        };
        if let Some(source) = line.strip_prefix("##source=") {
            self.source(source);
        } else if let Some(status) = line.strip_prefix("##filtering_status=") {
            // FilterMutectCalls replaces the warning. VariantFiltration copies it and can write PASS.
            // https://github.com/broadinstitute/gatk/blob/322bbd1303c9f205e184740cd0416619d2c77e2b/src/main/java/org/broadinstitute/hellbender/tools/walkers/mutect/Mutect2Engine.java#L262-L265
            // https://github.com/broadinstitute/gatk/blob/322bbd1303c9f205e184740cd0416619d2c77e2b/src/main/java/org/broadinstitute/hellbender/tools/walkers/mutect/filtering/FilterMutectCalls.java#L117-L130
            // https://github.com/broadinstitute/gatk/blob/322bbd1303c9f205e184740cd0416619d2c77e2b/src/main/java/org/broadinstitute/hellbender/tools/walkers/filters/VariantFiltration.java#L288
            // https://github.com/broadinstitute/gatk/blob/322bbd1303c9f205e184740cd0416619d2c77e2b/src/main/java/org/broadinstitute/hellbender/tools/walkers/filters/VariantFiltration.java#L411-L434
            const FILTERED: &str = "These calls have been filtered by FilterMutectCalls to label false positives with a list of failed filters and true positives with PASS.";
            if status == FILTERED {
                self.identify(Caller::Mutect2);
            }
            self.unfiltered_mutect2 |= status.starts_with("Warning: unfiltered Mutect 2 calls.")
                || status.starts_with("Warning: unfiltered Mutect2 calls.");
        } else if let Some(version) = fields("##DRAGENVersion=<") {
            // https://github.com/emedgene/vcfio/blob/HEAD/tests/samples/sample1.no_variants.vcf#L2
            if version.contains(&("ID", "dragen")) {
                self.identify(Caller::Dragen);
            }
        } else if let Some(format) = fields("##FORMAT=<") {
            self.sq |= format.contains(&("ID", "SQ")) && format.contains(&("Type", "Float"));
        } else if let Some(command) = fields("##GATKCommandLine.MuTect2=<") {
            if command.contains(&("ID", "MuTect2")) {
                self.identify(Caller::Mutect2);
                self.gatk3 = true;
            }
        } else if let Some(sample) = fields("##SAMPLE=<") {
            self.pair_ids[0] |= sample.contains(&("ID", "TUMOR"));
            self.pair_ids[1] |= sample.contains(&("ID", "NORMAL"));
        }
    }

    pub(super) fn paired(&self, header: &Header) -> Result<Caller, &'static str> {
        if self.unfiltered_mutect2
            && !self.gatk3
            && matches!(self.caller, None | Some(Caller::Mutect2))
        {
            return Err(
                "caller_somatic is missing because Mutect2 reports unfiltered calls, so run FilterMutectCalls.",
            );
        }
        let caller = self
            .caller
            .ok_or("caller_somatic is missing because the header names no recognized caller.")?;
        if self.mixed {
            return Err("caller_somatic is missing because the header names more than one caller.");
        }
        if self.other {
            return Err("caller_somatic is missing because the header names another program.");
        }
        let [one, two] = header.samples() else {
            return Err(if header.samples().len() == 1 {
                "caller_somatic is missing because the file has one sample and no normal to compare."
            } else {
                "caller_somatic is missing because the header does not identify a single pair."
            });
        };
        let paired = match caller {
            // GATK 3 supplies these SAMPLE records only for a matched pair. Both IDs
            // must still refer to columns, regardless of their order.
            // https://github.com/broadgsa/gatk-protected/blob/master/protected/gatk-tools-protected/src/main/java/org/broadinstitute/gatk/tools/walkers/cancer/m2/MuTect2.java#L344-L346
            Caller::Mutect2 if self.gatk3 => {
                self.pair_ids == [true, true]
                    && matches!(
                        (one.as_str(), two.as_str()),
                        ("TUMOR", "NORMAL") | ("NORMAL", "TUMOR")
                    )
            }
            // https://github.com/broadinstitute/gatk/blob/master/src/main/java/org/broadinstitute/hellbender/tools/walkers/mutect/Mutect2Engine.java
            Caller::Mutect2 => header.told().pair(one, two),
            Caller::Dragen => self.sq,
            Caller::Strelka2 => self.somatic,
            Caller::VarDict => self.status,
            Caller::VarScan2 => self.ss,
        };
        if paired && one != two && !one.is_empty() && !two.is_empty() {
            Ok(caller)
        } else {
            Err(
                "caller_somatic is missing because the header does not establish a tumor and its normal.",
            )
        }
    }
}

impl Caller {
    pub(super) fn note(self) -> &'static str {
        match self {
            Self::Mutect2 => {
                "caller_somatic uses Mutect2 FILTER and any AS_FilterStatus, with a missing result for an unfiltered site or an unclear allele."
            }
            Self::Dragen => {
                "caller_somatic uses DRAGEN FILTER and is missing where FILTER is unset."
            }
            Self::Strelka2 => {
                "caller_somatic uses Strelka2 FILTER and SOMATIC and is missing without FILTER or on a passing row without SOMATIC."
            }
            Self::VarDict => {
                "caller_somatic uses VarDict FILTER and STATUS and is missing without FILTER or on a passing row without a known STATUS."
            }
            Self::VarScan2 => {
                "caller_somatic uses VarScan2 FILTER and SS and is missing without FILTER or on a passing row with missing or unknown SS."
            }
        }
    }

    /// DRAGEN's paired somatic output has an SQ for each sample and reports only somatic calls.
    /// <https://help.dragen.illumina.com/dragen-v4.3/product-guide/dragen-v4.3/dragen-dna-pipeline/small-variant-calling/somatic-mode>
    pub(super) fn somatic(self, row: &Row<'_>, place: usize) -> Option<bool> {
        match row.filters {
            "" | "." => return None,
            "PASS" => {}
            _ => return Some(false),
        }
        let info = |key| {
            let mut values = row.info.split(';').filter_map(|entry| {
                let (name, value) = entry.split_once('=').unwrap_or((entry, ""));
                (name == key).then_some(value)
            });
            let value = values.next()?;
            // Conflicting entries do not count as an absent optional field.
            Some(if values.next().is_none() { value } else { "." })
        };
        match self {
            // A PASS site can contain a filtered allele. SITE defers to the site's FILTER.
            // https://github.com/broadinstitute/gatk/blob/master/src/main/java/org/broadinstitute/hellbender/tools/walkers/mutect/filtering/Mutect2FilteringEngine.java
            Self::Mutect2 => {
                let Some(status) = info("AS_FilterStatus") else {
                    return (!row.alts.contains(',')).then_some(true);
                };
                let mut values = status.split('|');
                if values.clone().count() != row.alleles().count() {
                    return None;
                }
                match values.nth(place - 1)? {
                    "" | "." => None,
                    value => Some(value == "SITE"),
                }
            }
            Self::Dragen => Some(true),
            // Somatic mode requires a matched normal.
            // https://github.com/Illumina/strelka/blob/v2.9.x/docs/userGuide/README.md
            Self::Strelka2 => row
                .info
                .split(';')
                .any(|entry| entry == "SOMATIC")
                .then_some(true),
            // https://github.com/AstraZeneca-NGS/VarDictJava#variant-classification-in-pairedsomatic-analysis
            Self::VarDict => match info("STATUS")? {
                "StrongSomatic" | "LikelySomatic" => Some(true),
                "Germline" | "StrongLOH" | "LikelyLOH" | "AFDiff" | "SampleSpecific"
                | "Deletion" => Some(false),
                _ => None,
            },
            // https://varscan.sourceforge.net/somatic-calling.html
            // https://github.com/ding-lab/varscan_vcf_remap/blob/master/testing/demo_data/varscan_snv_vcf.vcf
            Self::VarScan2 => match info("SS")? {
                "2" => Some(true),
                "0" | "1" | "3" => Some(false),
                _ => None,
            },
        }
    }
}
