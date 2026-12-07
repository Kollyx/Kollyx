use std::path::Path;

fn main() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out_path = manifest_dir.join("stdlib").join("all.snapshot");
    let tour_path = manifest_dir.join("examples").join("stdlib.kxp");
    let bytes = klx_proof::build_embedded_std_snapshot(&tour_path)
        .expect("failed to elaborate stdlib/all snapshot");
    std::fs::write(&out_path, &bytes).expect("failed to write stdlib/all.snapshot");
    println!("Wrote {} ({} bytes)", out_path.display(), bytes.len());
}
