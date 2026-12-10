use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=icons");
    let out = env::var("OUT_DIR").unwrap();
    for entry in fs::read_dir("icons").unwrap() {
        let path = entry.unwrap().path();
        let svg = fs::read_to_string(&path).unwrap();
        let name = path.file_stem().unwrap().to_str().unwrap();
        let code = blit_svg_path::generate(name, &svg).unwrap();
        fs::write(Path::new(&out).join(format!("{name}.rs")), code).unwrap();
    }
}
