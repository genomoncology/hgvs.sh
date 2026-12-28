//! Searching for a variant, and messages that name something the caller can use.

use super::{Client, Failure, request_build, typed};
use crate::{
    BatchItem, Problem, SearchBatchRequest, SearchBatchResponse, SearchRequest, SearchResponse,
    SearchResult, ValidationIssue, ValidationResult,
    core::search::{WireSearchBatchRequest, WireSearchRequest},
    table::GeneReply,
};

/// What the caller types to search, to annotate, to get a protein change, to list a gene, and to
/// limit a batch. The service knows only its own addresses.
#[derive(Clone, Copy)]
pub(super) struct CallNames {
    search: &'static str,
    annotate: &'static str,
    c_to_p: &'static str,
    /// With `{}` where the gene stands.
    gene: &'static str,
    pub(super) batch_size: &'static str,
}

impl Default for CallNames {
    fn default() -> Self {
        Self {
            search: "Client::search",
            annotate: "Client::annotate",
            c_to_p: "Client::c_to_p",
            gene: "Client::gene_variants(\"{}\")",
            batch_size: "Client::with_batch_size",
        }
    }
}

impl CallNames {
    pub(super) fn put_into(self, message: &mut String) {
        for (address, name) in [
            ("`/search`", self.search),
            ("`/annotate`", self.annotate),
            ("`/map/c-to-p`", self.c_to_p),
        ] {
            if message.contains(address) {
                *message = message.replace(address, &format!("`{name}`"));
            }
        }
        // The gene stands inside this address, as in `/gene/BRAF`.
        while let Some((before, rest)) = message.split_once("`/gene/") {
            let Some((gene, after)) = rest.split_once('`') else {
                return;
            };
            *message = format!("{before}`{}`{after}", self.gene.replace("{}", gene));
        }
    }
}

fn empty_name(error: &mut Problem) {
    error.code = "invalid_input".into();
    error.message = "The name is empty.".into();
    error.details = None;
}

/// Refuse an empty name here. The service would only say that it can't read it.
/// Otherwise return it without the spaces around it, as it is sent.
pub(super) fn check_name(typed: &str) -> Result<&str, Failure> {
    let name = typed.trim();
    if !name.is_empty() {
        return Ok(name);
    }
    let mut failure = Failure::local("", "");
    empty_name(&mut failure.body.error);
    Err(failure)
}

impl Client {
    /// Name the caller's own functions or commands in messages. In `gene`, `{}` stands for the gene.
    #[doc(hidden)]
    pub fn with_call_names(
        mut self,
        search: &'static str,
        annotate: &'static str,
        c_to_p: &'static str,
        gene: &'static str,
        batch_size: &'static str,
    ) -> Self {
        self.call_names = CallNames {
            search,
            annotate,
            c_to_p,
            gene,
            batch_size,
        };
        self
    }

    /// Put a refusal inside a batch into the caller's words.
    pub(super) fn reword<T>(&self, item: BatchItem<T>) -> BatchItem<T> {
        match item {
            BatchItem::Error {
                input,
                mut error,
                more,
            } => {
                if input.trim().is_empty() && !error.is_row_fault() {
                    empty_name(&mut error);
                }
                self.call_names.put_into(&mut error.message);
                BatchItem::Error { input, error, more }
            }
            BatchItem::Ok { .. } => item,
        }
    }

    /// The same for what a validation found.
    pub(super) fn reword_issues(&self, result: &mut ValidationResult) {
        for issue in &mut result.issues {
            let (ValidationIssue::InvalidInput { message, .. }
            | ValidationIssue::ReferenceMismatch { message, .. }) = issue;
            self.call_names.put_into(message);
        }
    }

    // A service from before /search answers with its message for an unknown address.
    fn explain_missing(&self, mut failure: Failure) -> Failure {
        if failure.status() == Some(404) && failure.code() == "not_found_route" {
            failure.body.error.message = format!(
                "This service has no search yet. Ask whoever runs it for an update, or send exact names to `{}`.",
                self.call_names.annotate
            );
        }
        failure
    }

    /// List what a gene and protein change, or a paper's spelling of a variant, can mean.
    /// The service lists every DNA change and gives its reason in `result.answer` when one stands out.
    pub fn search(&self, request: impl Into<SearchRequest>) -> Result<SearchResponse, Failure> {
        let request = request.into();
        let name = check_name(&request.variant)?;
        let (assembly, expected) =
            request_build(self.requested_assembly(request.assembly.as_deref())?, name);
        let wire = WireSearchRequest {
            variant: name,
            assembly,
        };
        let valid = |answer: &SearchResponse| answer.result.matches(name, expected);
        let mut answer = self
            .post(&self.search_endpoint, &wire, valid)
            .map_err(|failure| typed::refused(self.explain_missing(failure), &request.variant))?;
        if self.names_build(request.assembly.as_deref()) {
            answer.result.same_number_on_other_build = None;
        }
        answer.result.input = request.variant;
        Ok(answer)
    }

    /// The accessions of all transcripts that the service has of a gene, every version of each. None
    /// if it doesn't know the gene, or is from before it listed them.
    pub fn gene_transcripts(
        &self,
        gene: &str,
        assembly: &str,
    ) -> Result<Option<Vec<String>>, Failure> {
        let is_symbol =
            |sign: char| sign.is_ascii_alphanumeric() || matches!(sign, '-' | '_' | '.');
        if gene.is_empty() || !gene.chars().all(is_symbol) {
            return Ok(None);
        }
        let assembly = self.resolve_assembly(Some(assembly))?;
        let valid = |reply: &GeneReply| reply.is_on(assembly);
        match self.get_gene(gene, "", assembly, valid) {
            Ok(reply) => Ok(Some(reply.into_accessions())),
            Err(failure) if failure.status() == Some(404) => Ok(None),
            Err(failure) => Err(failure),
        }
    }

    /// Search in order. A name that can't be read has its refusal in its place.
    pub fn search_batch<I>(
        &self,
        request: impl Into<SearchBatchRequest<I>>,
    ) -> impl Iterator<Item = Result<BatchItem<SearchResult>, Failure>>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let request = request.into();
        let names_build = self.names_build(request.assembly.as_deref());
        let assembly = self
            .requested_assembly(request.assembly.as_deref())
            .map(|build| build.map(str::to_owned));
        self.chunks_with(
            request.variants,
            request.assembly.is_none() && self.defaults.assembly.is_none(),
            assembly,
            move |client, assembly, variants| {
                let (assembly, expected) = request_build(
                    assembly.as_deref(),
                    variants.first().map_or("", String::as_str),
                );
                let chunk = WireSearchBatchRequest { variants, assembly };
                let valid = |reply: &SearchBatchResponse| reply.matches(variants, expected);
                let reply = client
                    .post(&client.search_endpoint, &chunk, valid)
                    .map_err(|failure| client.explain_missing(failure))?;
                let mut items = reply.into_checked_items();
                if names_build {
                    for item in &mut items {
                        if let BatchItem::Ok { result } = item {
                            result.same_number_on_other_build = None;
                        }
                    }
                }
                Ok(items)
            },
        )
    }
}
