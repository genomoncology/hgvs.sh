# R packs only what is in this folder, and the Rust code is elsewhere in the repository. This puts it in.
# R-universe runs it before `R CMD build`: https://docs.r-universe.dev/publish/troubleshoot-build.html
status <- system2(if (.Platform$OS.type == "windows") "python" else "python3", c("scripts/build_tarball.py", "--in-place"))
if (status != 0) stop("The Rust code isn't in the package. This needs Python 3.11, Rust and a network.")
