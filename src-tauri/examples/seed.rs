//! `cargo run --example seed -- <dir>`: writes the development dataset (see
//! `octoloco_lib::dev_seed`) into a fresh database in `<dir>`.

fn main() {
    let Some(dir) = std::env::args_os().nth(1) else {
        eprintln!("usage: seed <directory>");
        std::process::exit(2);
    };
    if let Err(e) = octoloco_lib::dev_seed::seed_dir(std::path::Path::new(&dir)) {
        eprintln!("could not seed: {e}");
        std::process::exit(1);
    }
    println!("seeded {}", std::path::Path::new(&dir).display());
}
