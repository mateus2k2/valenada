// Host-side validation of the camera locate + JPEG encoder against a real
// /dev/mem region dump (scratchpad/vmem1.bin, the whole 0x12400000 4MiB region).
//   cargo run --release --example jpegtest -- <vmem1.bin> <outdir>
use b108gl_local::{camera, jpeg};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = &args[1];
    let outdir = args.get(2).cloned().unwrap_or_else(|| ".".into());
    let mem = std::fs::read(path).expect("read dump");
    println!("dump {} bytes", mem.len());
    for (name, n, q) in [("side", 1u8, 75u8), ("front", 0u8, 75u8)] {
        let c = camera::cam(n).unwrap();
        let mut luma = camera::extract_luma(&mem, &c);
        camera::auto_stretch(&mut luma);
        let jpg = jpeg::encode_gray(&luma, c.w, c.h, q);
        let out = format!("{outdir}/enc_{name}.jpg");
        std::fs::write(&out, &jpg).unwrap();
        println!("{name}: {}x{} luma={}B jpeg={}B -> {out}", c.w, c.h, luma.len(), jpg.len());
    }
}
