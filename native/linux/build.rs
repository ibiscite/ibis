use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo::rerun-if-changed=deb/nightly-id");
    let id = if env::var_os("CARGO_FEATURE_NIGHTLY").is_some() {
        include_str!("deb/nightly-id").trim_end()
    } else {
        "org.ibiscite.Ibis.Development"
    };
    println!("cargo::rustc-env=IBIS_GTK_APPLICATION_ID={id}");

    let app_icon = "../../brand/exports/png/ibis-app-icon-512.png";
    let symbolic = "ibis-mark-symbolic.svg";
    let quote = "ibis-quote-symbolic.svg";
    let filter = "ibis-filter-symbolic.svg";
    println!("cargo::rerun-if-changed={app_icon}");
    println!("cargo::rerun-if-changed={symbolic}");
    println!("cargo::rerun-if-changed={quote}");
    println!("cargo::rerun-if-changed={filter}");

    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let manifest = out.join("icons.gresource.xml");
    fs::write(
        &manifest,
        format!(
            r#"<gresources>
  <gresource prefix="/org/ibiscite/Ibis/icons">
    <file alias="512x512/apps/{id}.png">{app_icon}</file>
    <file alias="scalable/status/{id}-symbolic.svg">{symbolic}</file>
    <file alias="scalable/status/ibis-quote-symbolic.svg">{quote}</file>
    <file alias="scalable/actions/ibis-filter-symbolic.svg">{filter}</file>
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
