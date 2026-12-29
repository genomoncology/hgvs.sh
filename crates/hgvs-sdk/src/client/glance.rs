//! Open a line of a variant's summary with one call.

use super::{Client, Failure};
use crate::{AnnotationResult, Gene, OpenWith, SummaryLine, core::glance::Question};

/// What stands behind a line of a summary, returned by [`Client::open_line`].
#[derive(Clone, Debug)]
pub enum Opened {
    /// The variant with the parts that the line names, or another variant.
    Variant(Box<AnnotationResult>),
    /// The gene's totals.
    Gene(Box<Gene>),
}

impl Client {
    /// Ask for everything behind a line of the summary of `answer`.
    ///
    /// ```no_run
    /// # fn main() -> Result<(), hgvs_sh::Failure> {
    /// # let client = hgvs_sh::Client::new("https://hgvs.example")?;
    /// let answer = client.annotate("NM_004333.6:c.1799T>A")?.result;
    /// for line in answer.summary.iter().flatten() {
    ///     println!("{}: {}", line.about, line.finding);
    ///     if line.about == "frequency" {
    ///         println!("{:?}", client.open_line(&answer, line)?);
    ///     }
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn open_line(
        &self,
        answer: &AnnotationResult,
        line: &SummaryLine,
    ) -> Result<Opened, Failure> {
        let open = line.open.clone().unwrap_or_default();
        self.open_with(&answer.input, &answer.assembly, &open)
    }

    /// The same for a caller that has only these parts of the answer.
    #[doc(hidden)]
    pub fn open_with(
        &self,
        variant: &str,
        assembly: &str,
        open: &OpenWith,
    ) -> Result<Opened, Failure> {
        let refused = |message: &str| Failure::local("invalid_input", message);
        if *open == OpenWith::default() {
            return Err(refused("There is nothing more behind this line."));
        }
        match open.question(variant, assembly) {
            // Not checked against the fields that this version knows, because a newer service names its own.
            Some(Question::Variant(request)) => {
                let answer = self.ask_annotation(request)?;
                Ok(Opened::Variant(Box::new(answer.result)))
            }
            Some(Question::Gene(request)) => Ok(Opened::Gene(Box::new(self.gene(request)?.result))),
            None => Err(refused(
                "This version can't open the line. Update the client to read it.",
            )),
        }
    }
}
