// Generated from schemas/*.json. Do not edit.
fn allele_key_to_owned(key: &AlleleKey) -> Result<OwnedListSexp> {
    let mut out = OwnedListSexp::new(4, true)?;
    out.set_name_and_value(0, "chrom", OwnedStringSexp::try_from_scalar(&key.chrom)?)?;
    out.set_name_and_value(1, "pos", OwnedRealSexp::try_from_scalar(exact_double(key.pos)?)?)?;
    out.set_name_and_value(2, "ref", OwnedStringSexp::try_from_scalar(&key.reference)?)?;
    out.set_name_and_value(3, "alt", OwnedStringSexp::try_from_scalar(&key.alt)?)?;
    Ok(out)
}

fn service_info_to_owned(info: ServiceInfo) -> Result<OwnedListSexp> {
    let mut limits = OwnedListSexp::new(6, true)?;
    limits.set_name_and_value(0, "max_batch_size", OwnedRealSexp::try_from_scalar(exact_double(info.limits.max_batch_size.get())?)?)?;
    limits.set_name_and_value(1, "max_hgvs_len", OwnedRealSexp::try_from_scalar(exact_double(info.limits.max_hgvs_len.get())?)?)?;
    limits.set_name_and_value(2, "max_indel_span", OwnedRealSexp::try_from_scalar(exact_double(info.limits.max_indel_span.get())?)?)?;
    limits.set_name_and_value(3, "max_literal_insert_len", OwnedRealSexp::try_from_scalar(exact_double(info.limits.max_literal_insert_len.get())?)?)?;
    limits.set_name_and_value(4, "max_body_bytes", OwnedRealSexp::try_from_scalar(exact_double(info.limits.max_body_bytes.get())?)?)?;
    let mut max_transcripts = OwnedRealSexp::new(1)?;
    match info.limits.max_transcripts {
        Some(limit) => max_transcripts.set_elt(0, exact_double(limit.get())?)?,
        None => max_transcripts.set_na(0)?,
    }
    limits.set_name_and_value(5, "max_transcripts", max_transcripts)?;

    let mut out = OwnedListSexp::new(5, true)?;
    out.set_name_and_value(0, "version", OwnedStringSexp::try_from_scalar(&info.version)?)?;
    out.set_name_and_value(1, "assemblies", assemblies_to_df(&info.assemblies)?)?;
    out.set_name_and_value(2, "transports", str_vec_to_owned(&info.transports)?)?;
    out.set_name_and_value(3, "limits", limits)?;
    let fields: Sexp = match info.fields {
        Some(map) => named_str_map_to_owned(&map)?.into(),
        None => NullSexp.into(),
    };
    out.set_name_and_value(4, "fields", fields)?;
    Ok(out)
}

fn somatic_only_to_owned(found: &SomaticOnly) -> Result<OwnedListSexp> {
    let mut out = OwnedListSexp::new(3, true)?;
    out.set_name_and_value(0, "count", OwnedRealSexp::try_from_scalar(exact_double(found.count)?)?)?;
    out.set_name_and_value(1, "total", OwnedRealSexp::try_from_scalar(exact_double(found.total)?)?)?;
    out.set_name_and_value(2, "message", OwnedStringSexp::try_from_scalar(&found.message)?)?;
    Ok(out)
}

fn only_together_to_owned(found: &OnlyTogether) -> Result<OwnedListSexp> {
    let mut out = OwnedListSexp::new(2, true)?;
    out.set_name_and_value(0, "variant_id", OwnedRealSexp::try_from_scalar(exact_double(found.variant_id.get())?)?)?;
    out.set_name_and_value(1, "combinations", combinations_to_df(&found.combinations)?)?;
    Ok(out)
}

fn as_haplotype_to_owned(found: &AsHaplotype) -> Result<OwnedListSexp> {
    let mut out = OwnedListSexp::new(3, true)?;
    out.set_name_and_value(0, "variant_id", OwnedRealSexp::try_from_scalar(exact_double(found.variant_id.get())?)?)?;
    out.set_name_and_value(1, "name", OwnedStringSexp::try_from_scalar(&found.name)?)?;
    out.set_name_and_value(2, "classified_for", one_text(found.classified_for.as_deref())?)?;
    Ok(out)
}

fn at_place_to_owned(found: &AtPlace) -> Result<OwnedListSexp> {
    let mut out = OwnedListSexp::new(3, true)?;
    out.set_name_and_value(0, "message", OwnedStringSexp::try_from_scalar(&found.message)?)?;
    out.set_name_and_value(1, "address", OwnedStringSexp::try_from_scalar(&found.address)?)?;
    out.set_name_and_value(2, "hgvs_c", one_text(found.hgvs_c.as_deref())?)?;
    Ok(out)
}

fn assemblies_to_df(rows: &[AssemblyInfo]) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut name = OwnedStringSexp::new(n)?;
    let mut sources = OwnedListSexp::new(n, false)?;
    let mut fields = OwnedListSexp::new(n, false)?;
    let mut releases = OwnedListSexp::new(n, false)?;
    let mut catalogs = OwnedListSexp::new(n, false)?;
    let mut transcript_ranking = OwnedLogicalSexp::new(n)?;
    for (i, res) in rows.iter().enumerate() {
        name.set_elt(i, &res.name)?;
        sources.set_value(i, str_vec_to_owned(&res.sources)?)?;
        fields.set_value(i, str_vec_to_owned(&res.fields)?)?;
        releases.set_value(i, named_str_map_to_owned(&res.releases)?)?;
        catalogs.set_value(i, str_vec_to_owned(&res.catalogs)?)?;
        transcript_ranking.set_elt(i, res.transcript_ranking)?;
    }

    let mut df = OwnedListSexp::new(6, true)?;
    df.set_name_and_value(0, "name", name)?;
    df.set_name_and_value(1, "sources", sources)?;
    df.set_name_and_value(2, "fields", fields)?;
    df.set_name_and_value(3, "releases", releases)?;
    df.set_name_and_value(4, "catalogs", catalogs)?;
    df.set_name_and_value(5, "transcript_ranking", transcript_ranking)?;
    make_data_frame(df, n)
}

fn parse_rows_to_df(rows: Vec<RowOutcome<ParseResult>>) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut input = OwnedStringSexp::new(n)?;
    let mut syntax = OwnedStringSexp::new(n)?;
    let mut hgvs = OwnedStringSexp::new(n)?;
    let mut accession = OwnedStringSexp::new(n)?;
    let mut molecule = OwnedStringSexp::new(n)?;
    let mut location = OwnedListSexp::new(n, false)?;
    let mut edit = OwnedListSexp::new(n, false)?;
    let mut predicted = OwnedLogicalSexp::new(n)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.into_iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                syntax.set_elt(i, &res.syntax)?;
                hgvs.set_elt(i, &res.hgvs)?;
                set_opt_str(&mut accession, i, res.accession.as_deref())?;
                molecule.set_elt(i, &res.molecule)?;
                if let Some(items) = res.location {
                    location.set_value(i, json_map_to_owned(items)?)?;
                }
                edit.set_value(i, json_map_to_owned(res.edit)?)?;
                predicted.set_elt(i, res.predicted)?;
                errors.set(i, None)?;
            }
            RowOutcome::Refused { input: raw, error, .. } => {
                set_opt_str(&mut input, i, raw.as_deref())?;
                syntax.set_na(i)?;
                hgvs.set_na(i)?;
                accession.set_na(i)?;
                molecule.set_na(i)?;
                predicted.set_na(i)?;
                errors.set(i, Some(&error))?;
            }
        }
    }

    let mut df = OwnedListSexp::new(13, true)?;
    df.set_name_and_value(0, "input", input)?;
    df.set_name_and_value(1, "syntax", syntax)?;
    df.set_name_and_value(2, "hgvs", hgvs)?;
    df.set_name_and_value(3, "accession", accession)?;
    df.set_name_and_value(4, "molecule", molecule)?;
    df.set_name_and_value(5, "location", location)?;
    df.set_name_and_value(6, "edit", edit)?;
    df.set_name_and_value(7, "predicted", predicted)?;
    errors.insert(&mut df, 8, 11, "")?;
    make_data_frame(df, n)
}

fn validate_rows_to_df(rows: Vec<RowOutcome<ValidationResult>>) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut input = OwnedStringSexp::new(n)?;
    let mut assembly = OwnedStringSexp::new(n)?;
    let mut valid = OwnedLogicalSexp::new(n)?;
    let mut syntax_ok = OwnedLogicalSexp::new(n)?;
    let mut reference_ok = OwnedLogicalSexp::new(n)?;
    let mut expected_ref = OwnedStringSexp::new(n)?;
    let mut observed_ref = OwnedStringSexp::new(n)?;
    let mut issues = OwnedListSexp::new(n, false)?;
    let mut matching_assembly = OwnedStringSexp::new(n)?;
    let mut matching_name = OwnedStringSexp::new(n)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.into_iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                assembly.set_elt(i, &res.assembly)?;
                valid.set_elt(i, res.valid)?;
                syntax_ok.set_elt(i, res.syntax_ok)?;
                match res.reference_ok {
                    ReferenceCheck::Checked(ok) => reference_ok.set_elt(i, ok)?,
                    ReferenceCheck::Unchecked => reference_ok.set_na(i)?,
                }
                set_opt_str(&mut expected_ref, i, res.expected_ref.as_deref())?;
                set_opt_str(&mut observed_ref, i, res.observed_ref.as_deref())?;
                issues.set_value(i, issues_to_df(&res.issues)?)?;
                set_opt_str(&mut matching_assembly, i, res.matching_assembly.as_deref())?;
                set_opt_str(&mut matching_name, i, res.matching_name.as_deref())?;
                errors.set(i, None)?;
            }
            RowOutcome::Refused { input: raw, error, .. } => {
                set_opt_str(&mut input, i, raw.as_deref())?;
                assembly.set_na(i)?;
                valid.set_na(i)?;
                syntax_ok.set_na(i)?;
                reference_ok.set_na(i)?;
                expected_ref.set_na(i)?;
                observed_ref.set_na(i)?;
                matching_assembly.set_na(i)?;
                matching_name.set_na(i)?;
                errors.set(i, Some(&error))?;
            }
        }
    }

    let mut df = OwnedListSexp::new(15, true)?;
    df.set_name_and_value(0, "input", input)?;
    df.set_name_and_value(1, "assembly", assembly)?;
    df.set_name_and_value(2, "valid", valid)?;
    df.set_name_and_value(3, "syntax_ok", syntax_ok)?;
    df.set_name_and_value(4, "reference_ok", reference_ok)?;
    df.set_name_and_value(5, "expected_ref", expected_ref)?;
    df.set_name_and_value(6, "observed_ref", observed_ref)?;
    df.set_name_and_value(7, "issues", issues)?;
    errors.insert(&mut df, 8, 11, "")?;
    df.set_name_and_value(13, "matching_assembly", matching_assembly)?;
    df.set_name_and_value(14, "matching_name", matching_name)?;
    make_data_frame(df, n)
}

fn normalize_rows_to_df(rows: Vec<RowOutcome<NormalizeResult>>) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut input = OwnedStringSexp::new(n)?;
    let mut assembly = OwnedStringSexp::new(n)?;
    let mut hgvs_g = OwnedStringSexp::new(n)?;
    let mut shift = OwnedStringSexp::new(n)?;
    let mut allele_key = OwnedListSexp::new(n, false)?;
    let mut edit_kind = OwnedStringSexp::new(n)?;
    let mut moved_by = OwnedRealSexp::new(n)?;
    let mut left_bound = OwnedRealSexp::new(n)?;
    let mut right_bound = OwnedRealSexp::new(n)?;
    let mut address = OwnedStringSexp::new(n)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.into_iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                assembly.set_elt(i, &res.assembly)?;
                hgvs_g.set_elt(i, &res.hgvs_g)?;
                shift.set_elt(i, &res.shift.to_string())?;
                allele_key.set_value(i, allele_key_to_owned(&res.allele_key)?)?;
                edit_kind.set_elt(i, &res.edit_kind.to_string())?;
                moved_by.set_elt(i, exact_double(res.moved_by)?)?;
                left_bound.set_elt(i, exact_double(res.left_bound)?)?;
                right_bound.set_elt(i, exact_double(res.right_bound)?)?;
                set_opt_str(&mut address, i, res.address.as_deref())?;
                errors.set(i, None)?;
            }
            RowOutcome::Refused { input: raw, error, .. } => {
                set_opt_str(&mut input, i, raw.as_deref())?;
                assembly.set_na(i)?;
                hgvs_g.set_na(i)?;
                shift.set_na(i)?;
                edit_kind.set_na(i)?;
                moved_by.set_na(i)?;
                left_bound.set_na(i)?;
                right_bound.set_na(i)?;
                address.set_na(i)?;
                errors.set(i, Some(&error))?;
            }
        }
    }

    let mut df = OwnedListSexp::new(15, true)?;
    df.set_name_and_value(0, "input", input)?;
    df.set_name_and_value(1, "assembly", assembly)?;
    df.set_name_and_value(2, "hgvs_g", hgvs_g)?;
    df.set_name_and_value(3, "shift", shift)?;
    df.set_name_and_value(4, "allele_key", allele_key)?;
    df.set_name_and_value(5, "edit_kind", edit_kind)?;
    df.set_name_and_value(6, "moved_by", moved_by)?;
    df.set_name_and_value(7, "left_bound", left_bound)?;
    df.set_name_and_value(8, "right_bound", right_bound)?;
    errors.insert(&mut df, 9, 12, "")?;
    df.set_name_and_value(14, "address", address)?;
    make_data_frame(df, n)
}

fn g_to_c_rows_to_df(rows: Vec<RowOutcome<GToCResult>>) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut input = OwnedStringSexp::new(n)?;
    let mut assembly = OwnedStringSexp::new(n)?;
    let mut canonical_set = OwnedStringSexp::new(n)?;
    let mut releases = OwnedListSexp::new(n, false)?;
    let mut hgvs_g = OwnedStringSexp::new(n)?;
    let mut transcript = OwnedStringSexp::new(n)?;
    let mut catalog = OwnedStringSexp::new(n)?;
    let mut gene = OwnedStringSexp::new(n)?;
    let mut strand = OwnedStringSexp::new(n)?;
    let mut canonical = OwnedLogicalSexp::new(n)?;
    let mut label = OwnedStringSexp::new(n)?;
    let mut mane_ensembl = OwnedStringSexp::new(n)?;
    let mut chosen_version = OwnedStringSexp::new(n)?;
    let mut hgvs_c = OwnedStringSexp::new(n)?;
    let mut location = LocationColumns::new(n)?;
    let mut address = OwnedStringSexp::new(n)?;
    let mut from_splice_site = OwnedRealSexp::new(n)?;
    let mut gene_today = OwnedStringSexp::new(n)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.into_iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                assembly.set_elt(i, &res.assembly)?;
                set_opt_str(&mut canonical_set, i, res.canonical_set.as_deref())?;
                releases.set_value(i, named_str_map_to_owned(&res.releases)?)?;
                hgvs_g.set_elt(i, &res.hgvs_g)?;
                transcript.set_elt(i, &res.transcript)?;
                catalog.set_elt(i, &res.catalog)?;
                gene.set_elt(i, &res.gene)?;
                strand.set_elt(i, &res.strand.to_string())?;
                canonical.set_elt(i, res.canonical)?;
                set_opt_str(&mut label, i, res.label.as_deref())?;
                set_opt_str(&mut mane_ensembl, i, res.mane_ensembl.as_deref())?;
                set_opt_str(&mut chosen_version, i, res.chosen_version.as_deref())?;
                hgvs_c.set_elt(i, &res.hgvs_c)?;
                location.set(i, res.location.as_ref())?;
                set_opt_str(&mut address, i, res.address.as_deref())?;
                set_opt_number(&mut from_splice_site, i, res.from_splice_site.map(exact_double).transpose()?)?;
                set_opt_str(&mut gene_today, i, res.gene_today.as_deref())?;
                errors.set(i, None)?;
            }
            RowOutcome::Refused { input: raw, error, .. } => {
                set_opt_str(&mut input, i, raw.as_deref())?;
                assembly.set_na(i)?;
                canonical_set.set_na(i)?;
                hgvs_g.set_na(i)?;
                transcript.set_na(i)?;
                catalog.set_na(i)?;
                gene.set_na(i)?;
                strand.set_na(i)?;
                canonical.set_na(i)?;
                label.set_na(i)?;
                mane_ensembl.set_na(i)?;
                chosen_version.set_na(i)?;
                hgvs_c.set_na(i)?;
                location.set(i, None)?;
                address.set_na(i)?;
                from_splice_site.set_na(i)?;
                gene_today.set_na(i)?;
                errors.set(i, Some(&error))?;
            }
        }
    }

    let mut df = OwnedListSexp::new(25, true)?;
    df.set_name_and_value(0, "input", input)?;
    df.set_name_and_value(1, "assembly", assembly)?;
    df.set_name_and_value(2, "canonical_set", canonical_set)?;
    df.set_name_and_value(3, "releases", releases)?;
    df.set_name_and_value(4, "hgvs_g", hgvs_g)?;
    df.set_name_and_value(5, "transcript", transcript)?;
    df.set_name_and_value(6, "catalog", catalog)?;
    df.set_name_and_value(7, "gene", gene)?;
    df.set_name_and_value(8, "strand", strand)?;
    df.set_name_and_value(9, "canonical", canonical)?;
    df.set_name_and_value(10, "label", label)?;
    df.set_name_and_value(11, "mane_ensembl", mane_ensembl)?;
    df.set_name_and_value(12, "chosen_version", chosen_version)?;
    df.set_name_and_value(13, "hgvs_c", hgvs_c)?;
    location.insert(&mut df, 14)?;
    errors.insert(&mut df, 17, 20, "")?;
    df.set_name_and_value(22, "address", address)?;
    df.set_name_and_value(23, "from_splice_site", from_splice_site)?;
    df.set_name_and_value(24, "gene_today", gene_today)?;
    make_data_frame(df, n)
}

fn c_to_g_rows_to_df(rows: Vec<RowOutcome<CToGResult>>) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut input = OwnedStringSexp::new(n)?;
    let mut assembly = OwnedStringSexp::new(n)?;
    let mut releases = OwnedListSexp::new(n, false)?;
    let mut hgvs_g = OwnedStringSexp::new(n)?;
    let mut allele_key = OwnedListSexp::new(n, false)?;
    let mut address = OwnedStringSexp::new(n)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.into_iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                assembly.set_elt(i, &res.assembly)?;
                releases.set_value(i, named_str_map_to_owned(&res.releases)?)?;
                hgvs_g.set_elt(i, &res.hgvs_g)?;
                allele_key.set_value(i, allele_key_to_owned(&res.allele_key)?)?;
                set_opt_str(&mut address, i, res.address.as_deref())?;
                errors.set(i, None)?;
            }
            RowOutcome::Refused { input: raw, error, .. } => {
                set_opt_str(&mut input, i, raw.as_deref())?;
                assembly.set_na(i)?;
                hgvs_g.set_na(i)?;
                address.set_na(i)?;
                errors.set(i, Some(&error))?;
            }
        }
    }

    let mut df = OwnedListSexp::new(11, true)?;
    df.set_name_and_value(0, "input", input)?;
    df.set_name_and_value(1, "assembly", assembly)?;
    df.set_name_and_value(2, "releases", releases)?;
    df.set_name_and_value(3, "hgvs_g", hgvs_g)?;
    df.set_name_and_value(4, "allele_key", allele_key)?;
    errors.insert(&mut df, 5, 8, "")?;
    df.set_name_and_value(10, "address", address)?;
    make_data_frame(df, n)
}

fn c_to_p_rows_to_df(rows: Vec<RowOutcome<ProteinProjectionResult>>) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut input = OwnedStringSexp::new(n)?;
    let mut assembly = OwnedStringSexp::new(n)?;
    let mut releases = OwnedListSexp::new(n, false)?;
    let mut transcript = OwnedStringSexp::new(n)?;
    let mut prediction = OwnedStringSexp::new(n)?;
    let mut hgvs_p = OwnedStringSexp::new(n)?;
    let mut consequence = OwnedStringSexp::new(n)?;
    let mut so_terms = OwnedListSexp::new(n, false)?;
    let mut codon = OwnedIntegerSexp::new(n)?;
    let mut location = LocationColumns::new(n)?;
    let mut errors = ErrorColumns::new(n)?;

    for (i, row) in rows.into_iter().enumerate() {
        match row {
            RowOutcome::Ok(res) => {
                input.set_elt(i, &res.input)?;
                assembly.set_elt(i, &res.assembly)?;
                releases.set_value(i, named_str_map_to_owned(&res.releases)?)?;
                transcript.set_elt(i, &res.transcript)?;
                prediction.set_elt(i, &res.protein.prediction.to_string())?;
                set_opt_str(&mut hgvs_p, i, res.protein.hgvs_p.as_deref())?;
                consequence.set_elt(i, &res.consequence)?;
                so_terms.set_value(i, str_vec_to_owned(&res.so_terms)?)?;
                set_opt_u32(&mut codon, i, res.codon)?;
                location.set(i, res.location.as_ref())?;
                errors.set(i, None)?;
            }
            RowOutcome::Refused { input: raw, error, .. } => {
                set_opt_str(&mut input, i, raw.as_deref())?;
                assembly.set_na(i)?;
                transcript.set_na(i)?;
                prediction.set_na(i)?;
                hgvs_p.set_na(i)?;
                consequence.set_na(i)?;
                codon.set_na(i)?;
                location.set(i, None)?;
                errors.set(i, Some(&error))?;
            }
        }
    }

    let mut df = OwnedListSexp::new(17, true)?;
    df.set_name_and_value(0, "input", input)?;
    df.set_name_and_value(1, "assembly", assembly)?;
    df.set_name_and_value(2, "releases", releases)?;
    df.set_name_and_value(3, "transcript", transcript)?;
    df.set_name_and_value(4, "protein_prediction", prediction)?;
    df.set_name_and_value(5, "hgvs_p", hgvs_p)?;
    df.set_name_and_value(6, "consequence", consequence)?;
    df.set_name_and_value(7, "so_terms", so_terms)?;
    df.set_name_and_value(8, "codon", codon)?;
    location.insert(&mut df, 9)?;
    errors.insert(&mut df, 12, 15, "")?;
    make_data_frame(df, n)
}

fn summary_lines_to_df(rows: &[SummaryLine]) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut about = OwnedStringSexp::new(n)?;
    let mut finding = OwnedStringSexp::new(n)?;
    let mut warnings = OwnedListSexp::new(n, false)?;
    let mut more = OwnedStringSexp::new(n)?;
    let mut source = OwnedStringSexp::new(n)?;
    let mut status = OwnedStringSexp::new(n)?;
    let mut open = OwnedListSexp::new(n, false)?;
    let mut other_genes = OwnedListSexp::new(n, false)?;
    let mut other_build = OwnedStringSexp::new(n)?;
    for (i, res) in rows.iter().enumerate() {
        about.set_elt(i, &res.about)?;
        finding.set_elt(i, &res.finding)?;
        if let Some(items) = &res.warnings {
            warnings.set_value(i, str_vec_to_owned(items)?)?;
        }
        set_opt_str(&mut more, i, res.rest.as_deref())?;
        set_opt_str(&mut source, i, res.source.as_deref())?;
        set_opt_str(&mut status, i, res.status.as_deref())?;
        if let Some(items) = &res.open {
            open.set_value(i, open_with_to_owned(items)?)?;
        }
        if let Some(items) = &res.other_genes {
            other_genes.set_value(i, str_vec_to_owned(items)?)?;
        }
        set_opt_str(&mut other_build, i, res.other_build.as_deref())?;
    }

    let mut df = OwnedListSexp::new(9, true)?;
    df.set_name_and_value(0, "about", about)?;
    df.set_name_and_value(1, "finding", finding)?;
    df.set_name_and_value(2, "warnings", warnings)?;
    df.set_name_and_value(3, "rest", more)?;
    df.set_name_and_value(4, "source", source)?;
    df.set_name_and_value(5, "status", status)?;
    df.set_name_and_value(6, "open", open)?;
    df.set_name_and_value(7, "other_genes", other_genes)?;
    df.set_name_and_value(8, "other_build", other_build)?;
    make_data_frame(df, n)
}

fn not_held_to_df(rows: &[NotHeld]) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut about = OwnedStringSexp::new(n)?;
    let mut finding = OwnedStringSexp::new(n)?;
    for (i, res) in rows.iter().enumerate() {
        about.set_elt(i, &res.about)?;
        finding.set_elt(i, &res.finding)?;
    }

    let mut df = OwnedListSexp::new(2, true)?;
    df.set_name_and_value(0, "about", about)?;
    df.set_name_and_value(1, "finding", finding)?;
    make_data_frame(df, n)
}

fn combinations_to_df(rows: &[ClinVarCombination]) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut variant_id = OwnedRealSexp::new(n)?;
    let mut with = OwnedListSexp::new(n, false)?;
    for (i, res) in rows.iter().enumerate() {
        variant_id.set_elt(i, exact_double(res.variant_id.get())?)?;
        with.set_value(i, partners_to_df(&res.with)?)?;
    }

    let mut df = OwnedListSexp::new(2, true)?;
    df.set_name_and_value(0, "variant_id", variant_id)?;
    df.set_name_and_value(1, "with", with)?;
    make_data_frame(df, n)
}

fn partners_to_df(rows: &[ClinVarPartner]) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut variant_id = OwnedRealSexp::new(n)?;
    let mut name = OwnedStringSexp::new(n)?;
    let mut variant = OwnedStringSexp::new(n)?;
    let mut address = OwnedStringSexp::new(n)?;
    for (i, res) in rows.iter().enumerate() {
        variant_id.set_elt(i, exact_double(res.variant_id.get())?)?;
        name.set_elt(i, &res.name)?;
        set_opt_str(&mut variant, i, res.variant.as_deref())?;
        set_opt_str(&mut address, i, res.address.as_deref())?;
    }

    let mut df = OwnedListSexp::new(4, true)?;
    df.set_name_and_value(0, "variant_id", variant_id)?;
    df.set_name_and_value(1, "name", name)?;
    df.set_name_and_value(2, "variant", variant)?;
    df.set_name_and_value(3, "address", address)?;
    make_data_frame(df, n)
}

fn listed_by_name_to_df(rows: &[ListedByName]) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut variant_id = OwnedRealSexp::new(n)?;
    let mut name = OwnedStringSexp::new(n)?;
    let mut change = OwnedStringSexp::new(n)?;
    let mut place = OwnedStringSexp::new(n)?;
    let mut bases = OwnedRealSexp::new(n)?;
    for (i, res) in rows.iter().enumerate() {
        variant_id.set_elt(i, exact_double(res.variant_id.get())?)?;
        name.set_elt(i, &res.name)?;
        set_opt_str(&mut change, i, res.change.as_deref())?;
        set_opt_str(&mut place, i, res.place.as_deref())?;
        set_opt_number(&mut bases, i, res.bases.map(exact_double).transpose()?)?;
    }

    let mut df = OwnedListSexp::new(5, true)?;
    df.set_name_and_value(0, "variant_id", variant_id)?;
    df.set_name_and_value(1, "name", name)?;
    df.set_name_and_value(2, "change", change)?;
    df.set_name_and_value(3, "place", place)?;
    df.set_name_and_value(4, "bases", bases)?;
    make_data_frame(df, n)
}

fn conditions_to_df(rows: &[ClinVarCondition]) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut accession = OwnedStringSexp::new(n)?;
    let mut kinds = OwnedListSexp::new(n, false)?;
    let mut names = OwnedListSexp::new(n, false)?;
    for (i, res) in rows.iter().enumerate() {
        accession.set_elt(i, &res.accession)?;
        kinds.set_value(i, str_vec_to_owned(&res.kinds)?)?;
        names.set_value(i, str_vec_to_owned(&res.names)?)?;
    }

    let mut df = OwnedListSexp::new(3, true)?;
    df.set_name_and_value(0, "accession", accession)?;
    df.set_name_and_value(1, "kinds", kinds)?;
    df.set_name_and_value(2, "names", names)?;
    make_data_frame(df, n)
}

fn submissions_to_df(rows: &[ClinVarSubmission]) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut submitter = OwnedStringSexp::new(n)?;
    let mut classifications = OwnedListSexp::new(n, false)?;
    let mut origins = OwnedListSexp::new(n, false)?;
    let mut conditions = OwnedListSexp::new(n, false)?;
    for (i, res) in rows.iter().enumerate() {
        set_opt_str(&mut submitter, i, res.submitter.as_deref())?;
        classifications.set_value(i, classifications_to_df(&res.classifications)?)?;
        origins.set_value(i, str_vec_to_owned(&res.origins)?)?;
        if let Some(items) = &res.conditions {
            conditions.set_value(i, str_vec_to_owned(items)?)?;
        }
    }

    let mut df = OwnedListSexp::new(4, true)?;
    df.set_name_and_value(0, "submitter", submitter)?;
    df.set_name_and_value(1, "classifications", classifications)?;
    df.set_name_and_value(2, "origins", origins)?;
    df.set_name_and_value(3, "conditions", conditions)?;
    make_data_frame(df, n)
}

fn classifications_to_df(rows: &[ClinVarClassification]) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut kind = OwnedStringSexp::new(n)?;
    let mut text = OwnedStringSexp::new(n)?;
    let mut review_status = OwnedStringSexp::new(n)?;
    let mut assertion_type = OwnedStringSexp::new(n)?;
    let mut clinical_significance = OwnedStringSexp::new(n)?;
    let mut statements = OwnedListSexp::new(n, false)?;
    let mut about = OwnedStringSexp::new(n)?;
    for (i, res) in rows.iter().enumerate() {
        kind.set_elt(i, &res.kind)?;
        set_opt_str(&mut text, i, res.text.as_deref())?;
        set_opt_str(&mut review_status, i, res.review_status.as_deref())?;
        set_opt_str(&mut assertion_type, i, res.assertion_type.as_deref())?;
        set_opt_str(&mut clinical_significance, i, res.clinical_significance.as_deref())?;
        if let Some(items) = &res.statements {
            statements.set_value(i, statements_to_df(items)?)?;
        }
        set_opt_str(&mut about, i, res.about().as_deref())?;
    }

    let mut df = OwnedListSexp::new(7, true)?;
    df.set_name_and_value(0, "kind", kind)?;
    df.set_name_and_value(1, "text", text)?;
    df.set_name_and_value(2, "review_status", review_status)?;
    df.set_name_and_value(3, "assertion_type", assertion_type)?;
    df.set_name_and_value(4, "clinical_significance", clinical_significance)?;
    df.set_name_and_value(5, "statements", statements)?;
    df.set_name_and_value(6, "about", about)?;
    make_data_frame(df, n)
}

fn statements_to_df(rows: &[ClinVarStatement]) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut text = OwnedStringSexp::new(n)?;
    let mut assertion_type = OwnedStringSexp::new(n)?;
    let mut clinical_significance = OwnedStringSexp::new(n)?;
    let mut submissions = OwnedRealSexp::new(n)?;
    for (i, res) in rows.iter().enumerate() {
        set_opt_str(&mut text, i, res.text.as_deref())?;
        set_opt_str(&mut assertion_type, i, res.assertion_type.as_deref())?;
        set_opt_str(&mut clinical_significance, i, res.clinical_significance.as_deref())?;
        submissions.set_elt(i, exact_double(res.submissions)?)?;
    }

    let mut df = OwnedListSexp::new(4, true)?;
    df.set_name_and_value(0, "text", text)?;
    df.set_name_and_value(1, "assertion_type", assertion_type)?;
    df.set_name_and_value(2, "clinical_significance", clinical_significance)?;
    df.set_name_and_value(3, "submissions", submissions)?;
    make_data_frame(df, n)
}

fn gnomad_groups_to_df(rows: &[GnomadGroup]) -> Result<OwnedListSexp> {
    let n = rows.len();
    let mut group = OwnedStringSexp::new(n)?;
    let mut allele_count = OwnedRealSexp::new(n)?;
    let mut allele_number = OwnedRealSexp::new(n)?;
    let mut frequency = OwnedRealSexp::new(n)?;
    let mut homozygotes = OwnedRealSexp::new(n)?;
    let mut hemizygotes = OwnedRealSexp::new(n)?;
    for (i, res) in rows.iter().enumerate() {
        group.set_elt(i, &res.group)?;
        allele_count.set_elt(i, exact_double(res.allele_count)?)?;
        allele_number.set_elt(i, exact_double(res.allele_number)?)?;
        set_opt_number(&mut frequency, i, res.frequency)?;
        set_opt_number(&mut homozygotes, i, res.homozygotes.map(exact_double).transpose()?)?;
        set_opt_number(&mut hemizygotes, i, res.hemizygotes.map(exact_double).transpose()?)?;
    }

    let mut df = OwnedListSexp::new(6, true)?;
    df.set_name_and_value(0, "group", group)?;
    df.set_name_and_value(1, "allele_count", allele_count)?;
    df.set_name_and_value(2, "allele_number", allele_number)?;
    df.set_name_and_value(3, "frequency", frequency)?;
    df.set_name_and_value(4, "homozygotes", homozygotes)?;
    df.set_name_and_value(5, "hemizygotes", hemizygotes)?;
    make_data_frame(df, n)
}
