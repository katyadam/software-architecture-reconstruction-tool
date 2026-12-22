use std::{path::Path, process::Command};

/// Writes an executable `/bin/sh` script at `path`.
///
/// A child process does the writing. If this process opened the file, a `fork`
/// on another test thread could inherit the write descriptor, and running the
/// script would fail with `ETXTBSY` ("Text file busy").
pub fn write_script(path: &Path, body: &str) {
    let status = Command::new("/bin/sh")
        .args(["-c", r#"printf '%s' "$2" > "$1" && chmod 755 "$1""#, "sh"])
        .arg(path)
        .arg(format!("#!/bin/sh\n{body}\n"))
        .status()
        .unwrap();
    assert!(status.success(), "cannot write {}", path.display());
}
