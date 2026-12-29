use std::{env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    println!("cargo::rustc-check-cfg=cfg(rustel_max)");
    println!("cargo::rerun-if-env-changed=RUSTEL_LICENSES");
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo output")).join("LICENSE.txt");
    if let Some(path) = env::var_os("RUSTEL_LICENSES") {
        let path = PathBuf::from(path);
        println!("cargo::rerun-if-changed={}", path.display());
        fs::copy(path, output)?;
        return Ok(());
    }
    fs::write(
        output,
        concat!(
            include_str!("LICENSE"),
            "\n--- rustel-engine / NOTICE.md ---\n",
            include_str!(".rustel/NOTICE.md"),
            "\n--- nice-plug / LICENSE ---\n",
            include_str!("licenses/nice-plug.txt")
        ),
    )
}
