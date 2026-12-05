//! Build script for `folio-core`.
//!
//! On older Linux distros with glibc < 2.38 (e.g. Debian 12 / Ubuntu 22.04), prebuilt ONNX Runtime
//! static archives compiled on Ubuntu 24.04 reference C23 `strtol` aliases (`__isoc23_strtol`, etc.).
//! When building on Linux GNU with glibc < 2.38, we emit a tiny compatibility archive forwarding
//! those C23 aliases to standard POSIX `strtol`/`strtoll`/`strtoull`/`strtoul`/`sscanf`.
//! On macOS, Windows, and Linux with glibc >= 2.38 this script is a complete no-op.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    linux_glibc_compat();
}

#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn linux_glibc_compat() {
    use std::env;
    use std::fs;
    use std::path::PathBuf;
    use std::process::Command;

    let ldd_out = match Command::new("ldd").arg("--version").output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
        Err(_) => return,
    };
    let first_line = ldd_out.lines().next().unwrap_or("");
    let ver_str = first_line.split_whitespace().last().unwrap_or("");
    let mut parts = ver_str.split('.');
    let major: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(2);
    let minor: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(38);

    // Only needed when host glibc < 2.38
    if (major, minor) >= (2, 38) {
        return;
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR not set"));
    let src = out_dir.join("glibc238_compat.c");
    let obj = out_dir.join("glibc238_compat.o");
    let lib = out_dir.join("libglibc238_compat.a");

    let c_code = r#"
#include <stdlib.h>
#include <stdio.h>
#include <stdarg.h>

long __isoc23_strtol(const char *nptr, char **endptr, int base) {
    return strtol(nptr, endptr, base);
}
unsigned long __isoc23_strtoul(const char *nptr, char **endptr, int base) {
    return strtoul(nptr, endptr, base);
}
long long __isoc23_strtoll(const char *nptr, char **endptr, int base) {
    return strtoll(nptr, endptr, base);
}
unsigned long long __isoc23_strtoull(const char *nptr, char **endptr, int base) {
    return strtoull(nptr, endptr, base);
}
int __isoc23_sscanf(const char *str, const char *format, ...) {
    va_list args;
    va_start(args, format);
    int r = vsscanf(str, format, args);
    va_end(args);
    return r;
}
"#;
    fs::write(&src, c_code).expect("Failed to write glibc238_compat.c");

    let cc = env::var("CC").unwrap_or_else(|_| "cc".to_string());
    let status = Command::new(&cc)
        .args(["-O2", "-fPIC", "-c"])
        .arg(&src)
        .arg("-o")
        .arg(&obj)
        .status()
        .expect("Failed to invoke C compiler for glibc compat shim");
    assert!(status.success(), "C compiler failed on glibc238_compat.c");

    let ar = env::var("AR").unwrap_or_else(|_| "ar".to_string());
    let ar_status = Command::new(&ar)
        .args(["crs"])
        .arg(&lib)
        .arg(&obj)
        .status()
        .expect("Failed to invoke ar for glibc compat shim");
    assert!(ar_status.success(), "ar failed creating libglibc238_compat.a");

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=glibc238_compat");
}
