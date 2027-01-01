//! Start and end markers of the coverage sections. The linker sorts sections by the suffix after `$`.
//! Normally provided by a sanitizer runtime, which we don't use. Equivalent to LLVM's
//! `sanitizer_coverage_win_sections.cpp`. Written in assembly, because the instrumentation would emit the
//! same symbols for every Rust module, including this one.

std::arch::global_asm!(
    ".section .SCOV$CA,\"dw\"",
    ".globl __start___sancov_cntrs",
    ".balign 8",
    "__start___sancov_cntrs: .quad 0",
    ".section .SCOV$CZ,\"dw\"",
    ".globl __stop___sancov_cntrs",
    ".balign 1", // counters are single bytes, padding would be counted
    "__stop___sancov_cntrs: .quad 0",
    ".section .SCOVP$A,\"dr\"",
    ".globl __start___sancov_pcs",
    ".balign 8",
    "__start___sancov_pcs: .quad 0",
    ".section .SCOVP$Z,\"dr\"",
    ".globl __stop___sancov_pcs",
    ".balign 8",
    "__stop___sancov_pcs: .quad 0",
    ".text",
);
