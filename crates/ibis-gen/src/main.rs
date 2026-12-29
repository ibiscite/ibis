//! `ibis-gen FOLDER`: an app's build runs it, so it needs no test program.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let folder = std::env::args_os().nth(1).ok_or("usage: ibis-gen FOLDER")?;
    ibis_gen::write_native_inputs(folder.as_ref())
}
