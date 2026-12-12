//! Print the demo run as JSON: `{ "records": [...], "views": [...] }`, with the `RunView` after every record.
//!
//! `cargo run -p longhaul-store --example dump_demo > app/src/lib/ipc/mock/demo.json`

fn main() -> Result<(), longhaul_store::Error> {
    println!("{}", longhaul_store::demo::dump_json()?);
    Ok(())
}
