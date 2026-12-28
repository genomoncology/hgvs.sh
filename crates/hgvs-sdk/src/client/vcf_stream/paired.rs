//! A pipe cannot rewind. Replay only rows that survived screening, with their original replies.
use super::{AltEntry, AnnotationResult, Answer, BufRead, BufReader, File, Outcome, Row, io};
use crate::client::atomic::AtomicFile;
use crate::{
    Problem,
    vcf::{Calls, Hits, Question, Screened},
};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
enum Saved {
    Answer(Box<AnnotationResult>, Option<Box<AnnotationResult>>),
    Error(String, Problem, serde_json::Map<String, serde_json::Value>),
    Skip(usize),
}

pub(super) struct Paired {
    hits: Hits,
    file: AtomicFile,
    reader: Option<BufReader<File>>,
    reasons: Vec<&'static str>,
    at: usize,
}

impl Paired {
    pub(super) fn new() -> io::Result<Self> {
        Ok(Self {
            hits: Hits::default(),
            file: AtomicFile::spool()?,
            reader: None,
            reasons: Vec::new(),
            at: 0,
        })
    }

    pub(super) fn reading(&self) -> bool {
        self.reader.is_some()
    }

    pub(super) fn collect(
        &mut self,
        child: Option<usize>,
        row: &Row<'_>,
        found: &[Answer],
        screened: &[Screened],
        entries: &[AltEntry],
        question: &Question,
    ) {
        for (i, ((screen, answer), entry)) in screened.iter().zip(found).zip(entries).enumerate() {
            if *answer == Answer::No {
                continue;
            }
            let Some(origin) = screen.origin else {
                continue;
            };
            let mut cut;
            let shown = entry.shown.as_deref().or_else(|| entry.outcome.reply());
            let shown = if question.every_transcript
                && entry.shown.is_none()
                && let Some(reply) = shown
            {
                cut = reply.clone();
                question.cut_transcripts(&mut cut);
                Some(&cut)
            } else {
                shown
            };
            let calls = child.map_or_else(Calls::default, |place| Calls::read(row, i + 1, place));
            self.hits.add(row.number, origin, calls, *answer, shown);
        }
    }

    pub(super) fn write(
        &mut self,
        number: usize,
        line: &str,
        entries: Vec<AltEntry>,
    ) -> io::Result<()> {
        let saved: Vec<_> = entries
            .into_iter()
            .map(|entry| {
                let value = match entry.outcome {
                    Outcome::Ok { result } => Saved::Answer(result, entry.shown),
                    Outcome::Error { input, error, more } => Saved::Error(input, error, more),
                    Outcome::NotLookedUp { reason } => {
                        let at = self
                            .reasons
                            .iter()
                            .position(|s| *s == reason)
                            .unwrap_or_else(|| {
                                self.reasons.push(reason);
                                self.reasons.len() - 1
                            });
                        Saved::Skip(at)
                    }
                };
                (entry.alt, value)
            })
            .collect();
        let mut bytes = serde_json::to_vec(&(number, line, saved))?;
        bytes.push(b'\n');
        self.file.append(&bytes)
    }

    pub(super) fn next(&mut self) -> io::Result<Option<(usize, String, Vec<AltEntry>)>> {
        if self.reader.is_none() {
            self.reader = Some(BufReader::new(self.file.read_back()?))
        }
        let mut bytes = Vec::new();
        let Some(reader) = &mut self.reader else {
            return Ok(None);
        };
        if reader.read_until(b'\n', &mut bytes)? == 0 {
            return Ok(None);
        }
        let (number, line, saved): (usize, String, Vec<(String, Saved)>) =
            serde_json::from_slice(&bytes)?;
        let mut entries = Vec::new();
        for (alt, value) in saved {
            let (outcome, shown) = match value {
                Saved::Answer(result, shown) => (Outcome::Ok { result }, shown),
                Saved::Error(input, error, more) => (Outcome::Error { input, error, more }, None),
                Saved::Skip(at) => {
                    let reason = self
                        .reasons
                        .get(at)
                        .ok_or_else(|| io::Error::other("Missing reason"))?;
                    (Outcome::NotLookedUp { reason }, None)
                }
            };
            entries.push(AltEntry {
                alt,
                outcome,
                shown,
                partners: None,
                warnings: None,
                lines: Vec::new(),
            });
        }
        Ok(Some((number, line, entries)))
    }

    pub(super) fn resolve(
        &mut self,
        found: &mut [Answer],
        entries: &mut [AltEntry],
        detailed: bool,
    ) {
        for (answer, entry) in found.iter_mut().zip(entries) {
            if *answer != Answer::No {
                entry.partners = detailed.then(Vec::new);
                *answer = self.hits.answer(self.at, entry.partners.as_mut());
                self.at += 1;
            }
        }
    }
}
