#include <stdint.h>
#include <Rinternals.h>
#include <R_ext/Rdynload.h>
#include <R_ext/Utils.h>

#include "api.h"

static const uintptr_t TAGGED_POINTER_MASK = (uintptr_t)1;

static SEXP handle_result(SEXP res_) {
    uintptr_t res = (uintptr_t)res_;

    if ((res & TAGGED_POINTER_MASK) == 1) {
        SEXP res_aligned = (SEXP)(res & ~TAGGED_POINTER_MASK);
        if (TYPEOF(res_aligned) == CHARSXP) {
            Rf_errorcall(R_NilValue, "%s", CHAR(res_aligned));
        } else {
            R_ContinueUnwind(res_aligned);
        }
    }

    return (SEXP)res;
}

static SEXP hgvssh_is_null_extptr(SEXP x) {
    int is_null = (TYPEOF(x) != EXTPTRSXP) || (R_ExternalPtrAddr(x) == NULL);
    return Rf_ScalarLogical(is_null);
}

/* Called only from R with zero Rust stack frames alive, so any longjmp is safe. */
static SEXP hgvssh_check_interrupt(void) {
    R_CheckUserInterrupt();
    return R_NilValue;
}

static SEXP savvy_hgvs_native_client_new__impl(SEXP c_arg__opts) {
    return handle_result(savvy_hgvs_native_client_new__ffi(c_arg__opts));
}

static SEXP savvy_hgvs_native_client_close__impl(SEXP c_arg__client) {
    return handle_result(savvy_hgvs_native_client_close__ffi(c_arg__client));
}

static SEXP savvy_hgvs_native_info__impl(SEXP c_arg__client) {
    return handle_result(savvy_hgvs_native_info__ffi(c_arg__client));
}

static SEXP savvy_hgvs_native_parse__impl(SEXP c_arg__client, SEXP c_arg__variants) {
    return handle_result(savvy_hgvs_native_parse__ffi(c_arg__client, c_arg__variants));
}

static SEXP savvy_hgvs_native_validate__impl(
    SEXP c_arg__client,
    SEXP c_arg__variants,
    SEXP c_arg__opts
) {
    return handle_result(
        savvy_hgvs_native_validate__ffi(c_arg__client, c_arg__variants, c_arg__opts)
    );
}

static SEXP savvy_hgvs_native_normalize__impl(
    SEXP c_arg__client,
    SEXP c_arg__variants,
    SEXP c_arg__opts
) {
    return handle_result(
        savvy_hgvs_native_normalize__ffi(c_arg__client, c_arg__variants, c_arg__opts)
    );
}

static SEXP savvy_hgvs_native_search__impl(
    SEXP c_arg__client,
    SEXP c_arg__variants,
    SEXP c_arg__opts
) {
    return handle_result(
        savvy_hgvs_native_search__ffi(c_arg__client, c_arg__variants, c_arg__opts)
    );
}

static SEXP savvy_hgvs_native_gene__impl(
    SEXP c_arg__client,
    SEXP c_arg__gene,
    SEXP c_arg__opts
) {
    return handle_result(
        savvy_hgvs_native_gene__ffi(c_arg__client, c_arg__gene, c_arg__opts)
    );
}

static SEXP savvy_hgvs_native_gene_variants__impl(
    SEXP c_arg__client,
    SEXP c_arg__gene,
    SEXP c_arg__opts
) {
    return handle_result(
        savvy_hgvs_native_gene_variants__ffi(c_arg__client, c_arg__gene, c_arg__opts)
    );
}

static SEXP savvy_hgvs_native_transcripts__impl(
    SEXP c_arg__client,
    SEXP c_arg__variants,
    SEXP c_arg__opts
) {
    return handle_result(
        savvy_hgvs_native_transcripts__ffi(c_arg__client, c_arg__variants, c_arg__opts)
    );
}

static SEXP savvy_hgvs_native_g_to_c__impl(
    SEXP c_arg__client,
    SEXP c_arg__variants,
    SEXP c_arg__opts
) {
    return handle_result(
        savvy_hgvs_native_g_to_c__ffi(c_arg__client, c_arg__variants, c_arg__opts)
    );
}

static SEXP savvy_hgvs_native_c_to_g__impl(
    SEXP c_arg__client,
    SEXP c_arg__variants,
    SEXP c_arg__opts
) {
    return handle_result(
        savvy_hgvs_native_c_to_g__ffi(c_arg__client, c_arg__variants, c_arg__opts)
    );
}

static SEXP savvy_hgvs_native_c_to_p__impl(
    SEXP c_arg__client,
    SEXP c_arg__variants,
    SEXP c_arg__opts
) {
    return handle_result(
        savvy_hgvs_native_c_to_p__ffi(c_arg__client, c_arg__variants, c_arg__opts)
    );
}

static SEXP savvy_hgvs_native_annotate__impl(
    SEXP c_arg__client,
    SEXP c_arg__variants,
    SEXP c_arg__opts
) {
    return handle_result(
        savvy_hgvs_native_annotate__ffi(c_arg__client, c_arg__variants, c_arg__opts)
    );
}

static SEXP savvy_hgvs_native_open_line__impl(SEXP c_arg__client, SEXP c_arg__opts) {
    return handle_result(savvy_hgvs_native_open_line__ffi(c_arg__client, c_arg__opts));
}

static SEXP savvy_hgvs_native_pending_poll__impl(SEXP c_arg__pending, SEXP c_arg__timeout_ms) {
    return handle_result(savvy_hgvs_native_pending_poll__ffi(c_arg__pending, c_arg__timeout_ms));
}

static SEXP savvy_hgvs_native_pending_cancel__impl(SEXP c_arg__pending) {
    return handle_result(savvy_hgvs_native_pending_cancel__ffi(c_arg__pending));
}

static SEXP hgvssh_file_open(SEXP opts, SEXP client) {
    return handle_result(savvy_hgvs_file_open__ffi(opts, client));
}

static SEXP hgvssh_file_call(SEXP file, SEXP op, SEXP opts) {
    return handle_result(savvy_hgvs_file_call__ffi(file, op, opts));
}

static const R_CallMethodDef CallEntries[] = {
    {"hgvssh_file_open", (DL_FUNC) &hgvssh_file_open, 2},
    {"hgvssh_file_call", (DL_FUNC) &hgvssh_file_call, 3},
    {"hgvssh_is_null_extptr", (DL_FUNC) &hgvssh_is_null_extptr, 1},
    {"hgvssh_check_interrupt", (DL_FUNC) &hgvssh_check_interrupt, 0},
    {"savvy_hgvs_native_client_new__impl", (DL_FUNC) &savvy_hgvs_native_client_new__impl, 1},
    {"savvy_hgvs_native_client_close__impl", (DL_FUNC) &savvy_hgvs_native_client_close__impl, 1},
    {"savvy_hgvs_native_info__impl", (DL_FUNC) &savvy_hgvs_native_info__impl, 1},
    {"savvy_hgvs_native_parse__impl", (DL_FUNC) &savvy_hgvs_native_parse__impl, 2},
    {"savvy_hgvs_native_validate__impl", (DL_FUNC) &savvy_hgvs_native_validate__impl, 3},
    {"savvy_hgvs_native_normalize__impl", (DL_FUNC) &savvy_hgvs_native_normalize__impl, 3},
    {"savvy_hgvs_native_search__impl", (DL_FUNC) &savvy_hgvs_native_search__impl, 3},
    {"savvy_hgvs_native_gene__impl", (DL_FUNC) &savvy_hgvs_native_gene__impl, 3},
    {"savvy_hgvs_native_gene_variants__impl", (DL_FUNC) &savvy_hgvs_native_gene_variants__impl, 3},
    {"savvy_hgvs_native_transcripts__impl", (DL_FUNC) &savvy_hgvs_native_transcripts__impl, 3},
    {"savvy_hgvs_native_g_to_c__impl", (DL_FUNC) &savvy_hgvs_native_g_to_c__impl, 3},
    {"savvy_hgvs_native_c_to_g__impl", (DL_FUNC) &savvy_hgvs_native_c_to_g__impl, 3},
    {"savvy_hgvs_native_c_to_p__impl", (DL_FUNC) &savvy_hgvs_native_c_to_p__impl, 3},
    {"savvy_hgvs_native_annotate__impl", (DL_FUNC) &savvy_hgvs_native_annotate__impl, 3},
    {"savvy_hgvs_native_open_line__impl", (DL_FUNC) &savvy_hgvs_native_open_line__impl, 2},
    {"savvy_hgvs_native_pending_poll__impl", (DL_FUNC) &savvy_hgvs_native_pending_poll__impl, 2},
    {"savvy_hgvs_native_pending_cancel__impl", (DL_FUNC) &savvy_hgvs_native_pending_cancel__impl, 1},
    {NULL, NULL, 0}
};

void R_init_hgvssh(DllInfo *dll) {
    R_registerRoutines(dll, NULL, CallEntries, NULL, NULL);
    R_useDynamicSymbols(dll, FALSE);
    R_forceSymbols(dll, TRUE);
}
