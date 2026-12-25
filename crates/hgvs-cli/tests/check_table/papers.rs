//! Rows from the supplements of four open papers, with made-up people beside them. What is right
//! comes from the papers' own places on the genome and from ClinVar's pages, not from the command.
//!
//! Sources and licenses:
//! - PMC12789714 (Schwantes-An and others, `10.1111/liv.70486`, CC BY 4.0, <https://creativecommons.org/licenses/by/4.0/>)
//! - PMC12968325 (Drackley and others, `10.1155/humu/8001520`, CC BY 4.0, <https://creativecommons.org/licenses/by/4.0/>)
//! - PMC12920522 (Zhao and others, `10.3389/fmed.2026.1741795`, CC BY)
//! - PMC12995187 (Moushib and others, `10.3389/fgene.2026.1713299`, CC BY)

use super::answered;

/// Source: PMC12789714 (Schwantes-An and others, `10.1111/liv.70486`, CC BY 4.0); person names
/// are made up.
#[test]
fn a_clinvar_style_name_with_a_place_on_the_genome() {
    let typed = "Person\tGene\tSPDI\tVariant\tClinVar ID\t*Classification\nAda\tAPOB\tNC_000002.12:21009303:G:A\tNM_000384.3(APOB):c.7564C>T (p.Arg2522Ter)\t17895\tPathogenic\nBob\tAPOB\tNC_000002.12:21007748:GAAAAGAAAAGA:GAAAAGA\tNM_000384.3(APOB):c.9115_9119del (p.Phe3039fs)\t544076\tLikely pathogenic\nCyd\tLDLR\tNC_000019.10:11105217:A:C\tNM_000527.5(LDLR):c.314-2A>C\t251142\tPathogenic\nDan\tLDLR\tNC_000019.10:11105587:G:T\tNM_000527.5(LDLR):c.682G>T (p.Glu228Ter)\t226333\tPathogenic\n";
    let found = answered(&[], typed);
    for row in &found {
        assert_eq!(row["hgvs_status"], "ok", "{row:?}");
        assert_eq!(row["clinvar_id"], row["ClinVar ID"]);
        assert_eq!(row["clinvar_differs"], "no");
    }
    // An SPDI counts from 0.
    assert_eq!(found[0]["hgvs_g"], "NC_000002.12:g.21009304G>A");
    assert_eq!(found[2]["hgvs_g"], "NC_000019.10:g.11105218A>C");
    assert_eq!(found[3]["hgvs_g"], "NC_000019.10:g.11105588G>T");
}

/// Source: PMC12968325 (Drackley and others, `10.1155/humu/8001520`, CC BY 4.0).
/// For the last two the paper gives the numbers of other changes with the same protein change:
/// 2198549 is c.379A>T, and 1014797 is c.906C>A.
#[test]
fn the_dna_change_decides_and_not_the_number_beside_it() {
    let typed = "HGVS\tAmino Acid Change\tDatabase ID\nNM_003924.4:c.11T>G\tNP_003915.2:p.Met4Arg\t467718\nNM_003924.4:c.380C>G\tNP_003915.2:p.Thr127Ser\t2198549\nNM_003924.4:c.906C>G\tNP_003915.2:p.Asn302Lys\t1014797\n";
    let ids: Vec<_> = answered(&[], typed)
        .iter()
        .map(|row| row["clinvar_id"].clone())
        .collect();
    assert_eq!(ids, ["467718", "1735128", "1405075"]);
}

/// Source: PMC12920522 (Zhao and others, `10.3389/fmed.2026.1741795`, CC BY).
/// The leading numbers (`3`, `426`, `583`) are variant row indices in the supplement table.
#[test]
fn a_table_that_names_its_gene_in_the_title_only() {
    let typed = "\tMutation type\tNucleotide\tAmino acid change\n3\tMissense\tc.50C>T\tp.Ala17Val\n426\tInsertion\tc.1068insT\tp.Asn357Term\n583\tGross deletion\tdel Ex58-60\t\n";
    let found = answered(&["--on", "PKHD1"], typed);
    let status: Vec<_> = found
        .iter()
        .map(|row| row["hgvs_status"].as_str())
        .collect();
    assert_eq!(status, ["ok", "not_read", "not_read"]);
}

/// Source: PMC12995187 (Moushib and others, `10.3389/fgene.2026.1713299`, CC BY).
/// By its place on the genome, the first row's variant is c.1841G>T on this transcript. IGSF3
/// repeats itself, so c.1901G>T gives p.Arg634Leu there too, 60 bases away.
#[test]
fn names_that_fit_twice_are_never_called_ok() {
    let typed = "geneSymbol\tHGVSc\tHGVSp\nIGSF3\tENST00000318837.6:c.1901G>T\tENSP00000321184.6:p.Arg634Leu\nCLPB\tNM_030813.4:c.1882C>T\tp.Arg628Cys\n";
    let found = answered(&[], typed);
    assert_eq!(found[0]["hgvs_status"], "check");
    assert_eq!(found[1]["hgvs_status"], "not_read");
}
