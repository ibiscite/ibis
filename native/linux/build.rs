use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo::rerun-if-changed=deb/nightly-id");
    let id = if env::var_os("CARGO_FEATURE_NIGHTLY").is_some() {
        include_str!("deb/nightly-id").trim_end()
    } else {
        "org.ibiscite.Ibis.Development"
    };
    println!("cargo::rustc-env=IBIS_GTK_APPLICATION_ID={id}");

    // The app icon is the same plated bird as the Mac's; the tray keeps the bare bird.
    let icon = "../../brand/exports/png/ibis-app-icon-512.png";
    let mark = "../../brand/exports/png/ibis-mark-512.png";
    let symbolic = "ibis-mark-symbolic.svg";
    println!("cargo::rerun-if-changed={icon}");
    println!("cargo::rerun-if-changed={mark}");
    println!("cargo::rerun-if-changed={symbolic}");

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let manifest = out.join("icons.gresource.xml");
    fs::write(
        &manifest,
        format!(
            r#"<gresources>
  <gresource prefix="/org/ibiscite/Ibis/icons">
    <file alias="512x512/apps/{id}.png">{icon}</file>
    <file alias="mark/ibis-mark-512.png">{mark}</file>
    <file alias="scalable/status/{id}-symbolic.svg">{symbolic}</file>
  </gresource>
</gresources>"#
        ),
    )
    .expect("write GTK icon resource manifest");
    let status = Command::new("glib-compile-resources")
        .arg(&manifest)
        .arg("--target")
        .arg(out.join("icons.gresource"))
        .status()
        .expect("run glib-compile-resources");
    assert!(status.success(), "compile GTK icon resource");
}
