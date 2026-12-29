//! A gene's totals, and a walk through its listed variants. The list of them is whole, or it ends with a failure.

use super::{BatchQueue, Client, Failure, LOOKUP_RESPONSE_LIMIT, check_name};
use crate::core::with_envelope;
use crate::{BatchItem, Gene, GenePage, GeneRequest, GeneResponse, GeneVariant};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{collections::HashSet, fmt::Write, sync::Arc, vec};
use ureq::http::Uri;

/// The reason when the service's data changed between two pages.
const CHANGED: &str = "list_changed";

/// The listed variants of a gene in the service's order, returned by [`Client::gene_variants`].
///
/// It asks for the pages while you read, a few at once. If a page fails, or the service gets new
/// data in the middle, the last item is a failure that says how far the list got. So a loop that
/// ends without a failure has seen every listed variant.
#[derive(Debug)]
pub struct GeneVariants {
    gene: Arc<Gene>,
    pages: BatchQueue<GenePage>,
    next_page: u32,
    given: u32,
    seen: HashSet<u64>,
    here: vec::IntoIter<GeneVariant>,
    ended: bool,
}

/// The gene's part of an address. A name can hold any sign, and only the plain ones go as they are.
fn encoded(gene: &str) -> Result<String, Failure> {
    if gene.bytes().all(|byte| byte == b'.') {
        let message = format!("`{gene}` isn't the name of a gene.");
        return Err(Failure::local("invalid_input", &message));
    }
    let mut part = String::with_capacity(gene.len());
    for byte in gene.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            part.push(char::from(byte));
        } else {
            let _ = write!(part, "%{byte:02X}");
        }
    }
    Ok(part)
}

/// A service from before the genes answers with its message for an unknown address.
fn explain_missing(mut failure: Failure) -> Failure {
    if failure.code() == "not_found_route" {
        failure.body.error.message =
            "This service has no gene lists yet. Ask whoever runs it for an update.".into();
    }
    failure
}

impl Client {
    pub(super) fn get_gene<T: DeserializeOwned>(
        &self,
        gene: &str,
        rest: &str,
        assembly: &str,
        valid: impl FnOnce(&mut T) -> bool,
    ) -> Result<T, Failure> {
        let gene = encoded(gene)?;
        let endpoint: Uri = format!("{}{gene}{rest}?assembly={assembly}", self.gene_endpoint)
            .parse()
            .map_err(|_| Failure::local("invalid_input", "Cannot encode request"))?;
        self.exchange(&endpoint, None, LOOKUP_RESPONSE_LIMIT, valid)
    }

    /// What ClinVar holds for a gene: how many variants, their classifications for inherited disease
    /// and for tumors, the ones to read first, and what isn't listed.
    ///
    /// A gene without a record is an answer with zero variants.
    pub fn gene(&self, request: impl Into<GeneRequest>) -> Result<GeneResponse, Failure> {
        let request = request.into();
        let name = check_name(&request.gene)?;
        let assembly = self.resolve_assembly(request.assembly.as_deref())?;
        let valid = |answer: &mut GeneResponse| answer.matches(assembly);
        let mut answer = self
            .get_gene(name, "", assembly, valid)
            .map_err(explain_missing)?;
        answer.result.input = request.gene;
        Ok(answer)
    }

    /// Go through the variants the service can list for a gene, in its order.
    ///
    /// This asks for the gene's totals and returns. The pages come while you read.
    ///
    /// ```no_run
    /// # fn main() -> Result<(), hgvs_sh::Failure> {
    /// # let client = hgvs_sh::Client::new("https://hgvs.example")?;
    /// for variant in client.gene_variants("BRCA1")? {
    ///     println!("{}", variant?.hgvs_g);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn gene_variants(&self, request: impl Into<GeneRequest>) -> Result<GeneVariants, Failure> {
        let gene = Arc::new(self.gene(request)?.result);
        let mut client = self.clone();
        // Each input of the queue is the number of a page.
        client.batch_size = Some(1);
        let totals = gene.clone();
        let mut pages = client.batch_queue(move |client, numbers| {
            let mut pages = Vec::with_capacity(numbers.len());
            for number in numbers {
                pages.push(BatchItem::Ok {
                    result: fetch_page(client, &totals, number)?,
                });
            }
            Ok(pages)
        });
        pages.inline = client.open_requests() == 1;
        Ok(GeneVariants {
            gene,
            pages,
            next_page: 1,
            given: 0,
            seen: HashSet::new(),
            here: Vec::new().into_iter(),
            ended: false,
        })
    }
}

fn fetch_page(client: &Client, gene: &Gene, number: &str) -> Result<GenePage, Failure> {
    let page = number.parse().unwrap_or_default();
    let rest = format!("/variants/{number}");
    let valid = |answer: &mut GenePage| answer.matches(&gene.assembly, page);
    client.get_gene(&gene.gene, &rest, &gene.assembly, valid)
}

impl GeneVariants {
    /// The gene's totals, asked for before the first page.
    pub fn gene(&self) -> &Gene {
        &self.gene
    }

    /// The variants of the next page, or what is left of one that [`next`](Iterator::next) began.
    /// None after the last page and after a failure.
    pub fn next_page(&mut self) -> Option<Result<Vec<GeneVariant>, Failure>> {
        self.next_page_with(|| {})
    }

    /// The same, with a call every moment while it waits.
    #[doc(hidden)]
    pub fn next_page_with(
        &mut self,
        mut tick: impl FnMut(),
    ) -> Option<Result<Vec<GeneVariant>, Failure>> {
        let left: Vec<_> = self.here.by_ref().collect();
        if !left.is_empty() {
            return Some(Ok(left));
        }
        while !self.ended {
            while self.next_page <= self.gene.pages && self.pages.has_capacity() {
                self.pages.add(self.next_page.to_string());
                self.next_page += 1;
            }
            if self.next_page > self.gene.pages {
                self.pages.finish();
            }
            let answer = match self.pages.pop(&mut tick) {
                None if self.given == self.gene.variants => {
                    self.ended = true;
                    return None;
                }
                None => Err(Failure::local(
                    "invalid_response",
                    "The service named fewer pages than its list needs.",
                )),
                // There is room for another request.
                Some(Ok(answer)) if answer.is_empty() => continue,
                Some(Ok(answer)) => self.take(answer),
                Some(Err(failure)) => Err(self.explain(failure)),
            };
            self.ended = answer.is_err();
            return Some(answer.map_err(|failure| self.say_how_far(failure)));
        }
        None
    }

    /// Accept a page only if it belongs to the same list as the totals and the pages before it.
    fn take(&mut self, answer: Vec<BatchItem<GenePage>>) -> Result<Vec<GeneVariant>, Failure> {
        let mut variants = Vec::new();
        for item in answer {
            let page = match item {
                BatchItem::Ok { result } => result,
                BatchItem::Error { error, more, .. } => {
                    let mut failure = Failure::local("", "");
                    failure.body.error = error;
                    failure.body.more = more;
                    return Err(failure);
                }
            };
            if let Some(message) = page.changed_since(&self.gene) {
                return Err(Failure::local(CHANGED, &message));
            }
            let before = u64::from(page.page.saturating_sub(1)) * u64::from(page.per_page);
            let is_new = |row: &GeneVariant| self.seen.insert(row.clinvar.variant_id);
            // The service can hold another list under the same release, such as in another order.
            if before != u64::from(self.given) || !page.rows.iter().all(is_new) {
                return Err(changed());
            }
            self.given += u32::try_from(page.rows.len()).unwrap_or(u32::MAX);
            for mut row in page.rows {
                row.input = Some(self.gene.input.clone());
                row.gene = Some(self.gene.gene.clone());
                row.assembly = Some(self.gene.assembly.clone());
                row.canonical_set.clone_from(&self.gene.canonical_set);
                row.releases = Some(self.gene.releases.clone());
                row.more = with_envelope(row.more, &page.more, &[]);
                variants.push(row);
            }
        }
        Ok(variants)
    }

    /// The totals named this gene and this page. If the service has one of them no more, its data changed.
    fn explain(&self, failure: Failure) -> Failure {
        match failure.code() {
            "not_found_route" | "gene_not_found" => changed(),
            _ => failure,
        }
    }

    fn say_how_far(&self, mut failure: Failure) -> Failure {
        let Gene { gene, variants, .. } = &*self.gene;
        let error = &mut failure.body.error;
        let _ = write!(
            error.message,
            " Stopped after {} of {variants} variants of {gene}.",
            self.given
        );
        let details = error.details.get_or_insert_with(|| json!({}));
        if let Value::Object(details) = details {
            details.insert("completed".into(), self.given.into());
            details.insert("variants".into(), (*variants).into());
        }
        failure
    }
}

fn changed() -> Failure {
    Failure::local(
        CHANGED,
        "The service's list changed before it was complete. Ask for it again.",
    )
}

impl Iterator for GeneVariants {
    type Item = Result<GeneVariant, Failure>;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            if let Some(variant) = self.here.next() {
                return Some(Ok(variant));
            }
            match self.next_page()? {
                Ok(page) => self.here = page.into_iter(),
                Err(failure) => return Some(Err(failure)),
            }
        }
    }
}
