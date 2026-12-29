//! One blocking operation per mapping request or chunk.

use super::{Client, Failure, check_name, request_build, typed};
use crate::{
    BatchItem, CToGBatchRequest, CToGBatchResponse, CToGRequest, CToGResponse, CToGResult,
    CToPBatchRequest, CToPBatchResponse, CToPRequest, CToPResponse, GToCBatchRequest,
    GToCBatchResponse, GToCRequest, GToCResponse, GToCResult, ProteinProjectionResult,
    core::{
        mapping::{WireCToGBatchRequest, WireCToGRequest, WireGToCBatchRequest, WireGToCRequest},
        protein::{WireCToPBatchRequest, WireCToPRequest},
    },
};

impl Client {
    /// Request a coding-to-protein projection, including unknown and absent outcomes.
    pub fn c_to_p(&self, request: impl Into<CToPRequest>) -> Result<CToPResponse, Failure> {
        let request = request.into();
        let name = check_name(&request.variant)?;
        let (assembly, expected) =
            request_build(self.requested_assembly(request.assembly.as_deref())?, name);
        let wire = WireCToPRequest {
            variant: name,
            assembly,
            three_letter: request.three_letter,
            predicted: request.predicted,
        };
        let mut answer = self
            .post(&self.c_to_p_endpoint, &wire, |answer: &mut CToPResponse| {
                answer.result.matches(name, expected, request.predicted)
            })
            .map_err(|failure| typed::refused(failure, &request.variant))?;
        answer.result.input = request.variant;
        Ok(answer)
    }

    /// Keep duplicate inputs and individual refusals in their original positions.
    pub fn c_to_p_batch<I>(
        &self,
        request: impl Into<CToPBatchRequest<I>>,
    ) -> impl Iterator<Item = Result<BatchItem<ProteinProjectionResult>, Failure>>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let request = request.into();
        let assembly = self
            .requested_assembly(request.assembly.as_deref())
            .map(|build| build.map(str::to_owned));
        let three_letter = request.three_letter;
        let predicted = request.predicted;
        self.chunks_with(
            request.variants,
            request.assembly.is_none() && self.defaults.assembly.is_none(),
            assembly,
            move |client, assembly, variants| {
                let (assembly, expected) = request_build(
                    assembly.as_deref(),
                    variants.first().map_or("", String::as_str),
                );
                let chunk = WireCToPBatchRequest {
                    variants,
                    assembly,
                    three_letter,
                    predicted,
                };
                let reply: CToPBatchResponse = client.post(
                    &client.c_to_p_endpoint,
                    &chunk,
                    |answer: &mut CToPBatchResponse| answer.matches(variants, expected, predicted),
                )?;
                Ok(reply.into_items())
            },
        )
    }

    /// Map to an explicit transcript or use the service's selection in the same request.
    pub fn g_to_c(&self, request: impl Into<GToCRequest>) -> Result<GToCResponse, Failure> {
        let request = request.into();
        let name = check_name(&request.variant)?;
        let (assembly, expected) =
            request_build(self.requested_assembly(request.assembly.as_deref())?, name);
        let wire = WireGToCRequest {
            variant: name,
            assembly,
            normalize: request.normalize,
            transcript: request.transcript.as_deref(),
        };
        let mut answer = self
            .post(&self.g_to_c_endpoint, &wire, |answer: &mut GToCResponse| {
                answer
                    .result
                    .matches(name, expected, request.transcript.as_deref())
            })
            .map_err(|failure| typed::refused(failure, &request.variant))?;
        answer.result.input = request.variant;
        Ok(answer)
    }

    /// Map genomic inputs in order, preserving individual refusals.
    pub fn g_to_c_batch<I>(
        &self,
        request: impl Into<GToCBatchRequest<I>>,
    ) -> impl Iterator<Item = Result<BatchItem<GToCResult>, Failure>>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let request = request.into();
        let assembly = self
            .requested_assembly(request.assembly.as_deref())
            .map(|build| build.map(str::to_owned));
        let normalize = request.normalize;
        let transcript = request.transcript;
        self.chunks_with(
            request.variants,
            request.assembly.is_none() && self.defaults.assembly.is_none(),
            assembly,
            move |client, assembly, variants| {
                let (assembly, expected) = request_build(
                    assembly.as_deref(),
                    variants.first().map_or("", String::as_str),
                );
                let chunk = WireGToCBatchRequest {
                    variants,
                    assembly,
                    normalize,
                    transcript: transcript.as_deref(),
                };
                let reply: GToCBatchResponse = client.post(
                    &client.g_to_c_endpoint,
                    &chunk,
                    |answer: &mut GToCBatchResponse| {
                        answer.matches(variants, expected, transcript.as_deref())
                    },
                )?;
                Ok(reply.into_items())
            },
        )
    }

    /// Map a transcript coordinate to the requested assembly.
    pub fn c_to_g(&self, request: impl Into<CToGRequest>) -> Result<CToGResponse, Failure> {
        let request = request.into();
        let name = check_name(&request.variant)?;
        let (assembly, expected) =
            request_build(self.requested_assembly(request.assembly.as_deref())?, name);
        let wire = WireCToGRequest {
            variant: name,
            assembly,
            normalize: request.normalize,
            in_par: request.in_par,
        };
        let mut answer = self
            .post(&self.c_to_g_endpoint, &wire, |answer: &mut CToGResponse| {
                answer.result.matches(name, expected, request.in_par)
            })
            .map_err(|failure| typed::refused(failure, &request.variant))?;
        answer.result.input = request.variant;
        Ok(answer)
    }

    /// Map transcript coordinates in order, preserving individual refusals.
    pub fn c_to_g_batch<I>(
        &self,
        request: impl Into<CToGBatchRequest<I>>,
    ) -> impl Iterator<Item = Result<BatchItem<CToGResult>, Failure>>
    where
        I: IntoIterator,
        I::Item: AsRef<str>,
    {
        let request = request.into();
        let assembly = self
            .requested_assembly(request.assembly.as_deref())
            .map(|build| build.map(str::to_owned));
        let normalize = request.normalize;
        let in_par = request.in_par;
        self.chunks_with(
            request.variants,
            request.assembly.is_none() && self.defaults.assembly.is_none(),
            assembly,
            move |client, assembly, variants| {
                let (assembly, expected) = request_build(
                    assembly.as_deref(),
                    variants.first().map_or("", String::as_str),
                );
                let chunk = WireCToGBatchRequest {
                    variants,
                    assembly,
                    normalize,
                    in_par,
                };
                let reply: CToGBatchResponse = client.post(
                    &client.c_to_g_endpoint,
                    &chunk,
                    |answer: &mut CToGBatchResponse| answer.matches(variants, expected, in_par),
                )?;
                Ok(reply.into_items())
            },
        )
    }
}
