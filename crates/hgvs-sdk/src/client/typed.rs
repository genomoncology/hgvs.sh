//! People join answers to their own tables by the name they sent. So each answer has it as it was
//! typed, though the service gets it without the spaces around it.

use crate::{
    AnnotationResult, BatchItem, CToGResult, GToCResult, NormalizeResult, ParseResult, Problem,
    ProteinProjectionResult, SearchResult, ValidationResult,
};
use serde_json::Value;

use super::Failure;

pub(super) trait Answer {
    fn input_mut(&mut self) -> &mut String;
}

macro_rules! answers {
    ($($result:ty),+ $(,)?) => {
        $(impl Answer for $result {
            fn input_mut(&mut self) -> &mut String {
                &mut self.input
            }
        })+
    };
}

answers!(
    AnnotationResult,
    CToGResult,
    GToCResult,
    NormalizeResult,
    ParseResult,
    ProteinProjectionResult,
    SearchResult,
    ValidationResult,
);

/// Give an outcome of a list its name as it was typed.
pub(super) fn give_back<T: Answer>(outcome: &mut BatchItem<T>, typed: &str) {
    let input = match outcome {
        BatchItem::Ok { result } => result.input_mut(),
        BatchItem::Error { input, error, .. } => {
            move_span(error, typed);
            input
        }
    };
    typed.clone_into(input);
}

/// The refusal of one name, for the name as it was typed.
pub(super) fn refused(mut failure: Failure, typed: &str) -> Failure {
    move_span(&mut failure.body.error, typed);
    failure
}

/// The service counts the bytes up to the faulty part without the spaces in front.
fn move_span(error: &mut Problem, typed: &str) {
    let spaces = typed.len() - typed.trim_start().len();
    let Some(span) = error.details.as_mut().and_then(|all| all.get_mut("span")) else {
        return;
    };
    for end in ["start", "end"] {
        if let Some(place) = span.get_mut(end)
            && let Some(at) = place.as_u64().and_then(|at| usize::try_from(at).ok())
        {
            *place = Value::from(at + spaces);
        }
    }
}
