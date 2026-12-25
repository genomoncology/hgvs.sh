//! Build requests for coordinate and protein mapping.

use super::{
    Output, Row,
    input::{InputPlan, Inputs},
    run_inputs,
};
use clap::Args;
use hgvs_sh::{
    CToGBatchRequest, CToGRequest, CToGResult, CToPBatchRequest, CToPRequest, Client,
    GToCBatchRequest, GToCRequest, GToCResult, ParChromosome, ProteinProjectionResult,
};
use std::{
    io::{self, Write},
    process::ExitCode,
};

#[derive(Args)]
pub(super) struct Mapping {
    #[command(flatten)]
    pub(super) inputs: Inputs,
    /// Reference assembly (HGVS_ASSEMBLY, default GRCh38).
    #[arg(long, value_parser = ["GRCh37", "GRCh38"])]
    pub(super) assembly: Option<String>,
    /// Request exact placement without normalization.
    #[arg(long)]
    no_normalize: bool,
}

impl Mapping {
    pub(super) fn g_to_c(
        &self,
        plan: InputPlan,
        client: &Client,
        output: Output,
        assembly: &str,
        transcript: Option<&str>,
    ) -> io::Result<ExitCode> {
        let no_normalize = self.no_normalize;
        let single_assembly = assembly.to_owned();
        let single_transcript = transcript.map(str::to_owned);
        let batch_assembly = assembly.to_owned();
        let batch_transcript = transcript.map(str::to_owned);
        run_inputs(
            client,
            plan,
            output,
            "g-to-c",
            move |worker, variant| {
                let mut req = GToCRequest::new(variant).assembly(&single_assembly);
                if no_normalize {
                    req = req.normalize(false);
                }
                if let Some(transcript) = &single_transcript {
                    req = req.transcript(transcript);
                }
                worker.g_to_c(req)
            },
            |answer| &answer.result,
            move |worker, chunk| {
                let mut req = GToCBatchRequest::new(chunk).assembly(&batch_assembly);
                if no_normalize {
                    req = req.normalize(false);
                }
                if let Some(transcript) = &batch_transcript {
                    req = req.transcript(transcript);
                }
                worker.g_to_c_batch(req).collect()
            },
        )
    }

    pub(super) fn c_to_g(
        &self,
        plan: InputPlan,
        client: &Client,
        output: Output,
        assembly: &str,
        in_par: Option<ParChromosome>,
    ) -> io::Result<ExitCode> {
        let no_normalize = self.no_normalize;
        let single_assembly = assembly.to_owned();
        let batch_assembly = assembly.to_owned();
        run_inputs(
            client,
            plan,
            output,
            "c-to-g",
            move |worker, variant| {
                let mut req = CToGRequest::new(variant).assembly(&single_assembly);
                if no_normalize {
                    req = req.normalize(false);
                }
                if let Some(par) = in_par {
                    req = req.in_par(par);
                }
                worker.c_to_g(req)
            },
            |answer| &answer.result,
            move |worker, chunk| {
                let mut req = CToGBatchRequest::new(chunk).assembly(&batch_assembly);
                if no_normalize {
                    req = req.normalize(false);
                }
                if let Some(par) = in_par {
                    req = req.in_par(par);
                }
                worker.c_to_g_batch(req).collect()
            },
        )
    }
}

impl Row for GToCResult {
    fn text(&self, _command: &str, out: &mut dyn Write) -> io::Result<()> {
        super::table::write_tsv_cells(&[&self.hgvs_c], out)
    }
}

impl Row for CToGResult {
    fn text(&self, _command: &str, out: &mut dyn Write) -> io::Result<()> {
        super::table::write_tsv_cells(&[&self.hgvs_g], out)
    }
}

#[derive(Args)]
pub(super) struct Protein {
    #[command(flatten)]
    pub(super) inputs: Inputs,
    /// Reference assembly (HGVS_ASSEMBLY, default GRCh38).
    #[arg(long, value_parser = ["GRCh37", "GRCh38"])]
    pub(super) assembly: Option<String>,
    /// Request one-letter amino acid names.
    #[arg(long)]
    one_letter: bool,
    /// Omit parentheses around known predictions.
    #[arg(long)]
    no_predicted: bool,
}

impl Protein {
    pub(super) fn run(
        &self,
        plan: InputPlan,
        client: &Client,
        output: Output,
        assembly: &str,
    ) -> io::Result<ExitCode> {
        let one_letter = self.one_letter;
        let no_predicted = self.no_predicted;
        let single_assembly = assembly.to_owned();
        let batch_assembly = assembly.to_owned();
        run_inputs(
            client,
            plan,
            output,
            "c-to-p",
            move |worker, variant| {
                let mut req = CToPRequest::new(variant).assembly(&single_assembly);
                if one_letter {
                    req = req.three_letter(false);
                }
                if no_predicted {
                    req = req.predicted(false);
                }
                worker.c_to_p(req)
            },
            |answer| &answer.result,
            move |worker, chunk| {
                let mut req = CToPBatchRequest::new(chunk).assembly(&batch_assembly);
                if one_letter {
                    req = req.three_letter(false);
                }
                if no_predicted {
                    req = req.predicted(false);
                }
                worker.c_to_p_batch(req).collect()
            },
        )
    }
}

impl Row for ProteinProjectionResult {
    fn text(&self, _command: &str, out: &mut dyn Write) -> io::Result<()> {
        match &self.protein.hgvs_p {
            Some(description) => writeln!(out, "{description}"),
            None => super::table::write_tsv_cells(&[&self.input, "no protein prediction"], out),
        }
    }
}
