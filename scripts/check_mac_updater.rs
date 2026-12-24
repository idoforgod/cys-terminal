#[path = "../src/mac_update_archive.rs"]
mod archive;
fn main() {
    match archive::validate(std::io::stdin().lock()) {
        Ok(n) => println!("PASS: {n} entries under cys.app"),
        Err(e) => {
            eprintln!("REFUSE: {e}");
            std::process::exit(1);
        }
    }
}
