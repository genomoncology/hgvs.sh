#ifndef HGVSSH_API_H
#define HGVSSH_API_H

#include <Rinternals.h>

SEXP savvy_hgvs_native_client_new__ffi(SEXP c_arg__opts);
SEXP savvy_hgvs_native_client_close__ffi(SEXP c_arg__client);
SEXP savvy_hgvs_native_info__ffi(SEXP c_arg__client);
SEXP savvy_hgvs_native_parse__ffi(SEXP c_arg__client, SEXP c_arg__variants);
SEXP savvy_hgvs_native_validate__ffi(SEXP c_arg__client, SEXP c_arg__variants, SEXP c_arg__opts);
SEXP savvy_hgvs_native_normalize__ffi(SEXP c_arg__client, SEXP c_arg__variants, SEXP c_arg__opts);
SEXP savvy_hgvs_native_search__ffi(SEXP c_arg__client, SEXP c_arg__variants, SEXP c_arg__opts);
SEXP savvy_hgvs_native_gene__ffi(SEXP c_arg__client, SEXP c_arg__gene, SEXP c_arg__opts);
SEXP savvy_hgvs_native_gene_variants__ffi(SEXP c_arg__client, SEXP c_arg__gene, SEXP c_arg__opts);
SEXP savvy_hgvs_native_transcripts__ffi(SEXP c_arg__client, SEXP c_arg__variants, SEXP c_arg__opts);
SEXP savvy_hgvs_native_g_to_c__ffi(SEXP c_arg__client, SEXP c_arg__variants, SEXP c_arg__opts);
SEXP savvy_hgvs_native_c_to_g__ffi(SEXP c_arg__client, SEXP c_arg__variants, SEXP c_arg__opts);
SEXP savvy_hgvs_native_c_to_p__ffi(SEXP c_arg__client, SEXP c_arg__variants, SEXP c_arg__opts);
SEXP savvy_hgvs_native_annotate__ffi(SEXP c_arg__client, SEXP c_arg__variants, SEXP c_arg__opts);
SEXP savvy_hgvs_native_open_line__ffi(SEXP c_arg__client, SEXP c_arg__opts);
SEXP savvy_hgvs_native_pending_poll__ffi(SEXP c_arg__pending, SEXP c_arg__timeout_ms);
SEXP savvy_hgvs_native_pending_cancel__ffi(SEXP c_arg__pending);

SEXP savvy_hgvs_file_open__ffi(SEXP opts, SEXP client);
SEXP savvy_hgvs_file_call__ffi(SEXP file, SEXP op, SEXP opts);

#endif
