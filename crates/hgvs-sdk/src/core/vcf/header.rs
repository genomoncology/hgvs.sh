//! The lines above the variants: which genome the file uses and whose samples it holds.

use super::super::other_build::{named, other_than};
use super::Build;
use super::NoteField;
use super::contig;
use super::people::{Role, Told};
use serde::Serialize;

const MITOCHONDRIAL_BASES: u64 = 16_569;
const GRCH38: &str = "GRCh38";
const GRCH37: &str = "GRCh37";
/// The line of a saved VCF that says how its positions were read, against the rest of its header.
const READ_AS: &str = "##HGVS_read_as=";
const COLUMNS: &str = "#CHROM\tPOS\tID\tREF\tALT\tQUAL\tFILTER\tINFO";

struct PrimaryContig {
    name: &'static str,
    grch38: u64,
    grch37: u64,
    chm13: u64,
}

const PRIMARY_CONTIGS: &[PrimaryContig] = &[
    PrimaryContig {
        name: "1",
        grch38: 248_956_422,
        grch37: 249_250_621,
        chm13: 248_387_328,
    },
    PrimaryContig {
        name: "2",
        grch38: 242_193_529,
        grch37: 243_199_373,
        chm13: 242_696_752,
    },
    PrimaryContig {
        name: "3",
        grch38: 198_295_559,
        grch37: 198_022_430,
        chm13: 201_105_948,
    },
    PrimaryContig {
        name: "4",
        grch38: 190_214_555,
        grch37: 191_154_276,
        chm13: 193_574_945,
    },
    PrimaryContig {
        name: "5",
        grch38: 181_538_259,
        grch37: 180_915_260,
        chm13: 182_045_439,
    },
    PrimaryContig {
        name: "6",
        grch38: 170_805_979,
        grch37: 171_115_067,
        chm13: 172_126_628,
    },
    PrimaryContig {
        name: "7",
        grch38: 159_345_973,
        grch37: 159_138_663,
        chm13: 160_567_428,
    },
    PrimaryContig {
        name: "8",
        grch38: 145_138_636,
        grch37: 146_364_022,
        chm13: 146_259_331,
    },
    PrimaryContig {
        name: "9",
        grch38: 138_394_717,
        grch37: 141_213_431,
        chm13: 150_617_247,
    },
    PrimaryContig {
        name: "10",
        grch38: 133_797_422,
        grch37: 135_534_747,
        chm13: 134_758_134,
    },
    PrimaryContig {
        name: "11",
        grch38: 135_086_622,
        grch37: 135_006_516,
        chm13: 135_127_769,
    },
    PrimaryContig {
        name: "12",
        grch38: 133_275_309,
        grch37: 133_851_895,
        chm13: 133_324_548,
    },
    PrimaryContig {
        name: "13",
        grch38: 114_364_328,
        grch37: 115_169_878,
        chm13: 113_566_686,
    },
    PrimaryContig {
        name: "14",
        grch38: 107_043_718,
        grch37: 107_349_540,
        chm13: 101_161_492,
    },
    PrimaryContig {
        name: "15",
        grch38: 101_991_189,
        grch37: 102_531_392,
        chm13: 99_753_195,
    },
    PrimaryContig {
        name: "16",
        grch38: 90_338_345,
        grch37: 90_354_753,
        chm13: 96_330_374,
    },
    PrimaryContig {
        name: "17",
        grch38: 83_257_441,
        grch37: 81_195_210,
        chm13: 84_276_897,
    },
    PrimaryContig {
        name: "18",
        grch38: 80_373_285,
        grch37: 78_077_248,
        chm13: 80_542_538,
    },
    PrimaryContig {
        name: "19",
        grch38: 58_617_616,
        grch37: 59_128_983,
        chm13: 61_707_364,
    },
    PrimaryContig {
        name: "20",
        grch38: 64_444_167,
        grch37: 63_025_520,
        chm13: 66_210_255,
    },
    PrimaryContig {
        name: "21",
        grch38: 46_709_983,
        grch37: 48_129_895,
        chm13: 45_090_682,
    },
    PrimaryContig {
        name: "22",
        grch38: 50_818_468,
        grch37: 51_304_566,
        chm13: 51_324_926,
    },
    PrimaryContig {
        name: "X",
        grch38: 156_040_895,
        grch37: 155_270_560,
        chm13: 154_259_566,
    },
];

/// What the header says, gathered one line at a time.
#[derive(Default)]
pub struct Header {
    samples: Vec<String>,
    grch38_contigs: bool,
    grch37_contigs: bool,
    mitochondrial_length: Option<u64>,
    other_contig: Option<String>,
    reference_grch38: bool,
    reference_grch37: Option<String>,
    reference_other: Option<String>,
    told: Told,
    origin: super::caller::Origin,
    notes: NoteField,
    has_other_warnings: bool,
    /// The build that a person says it is, or said when the file was saved. It counts more than
    /// the rest of the header.
    read_as: Option<&'static str>,
    overruled: Option<Overruled>,
    /// The line to save, once a person has said what the build is. None inside if the rest of the
    /// header doesn't contradict that.
    sign: Option<Option<String>>,
}

impl std::fmt::Debug for Header {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Header")
            .field("samples", &self.samples.len())
            .field("grch38_contigs", &self.grch38_contigs)
            .field("grch37_contigs", &self.grch37_contigs)
            .field("mitochondrial_length", &self.mitochondrial_length)
            .field("read_as", &self.read_as)
            .finish_non_exhaustive()
    }
}

/// A file that is read as another build than its header says, because a person says so.
#[derive(Clone, Debug, Serialize)]
pub struct Overruled {
    /// The build that it is read as.
    pub assembly: &'static str,
    /// What the header says.
    pub header_says: String,
}

impl Overruled {
    /// The same as a sentence.
    pub fn note(&self) -> String {
        let (build, said) = (self.assembly, &self.header_says);
        format!("Read as {build}, though its header says {said}.")
    }
}

impl Header {
    /// Read the next line. True means it was the `#CHROM` line, which ends the header.
    pub fn read(&mut self, line: &str, line_number: usize) -> Result<bool, String> {
        if line.starts_with("##") {
            inspect_meta_line(line, self);
            return Ok(false);
        }
        let rest = line.strip_prefix(COLUMNS);
        let Some(rest) = rest.filter(|rest| rest.is_empty() || rest.starts_with('\t')) else {
            return Err(format!(
                "Expected VCF #CHROM header at line {line_number} with at least 8 tab-separated columns."
            ));
        };
        // The first name after the eight columns is FORMAT. The samples follow it.
        self.samples = rest.split('\t').skip(2).map(str::to_owned).collect();
        Ok(true)
    }

    pub(super) fn caller(&self) -> Result<super::Caller, &'static str> {
        self.origin.paired(self)
    }

    /// The samples, in the order of their columns.
    pub fn samples(&self) -> &[String] {
        &self.samples
    }

    /// The default for viewers that need one sample and have no other choice.
    pub(super) fn first_sample(&self) -> Option<(usize, &String)> {
        self.samples.iter().enumerate().next()
    }

    /// What it says about who is who.
    pub(super) fn told(&self) -> &Told {
        &self.told
    }

    /// The field with a person's own notes.
    pub fn notes(&self) -> &NoteField {
        &self.notes
    }

    /// Whether somebody else has a field with the name of our warnings.
    pub(super) fn has_other_warnings(&self) -> bool {
        self.has_other_warnings
    }

    /// Look for a person's own notes in a row, as [`NoteField::see`] says.
    pub fn see_notes(&mut self, info: &str) -> bool {
        self.notes.see(info)
    }

    /// The length the header gives for the mitochondrial sequence.
    pub fn mitochondrial_length(&self) -> Option<u64> {
        self.mitochondrial_length
            .filter(|_| !self.has_wrong_lengths())
    }

    /// Whether a person overruled the lengths that the header gives.
    pub(super) fn has_wrong_lengths(&self) -> bool {
        self.read_as.is_some_and(|build| {
            self.other_contig.is_some()
                || (build == GRCH38 && self.grch37_contigs)
                || (build == GRCH37 && self.grch38_contigs)
        })
    }

    /// Why a row on `chrom` can't be looked up, if it is on a mitochondrial sequence that
    /// may differ from `NC_012920.1`.
    pub fn mitochondrial_skip(&self, chrom: &str, assembly: &str) -> Option<&'static str> {
        if contig(chrom) != Some("chrMT") {
            return None;
        }
        match self.mitochondrial_length() {
            Some(MITOCHONDRIAL_BASES) => None,
            Some(_) => Some("mitochondrial length differs from NC_012920.1"),
            None if assembly == GRCH37 && strip_chr_prefix(chrom) == "M" => {
                Some("ambiguous mitochondrial sequence on GRCh37")
            }
            None => None,
        }
    }

    /// The build that the header shows, if it is neither GRCh37 nor GRCh38.
    pub fn other_build(&self) -> Option<&str> {
        if self.read_as.is_some() {
            return None;
        }
        let shown = self.other_contig.as_ref();
        shown.or(self.reference_other.as_ref()).map(String::as_str)
    }

    /// The genome build that `named` or the header says.
    pub fn build(&self, named: Option<&str>) -> Option<Build> {
        if self.other_build().is_some() {
            return Some(Build::Other);
        }
        let builds = [(GRCH38, Build::Grch38), (GRCH37, Build::Grch37)];
        let fits = |name: &str| self.check_assembly(name, named == Some(name)).is_ok();
        builds
            .into_iter()
            .find(|(name, _)| fits(name))
            .map(|(_, build)| build)
    }

    /// Whether the file uses the assembly `target`. `explicit` means a person says it does, which
    /// counts when the header doesn't tell.
    pub fn check_assembly(&self, target: &str, explicit: bool) -> Result<(), String> {
        if let Some(conflict) = self.conflict(target) {
            return Err(conflict);
        }
        let shows = if target == GRCH38 {
            self.grch38_contigs || self.reference_grch38
        } else {
            self.grch37_contigs || self.reference_grch37.is_some()
        };
        if shows || explicit || self.read_as.is_some() {
            return Ok(());
        }
        Err(format!(
            "VCF header does not identify {target}. Add --assembly {target} if this file uses {target}."
        ))
    }

    /// Where the header says that the file is on another build than `target`.
    fn conflict(&self, target: &str) -> Option<String> {
        if let Some(build) = self.read_as {
            let message = || format!("VCF ##HGVS_read_as names {build}, not {target}.");
            return (build != target).then(message);
        }
        if let Some(build) = &self.other_contig {
            return Some(format!(
                "VCF contig lengths indicate {build}, not {target}."
            ));
        }
        if let Some(build) = &self.reference_other {
            return Some(format!("VCF ##reference names {build}, not {target}."));
        }
        let (contigs, reference) = if target == GRCH38 {
            (self.grch37_contigs, self.reference_grch37.as_deref())
        } else {
            (self.grch38_contigs, self.reference_grch38.then_some(GRCH38))
        };
        if contigs {
            let build = other_than(target);
            return Some(format!(
                "VCF contig lengths indicate {build}, not {target}."
            ));
        }
        reference.map(|build| format!("VCF ##reference names {build}, not {target}."))
    }

    /// The option of the command that reads the file as `build`.
    pub fn option_for(&self, build: &str) -> String {
        let option = match self.conflict(build) {
            None => "--assembly",
            Some(_) => "--force-assembly",
        };
        format!("{option} {build}")
    }

    /// What to do when the header contradicts `target`. `explicit` means a person asked for it on
    /// the command line. None if the header doesn't contradict it, or names neither build.
    pub fn way_out(&self, target: &str, explicit: bool) -> Option<String> {
        self.conflict(target)?;
        if self.other_build().is_some() {
            return None;
        }
        let other = other_than(target);
        Some(if self.conflict(other).is_some() {
            format!(
                "Add --force-assembly {target} or --force-assembly {other}, whichever this file uses."
            )
        } else if explicit {
            format!("Use --assembly {other}, or --force-assembly {target} if the header is wrong.")
        } else {
            format!("Add --assembly {other}.")
        })
    }

    /// Read the file as `build`, whatever the header says.
    pub fn read_as(&mut self, build: &str) {
        let Some(build) = named(build) else {
            return;
        };
        let overrule = |header: &Self| {
            header.conflict(build).map(|_| Overruled {
                assembly: build,
                header_says: header.says(),
            })
        };
        self.overruled = overrule(self);
        // The line of an earlier save goes, so a new one is about the rest of the header.
        self.read_as = None;
        self.sign = Some(overrule(self).map(|rest| {
            let said = rest.header_says;
            format!(
                "{READ_AS}<ID={build},Description=\"Positions were read as {build}, though this header says {said}\">"
            )
        }));
        self.read_as = Some(build);
    }

    /// Whether a person overruled the header, and what it says.
    pub fn overruled(&self) -> Option<&Overruled> {
        self.overruled.as_ref()
    }

    /// The build in the header's words, if it contradicts any.
    fn says(&self) -> String {
        if let Some(build) = self.read_as.or(self.other_build()) {
            return build.to_owned();
        }
        match (self.conflict(GRCH37), self.conflict(GRCH38)) {
            (Some(_), Some(_)) => format!("both {GRCH37} and {GRCH38}"),
            (None, Some(_)) => GRCH37.to_owned(),
            _ => GRCH38.to_owned(),
        }
    }

    /// The lines to write it with again, and one that says so if a person chose a build that they
    /// contradict. This program reads that line.
    pub(super) fn lines_to_write<'a>(
        &self,
        lines: &'a [String],
    ) -> (impl Iterator<Item = &'a str> + use<'a>, Option<&str>) {
        let is_chosen = self.sign.is_some();
        let lines = lines.iter().map(String::as_str);
        let kept = lines.filter(move |line| !is_chosen || !line.starts_with(READ_AS));
        (kept, self.sign.as_ref().and_then(Option::as_deref))
    }
}

fn inspect_meta_line(line: &str, info: &mut Header) {
    if let Some(inner) = line
        .strip_prefix("##contig=<")
        .and_then(|rest| rest.strip_suffix('>'))
    {
        inspect_contig_meta(inner, info);
    } else if let Some(reference) = line.strip_prefix("##reference=") {
        inspect_reference_meta(reference, info);
    } else if let Some(inner) = line
        .strip_prefix("##PEDIGREE=<")
        .and_then(|rest| rest.strip_suffix('>'))
    {
        info.told.pedigree(&meta_fields(inner));
    } else if let Some(inner) = line
        .strip_prefix("##INFO=<")
        .and_then(|rest| rest.strip_suffix('>'))
    {
        let fields = meta_fields(inner);
        info.notes.declare(&fields);
        info.has_other_warnings |= super::annotated::describes_other_warnings(&fields);
        info.origin.info(&fields);
    } else if let Some(name) = line.strip_prefix("##tumor_sample=") {
        info.told.sample(Role::Tumor, name);
    } else if let Some(name) = line.strip_prefix("##normal_sample=") {
        info.told.sample(Role::Normal, name);
    } else if let Some(inner) = line
        .strip_prefix(READ_AS)
        .and_then(|rest| rest.strip_prefix('<')?.strip_suffix('>'))
    {
        let fields = meta_fields(inner).into_iter();
        let mut builds = fields.filter(|(key, _)| *key == "ID");
        info.read_as = builds.next().and_then(|(_, build)| named(build));
    } else {
        info.origin.read(line);
    }
}

fn inspect_contig_meta(inner: &str, info: &mut Header) {
    let mut id = None;
    let mut length = None;
    for (key, value) in meta_fields(inner) {
        if key == "ID" {
            id = Some(value);
        } else if key == "length" {
            length = value.parse::<u64>().ok();
        }
    }
    let (Some(raw_id), Some(len)) = (id, length) else {
        return;
    };
    let canonical = strip_chr_prefix(raw_id);
    if matches!(canonical, "M" | "MT") {
        // A matching alias must not hide a conflicting length.
        if len != MITOCHONDRIAL_BASES || info.mitochondrial_length.is_none() {
            info.mitochondrial_length = Some(len);
        }
        return;
    }
    let Some(contig) = PRIMARY_CONTIGS.iter().find(|entry| entry.name == canonical) else {
        return;
    };
    if len == contig.grch38 {
        info.grch38_contigs = true;
    } else if len == contig.grch37 {
        info.grch37_contigs = true;
    } else if info.other_contig.is_none() {
        let detected = if len == contig.chm13 {
            "T2T-CHM13v2.0".to_owned()
        } else {
            format!("unrecognized build (contig {raw_id} length {len})")
        };
        info.other_contig = Some(detected);
    }
}

/// The `key=value` pairs inside the angle brackets of a header line.
pub fn meta_fields(input: &str) -> Vec<(&str, &str)> {
    let mut fields = Vec::new();
    let bytes = input.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    let mut in_quotes = false;
    while i < bytes.len() {
        match bytes.get(i) {
            Some(b'\\') if in_quotes => {
                i += 2;
                continue;
            }
            Some(b'"') => in_quotes = !in_quotes,
            Some(b',') if !in_quotes => {
                if let Some(pair) = input.get(start..i).and_then(|s| s.split_once('=')) {
                    fields.push((pair.0.trim(), pair.1.trim().trim_matches('"')));
                }
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if let Some(pair) = input.get(start..).and_then(|s| s.split_once('=')) {
        fields.push((pair.0.trim(), pair.1.trim().trim_matches('"')));
    }
    fields
}

pub(super) fn strip_chr_prefix(id: &str) -> &str {
    id.strip_prefix("chr")
        .or_else(|| id.strip_prefix("CHR"))
        .or_else(|| id.strip_prefix("Chr"))
        .unwrap_or(id)
}

fn inspect_reference_meta(reference: &str, info: &mut Header) {
    let lower = reference.to_ascii_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|tok| !tok.is_empty())
        .collect();
    let has_token = |needle: &str| tokens.contains(&needle);

    let grch37 = if lower.contains("grch37") {
        Some(GRCH37)
    } else if lower.contains("hg19") {
        Some("hg19 (GRCh37)")
    } else if lower.contains("homo_sapiens_assembly19") {
        Some("Homo_sapiens_assembly19 (GRCh37)")
    } else if lower.contains("hs37d5")
        || lower.contains("g1k_v37")
        || has_token("b37")
        || has_token("ncbi37")
    {
        Some(GRCH37)
    } else {
        None
    };
    if let Some(build) = grch37 {
        if info.reference_grch37.is_none() {
            info.reference_grch37 = Some(build.to_owned());
        }
        return;
    }

    let other = if lower.contains("chm13") || has_token("hs1") {
        Some("T2T-CHM13")
    } else if lower.contains("hg18") || has_token("ncbi36") || has_token("b36") {
        Some("NCBI36 (hg18)")
    } else if lower.contains("hg17") || has_token("ncbi35") {
        Some("NCBI35 (hg17)")
    } else if lower.contains("grcm38") || has_token("mm10") {
        Some("GRCm38 (mm10)")
    } else if lower.contains("grcm39") || has_token("mm39") {
        Some("GRCm39 (mm39)")
    } else {
        None
    };

    if let Some(build) = other {
        if info.reference_other.is_none() {
            info.reference_other = Some(build.to_owned());
        }
        return;
    }
    if lower.contains("grch38")
        || lower.contains("hg38")
        || lower.contains("homo_sapiens_assembly38")
        || has_token("hs38")
        || has_token("hs38dh")
        || has_token("hs38d1")
        || has_token("b38")
    {
        info.reference_grch38 = true;
    }
}
