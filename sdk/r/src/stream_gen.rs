// Generated from schemas/*.json. Do not edit.
fn stream_frame(rows: Vec<hgvs_sh::VcfRow>) -> file_worker::Result<Answer> {
    use hgvs_sh::vcf::{FrameColumn, Values};
    let mut col_alts = Vec::with_capacity(rows.len());
    let mut col_chrom = Vec::with_capacity(rows.len());
    let mut col_id = Vec::with_capacity(rows.len());
    let mut col_matched = Vec::with_capacity(rows.len());
    let mut col_pos = Vec::with_capacity(rows.len());
    let mut col_ref_allele = Vec::with_capacity(rows.len());
    let mut col_row = Vec::with_capacity(rows.len());
    for hgvs_sh::VcfRow { alts, chrom, id, matched, pos, ref_allele, row } in rows {
        col_alts.push(encode(alts)?);
        col_chrom.push(Some(chrom));
        col_id.push(Some(id));
        col_matched.push(encode(matched)?);
        col_pos.push(Some(pos));
        col_ref_allele.push(Some(ref_allele));
        col_row.push(Some(row as u64));
    }
    Ok(Answer::Frame(vec![
        FrameColumn { name: "chrom".into(), values: Values::Text(col_chrom), states: vec![] },
        FrameColumn { name: "id".into(), values: Values::Text(col_id), states: vec![] },
        FrameColumn { name: "pos".into(), values: Values::Integer(col_pos), states: vec![] },
        FrameColumn { name: "ref".into(), values: Values::Text(col_ref_allele), states: vec![] },
        FrameColumn { name: "row".into(), values: Values::Integer(col_row), states: vec![] },
    ], vec![
        ("alts", col_alts),
        ("matched", col_matched),
    ]))
}
